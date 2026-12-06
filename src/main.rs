//! BeatCraft — a pattern-based music studio (channel rack, piano roll, playlist, mixer).

// No console window behind the app in Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod edit;
mod engine;
mod glass;
#[cfg(target_os = "macos")]
mod glass_native;
mod icon;
#[allow(dead_code)] // the contrast checks are used by the tests only
mod look;
#[cfg(not(target_arch = "wasm32"))]
mod midi;
mod mixer;
mod model;
mod piano;
mod playlist;
mod rack;
mod sample;
mod store;
mod synth;
mod widgets;

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

/// The system's glass is used on macOS 26 and later, except for `--screenshot` (which always draws
/// the shader look, so the pictures stay the same) and `--glass-backend shader`.
#[cfg(target_os = "macos")]
fn native_glass_wanted(screenshot: bool, shader_forced: bool) -> bool {
    !screenshot && !shader_forced && glass_native::available()
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
fn native_glass_wanted(_screenshot: bool, _shader_forced: bool) -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut screenshot: Option<PathBuf> = None;
    let mut export: Option<PathBuf> = None;
    let mut icon_out: Option<(PathBuf, u32)> = None;
    let mut open: Option<PathBuf> = None;
    let mut glass: Option<look::GlassPrefs> = None;
    let mut shader_forced = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                screenshot = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--glass" if i + 1 < args.len() => {
                glass = match args[i + 1].as_str() {
                    "off" => Some(look::GlassPrefs { enabled: false, ..Default::default() }),
                    n => n.parse::<f32>().ok().filter(|v| v.is_finite()).map(|amount| look::GlassPrefs { amount, follow_system: false, ..Default::default() }),
                };
                if glass.is_none() {
                    eprintln!("--glass takes off or a number from 0 to 1");
                    std::process::exit(2);
                }
                i += 1;
            }
            "--glass-backend" if i + 1 < args.len() => {
                match args[i + 1].as_str() {
                    "shader" => shader_forced = true,
                    "native" => {}
                    _ => {
                        eprintln!("--glass-backend takes shader or native");
                        std::process::exit(2);
                    }
                }
                i += 1;
            }
            "--export-demo" if i + 1 < args.len() => {
                export = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--write-icon" if i + 1 < args.len() => {
                let size = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(1024);
                icon_out = Some((PathBuf::from(&args[i + 1]), size));
                i += 2;
            }
            "--open" if i + 1 < args.len() => {
                open = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            a if a.ends_with(".json") && !a.starts_with("--") => open = Some(PathBuf::from(a)),
            "--version" => {
                println!("BeatCraft {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {}
        }
        i += 1;
    }
    if let Some((path, size)) = icon_out {
        match icon::write_png(&path, size) {
            Ok(()) => println!("icon written to {}", path.display()),
            Err(e) => eprintln!("icon failed: {e}"),
        }
        return Ok(());
    }
    if let Some(path) = export {
        match engine::export_wav_with(&model::Project::demo(), &path, &engine::ExportOptions::default()) {
            Ok(info) => println!("exported {:.1} s to {} (measures as {:?} BPM)", info.seconds, path.display(), info.measured_bpm),
            Err(e) => eprintln!("export failed: {e}"),
        }
        return Ok(());
    }
    let native_glass = native_glass_wanted(screenshot.is_some(), shader_forced);
    #[allow(unused_mut)]
    let mut viewport = egui::ViewportBuilder::default()
        .with_transparent(native_glass)
        .with_inner_size([1600.0, 960.0])
        .with_min_inner_size([1100.0, 700.0])
        .with_title("BeatCraft")
        .with_app_id("io.github.mustafayusufyalcin.beatcraft")
        .with_icon(std::sync::Arc::new(icon::icon_data()));
    if cfg!(target_os = "macos") && native_glass {
        // the glass strip runs under the title bar, with the window buttons on top of it
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if std::env::var_os("BEATCRAFT_DEBUG_NO_ACTIVATE").is_some() {
        // for scripted runs: start behind the active app instead of taking its focus
        options.viewport = options.viewport.with_active(false);
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS as _;
            builder.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native("BeatCraft", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot, open, glass, native_glass)))))
}

/// Web build: started by trunk from index.html (canvas id "beatcraft").
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast;
    let options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("beatcraft"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("canvas #beatcraft missing");
        let _ = eframe::WebRunner::new().start(canvas, options, Box::new(|cc| Ok(Box::new(app::App::new(cc, None, None, None, false))))).await;
        if let Some(l) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading")) {
            l.remove();
        }
    });
}
