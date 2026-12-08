//! Glass surfaces: a rounded panel that shows a blurred, dimmed and tinted copy of whatever is
//! drawn under it. The blur runs on the GPU inside an egui paint callback: the pixels under the
//! surface are copied from the framebuffer, shrunk to a quarter, blurred in two passes and drawn
//! back with a shader that adds the lens-like edge, the tint and the rim light.
//!
//! If any GL step fails the surfaces fall back, for the rest of the session, to a flat tinted fill.

use crate::look::{GlassLook, TINT};
use eframe::egui_glow::{self, ShaderVersion};
use eframe::glow::{self, HasContext};
use egui::{vec2, Color32, CornerRadius, Painter, Rect, Shadow};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// How far in from the edge the backdrop bends, in logical pixels.
const REFRACT_BAND: f32 = 14.0;
/// Blur taps on each side of the centre of the Gaussian.
const BLUR_TAPS: i32 = 8;

const VERT: &str = "void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";

const FRAG_DOWN: &str = "uniform sampler2D u_tex;
uniform vec2 u_cap;
uniform vec2 u_max;
out vec4 o;
void main() {
    vec2 c = floor(gl_FragCoord.xy) * 4.0 + 2.0;
    vec3 s = vec3(0.0);
    for (int i = 0; i < 4; i++) {
        vec2 off = vec2((i & 1) == 0 ? -1.0 : 1.0, (i & 2) == 0 ? -1.0 : 1.0);
        s += texture(u_tex, min((c + off) / u_cap, u_max)).rgb;
    }
    o = vec4(s * 0.25, 1.0);
}";

const FRAG_BLUR: &str = "uniform sampler2D u_tex;
uniform vec2 u_cap;
uniform vec2 u_max;
uniform vec2 u_dir;
uniform float u_k;
out vec4 o;
void main() {
    vec3 sum = vec3(0.0);
    float wsum = 0.0;
    for (int k = -8; k <= 8; k++) {
        float w = exp(-0.5 * float(k * k) * u_k * u_k);
        sum += texture(u_tex, min((gl_FragCoord.xy + u_dir * float(k)) / u_cap, u_max)).rgb * w;
        wsum += w;
    }
    o = vec4(sum / wsum, 1.0);
}";

const FRAG_COMPOSITE: &str = "uniform sampler2D u_blur;
uniform vec2 u_cap;
uniform vec2 u_max;
uniform vec2 u_origin;
uniform vec2 u_center;
uniform vec2 u_half;
uniform float u_radius;
uniform vec4 u_look;
uniform float u_rim;
uniform vec3 u_tint;
uniform float u_ppp;
out vec4 o;
float sdbox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
void main() {
    vec2 fc = gl_FragCoord.xy;
    vec2 p = fc - u_center;
    float d = sdbox(p, u_half, u_radius);
    if (d > 0.0) {
        float a = (1.0 - smoothstep(0.0, 1.5 * u_ppp, d)) * 0.35;
        o = vec4(0.0, 0.0, 0.0, a);
        return;
    }
    float cov = clamp(0.5 - d, 0.0, 1.0);
    float e = -d;
    vec2 g = vec2(sdbox(p + vec2(1.0, 0.0), u_half, u_radius) - sdbox(p - vec2(1.0, 0.0), u_half, u_radius),
                  sdbox(p + vec2(0.0, 1.0), u_half, u_radius) - sdbox(p - vec2(0.0, 1.0), u_half, u_radius));
    vec2 n = g / max(length(g), 1e-5);
    float band = 14.0 * u_ppp;
    float t = 1.0 - clamp(e / band, 0.0, 1.0);
    float push = t * t * u_look.w * band * 0.55;
    vec2 sp = fc - n * push;
    vec2 uv = clamp(((sp - u_origin) / 4.0) / u_cap, vec2(0.0), u_max);
    vec3 c = texture(u_blur, uv).rgb;
    float l = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(vec3(l), c, u_look.z);
    vec3 lin = pow(max(c, vec3(0.0)), vec3(2.2)) * 1.8;
    float lum = dot(lin, vec3(0.2126, 0.7152, 0.0722));
    lin *= min(1.0, u_look.y / max(lum, 1e-4));
    c = pow(lin, vec3(1.0 / 2.2));
    c = mix(c, u_tint, u_look.x);
    float lit = abs(dot(n, normalize(vec2(-1.0, 1.0))));
    float crisp = 1.0 - smoothstep(0.0, 1.2 * u_ppp, e);
    float glow = 1.0 - smoothstep(0.0, 6.0 * u_ppp, e);
    glow *= glow;
    c += vec3(1.0) * u_rim * (crisp * (0.14 + 0.46 * lit * lit) + glow * (0.04 + 0.08 * lit * lit));
    float from_top = (u_center.y + u_half.y - fc.y) / max(2.0 * u_half.y, 1.0);
    c = mix(c, vec3(1.0), 0.05 * u_rim * (1.0 - smoothstep(0.0, 0.35, from_top)));
    o = vec4(c * cov, cov);
}";

/// Finds a uniform of the program being drawn with.
type UniformLookup<'a> = &'a dyn Fn(&str) -> Option<glow::UniformLocation>;

/// A glass surface to show this frame, in egui points from the top-left of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeSurface {
    pub rect: Rect,
    pub radius: f32,
}

/// A plain rounded rectangle of the backdrop, in egui points from the top-left of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeRect {
    pub rect: Rect,
    pub color: Color32,
    pub radius: f32,
}

/// Which step of a surface a paint callback does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Capture,
    Composite,
    /// Clears the surface's rounded rectangle to transparent, for the system glass under the view.
    Hole,
}

const FRAG_HOLE: &str = "uniform vec2 u_center;
uniform vec2 u_half;
uniform float u_radius;
out vec4 o;
float sdbox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
void main() {
    float d = sdbox(gl_FragCoord.xy - u_center, u_half, u_radius);
    o = vec4(0.0, 0.0, 0.0, clamp(0.5 - d, 0.0, 1.0));
}";

struct Program {
    prog: glow::Program,
}

impl Program {
    unsafe fn new(gl: &glow::Context, version: ShaderVersion, frag: &str) -> Result<Self, String> {
        let header = if version == ShaderVersion::Es300 {
            format!("{}precision highp float;\nprecision highp int;\n", version.version_declaration())
        } else {
            version.version_declaration().to_string()
        };
        let compile = |kind, src: &str| -> Result<glow::Shader, String> {
            let sh = gl.create_shader(kind)?;
            gl.shader_source(sh, &format!("{header}{src}"));
            gl.compile_shader(sh);
            if gl.get_shader_compile_status(sh) {
                Ok(sh)
            } else {
                Err(gl.get_shader_info_log(sh))
            }
        };
        let vs = compile(glow::VERTEX_SHADER, VERT)?;
        let fs = compile(glow::FRAGMENT_SHADER, frag)?;
        let prog = gl.create_program()?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        let ok = gl.get_program_link_status(prog);
        gl.detach_shader(prog, vs);
        gl.detach_shader(prog, fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if ok {
            Ok(Self { prog })
        } else {
            Err(gl.get_program_info_log(prog))
        }
    }

    unsafe fn uniform(&self, gl: &glow::Context, name: &str) -> Option<glow::UniformLocation> {
        gl.get_uniform_location(self.prog, name)
    }
}

struct Target {
    tex: glow::Texture,
    fbo: Option<glow::Framebuffer>,
    w: i32,
    h: i32,
}

impl Target {
    unsafe fn new(gl: &glow::Context, w: i32, h: i32, with_fbo: bool) -> Result<Self, String> {
        let tex = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        for (param, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, param, value as i32);
        }
        let fbo = if with_fbo {
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err("the blur framebuffer is incomplete".into());
            }
            Some(fbo)
        } else {
            None
        };
        Ok(Self { tex, fbo, w, h })
    }

    unsafe fn destroy(&self, gl: &glow::Context) {
        gl.delete_texture(self.tex);
        if let Some(f) = self.fbo {
            gl.delete_framebuffer(f);
        }
    }
}

struct Gpu {
    vao: glow::VertexArray,
    hole: Program,
    down: Program,
    blur: Program,
    composite: Program,
    src: Target,
    a: Target,
    b: Target,
}

impl Gpu {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        let version = ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("this graphics driver is too old for the glass shaders".into());
        }
        Ok(Self {
            vao: gl.create_vertex_array()?,
            down: Program::new(gl, version, FRAG_DOWN)?,
            blur: Program::new(gl, version, FRAG_BLUR)?,
            composite: Program::new(gl, version, FRAG_COMPOSITE)?,
            hole: Program::new(gl, version, FRAG_HOLE)?,
            src: Target::new(gl, 256, 256, false)?,
            a: Target::new(gl, 64, 64, true)?,
            b: Target::new(gl, 64, 64, true)?,
        })
    }

    /// Makes the textures big enough for a region of `rw` x `rh` pixels.
    unsafe fn fit(&mut self, gl: &glow::Context, rw: i32, rh: i32) -> Result<(), String> {
        let round = |v: i32| (v + 127) / 128 * 128;
        if rw > self.src.w || rh > self.src.h {
            let (w, h) = (round(rw.max(self.src.w)), round(rh.max(self.src.h)));
            self.src.destroy(gl);
            self.src = Target::new(gl, w, h, false)?;
        }
        let (qw, qh) = ((rw + 3) / 4, (rh + 3) / 4);
        if qw > self.a.w || qh > self.a.h {
            let (w, h) = (round(qw.max(self.a.w)), round(qh.max(self.a.h)));
            self.a.destroy(gl);
            self.b.destroy(gl);
            self.a = Target::new(gl, w, h, true)?;
            self.b = Target::new(gl, w, h, true)?;
        }
        Ok(())
    }

    unsafe fn destroy(&self, gl: &glow::Context) {
        gl.delete_vertex_array(self.vao);
        for p in [&self.down, &self.blur, &self.composite, &self.hole] {
            gl.delete_program(p.prog);
        }
        for t in [&self.src, &self.a, &self.b] {
            t.destroy(gl);
        }
    }
}

/// What one surface asks the renderer to draw.
#[derive(Clone, Copy)]
struct Surface {
    rect: Rect,
    radius: f32,
    look: GlassLook,
}

/// The shared renderer: the GL objects, made on the first surface and freed in [`GlassGl::destroy`].
#[derive(Default)]
pub struct GlassGl {
    gpu: Option<Gpu>,
    tried: bool,
    /// A surface's backdrop has been blurred and is waiting for its composite.
    captured: bool,
}

impl GlassGl {
    fn draw(&mut self, info: &egui::PaintCallbackInfo, painter: &egui_glow::Painter, s: Surface, phase: Phase, failed: &AtomicBool) {
        let gl = painter.gl().as_ref();
        if !self.tried {
            self.tried = true;
            match unsafe { Gpu::new(gl) } {
                Ok(g) => self.gpu = Some(g),
                Err(e) => {
                    eprintln!("glass: falling back to flat panels: {e}");
                    failed.store(true, Ordering::Relaxed);
                }
            }
        }
        let Some(gpu) = self.gpu.as_mut() else { return };
        if phase == Phase::Composite && !std::mem::take(&mut self.captured) {
            return;
        }
        if let Err(e) = unsafe { Self::render(gpu, gl, info, painter, s, phase) } {
            eprintln!("glass: falling back to flat panels: {e}");
            failed.store(true, Ordering::Relaxed);
            unsafe { gpu.destroy(gl) };
            self.gpu = None;
        } else if phase == Phase::Capture {
            self.captured = true;
        }
    }

    unsafe fn render(gpu: &mut Gpu, gl: &glow::Context, info: &egui::PaintCallbackInfo, painter: &egui_glow::Painter, s: Surface, phase: Phase) -> Result<(), String> {
        let capture = phase == Phase::Capture;
        let ppp = info.pixels_per_point;
        let [sw, sh] = info.screen_size_px;
        let (sw, sh) = (sw as f32, sh as f32);
        let to_px = |p: egui::Pos2| (p.x * ppp, sh - p.y * ppp);
        let (x_min, y_bottom) = to_px(s.rect.left_bottom());
        let (x_max, y_top) = to_px(s.rect.right_top());
        if phase == Phase::Hole {
            let vp = info.viewport_in_pixels();
            gl.bind_vertex_array(Some(gpu.vao));
            gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
            gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(glow::ZERO, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE_MINUS_SRC_ALPHA);
            let prog = &gpu.hole;
            gl.use_program(Some(prog.prog));
            let u = |name: &str| prog.uniform(gl, name);
            gl.uniform_2_f32(u("u_center").as_ref(), (x_min + x_max) / 2.0, (y_bottom + y_top) / 2.0);
            gl.uniform_2_f32(u("u_half").as_ref(), (x_max - x_min) / 2.0, (y_top - y_bottom) / 2.0);
            gl.uniform_1_f32(u("u_radius").as_ref(), s.radius * ppp);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            return Ok(());
        }
        let margin = (s.look.blur_px * ppp * 2.0 + (REFRACT_BAND + 4.0) * ppp).ceil();
        let (rx0, ry0) = ((x_min - margin).max(0.0).floor(), (y_bottom - margin).max(0.0).floor());
        let (rx1, ry1) = ((x_max + margin).min(sw).ceil(), (y_top + margin).min(sh).ceil());
        let (rw, rh) = ((rx1 - rx0) as i32, (ry1 - ry0) as i32);
        if rw < 2 || rh < 2 {
            return Ok(());
        }
        if capture {
            gpu.fit(gl, rw, rh)?;
            let (qw, qh) = ((rw + 3) / 4, (rh + 3) / 4);
            let screen_fbo = painter.intermediate_fbo();

            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_framebuffer(glow::FRAMEBUFFER, screen_fbo);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(gpu.src.tex));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, rx0 as i32, ry0 as i32, rw, rh);
            gl.bind_vertex_array(Some(gpu.vao));

            let max_uv = |w: i32, h: i32, cw: i32, ch: i32| (((w as f32) - 0.5) / cw as f32, ((h as f32) - 0.5) / ch as f32);
            let pass = |prog: &Program, from: &Target, to: &Target, size: (i32, i32), clamp_to: (i32, i32), extra: &dyn Fn(UniformLookup)| {
                gl.bind_framebuffer(glow::FRAMEBUFFER, to.fbo);
                gl.viewport(0, 0, size.0, size.1);
                gl.use_program(Some(prog.prog));
                gl.bind_texture(glow::TEXTURE_2D, Some(from.tex));
                let u = |name: &str| prog.uniform(gl, name);
                gl.uniform_1_i32(u("u_tex").as_ref(), 0);
                gl.uniform_2_f32(u("u_cap").as_ref(), from.w as f32, from.h as f32);
                let (mx, my) = max_uv(clamp_to.0, clamp_to.1, from.w, from.h);
                gl.uniform_2_f32(u("u_max").as_ref(), mx, my);
                extra(&u);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            };
            pass(&gpu.down, &gpu.src, &gpu.a, (qw, qh), (rw, rh), &|_| {});
            let sigma_quarter = (s.look.blur_px * ppp * 0.5 / 4.0).max(0.4);
            let step = sigma_quarter / (BLUR_TAPS as f32 / 3.0);
            let k = step / sigma_quarter;
            pass(&gpu.blur, &gpu.a, &gpu.b, (qw, qh), (qw, qh), &|u| {
                gl.uniform_2_f32(u("u_dir").as_ref(), step, 0.0);
                gl.uniform_1_f32(u("u_k").as_ref(), k);
            });
            pass(&gpu.blur, &gpu.b, &gpu.a, (qw, qh), (qw, qh), &|u| {
                gl.uniform_2_f32(u("u_dir").as_ref(), 0.0, step);
                gl.uniform_1_f32(u("u_k").as_ref(), k);
            });
            gl.bind_vertex_array(None);
            return Ok(());
        }
        let max_uv = |w: i32, h: i32, cw: i32, ch: i32| (((w as f32) - 0.5) / cw as f32, ((h as f32) - 0.5) / ch as f32);
        let (qw, qh) = ((rw + 3) / 4, (rh + 3) / 4);
        let screen_fbo = painter.intermediate_fbo();
        let vp = info.viewport_in_pixels();
        gl.bind_vertex_array(Some(gpu.vao));
        gl.bind_framebuffer(glow::FRAMEBUFFER, screen_fbo);
        gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
        gl.enable(glow::SCISSOR_TEST);
        gl.enable(glow::BLEND);
        gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE_MINUS_DST_ALPHA, glow::ONE);
        let prog = &gpu.composite;
        gl.use_program(Some(prog.prog));
        gl.bind_texture(glow::TEXTURE_2D, Some(gpu.a.tex));
        let u = |name: &str| prog.uniform(gl, name);
        gl.uniform_1_i32(u("u_blur").as_ref(), 0);
        gl.uniform_2_f32(u("u_cap").as_ref(), gpu.a.w as f32, gpu.a.h as f32);
        let (mx, my) = max_uv(qw, qh, gpu.a.w, gpu.a.h);
        gl.uniform_2_f32(u("u_max").as_ref(), mx, my);
        gl.uniform_2_f32(u("u_origin").as_ref(), rx0, ry0);
        gl.uniform_2_f32(u("u_center").as_ref(), (x_min + x_max) / 2.0, (y_bottom + y_top) / 2.0);
        gl.uniform_2_f32(u("u_half").as_ref(), (x_max - x_min) / 2.0, (y_top - y_bottom) / 2.0);
        gl.uniform_1_f32(u("u_radius").as_ref(), s.radius * ppp);
        let l = s.look;
        gl.uniform_4_f32(u("u_look").as_ref(), l.tint_alpha, l.luma_cap, l.saturation, l.refraction);
        gl.uniform_1_f32(u("u_rim").as_ref(), l.rim_light);
        gl.uniform_3_f32(u("u_tint").as_ref(), TINT[0] as f32 / 255.0, TINT[1] as f32 / 255.0, TINT[2] as f32 / 255.0);
        gl.uniform_1_f32(u("u_ppp").as_ref(), ppp);
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        Ok(())
    }

    /// Frees the GL objects. Called when the app exits.
    pub fn destroy(&mut self, gl: &glow::Context) {
        if let Some(g) = self.gpu.take() {
            unsafe { g.destroy(gl) };
        }
    }
}

/// Clears the rounded `rect` to transparent so the window's glass view below shows through.
fn hole(painter: &Painter, rect: Rect, radius: f32) {
    let Some(g) = current(painter.ctx()) else { return };
    let s = Surface { rect, radius, look: g.look };
    let (gl, failed) = (g.gl.clone(), g.failed.clone());
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        if let Ok(mut r) = gl.lock() {
            r.draw(&info, painter, s, Phase::Hole, &failed);
        }
    });
    painter.add(egui::PaintCallback { rect: rect.expand(1.0), callback: Arc::new(callback) });
}

fn native_id() -> egui::Id {
    egui::Id::new("beatcraft_glass_native")
}

/// The glass surfaces drawn this frame while the system glass is on, bottom to top by layer.
/// Corner radius of the glass behind popup menus, combo lists and tooltips.
const POPUP_RADIUS: f32 = 10.0;

/// With the system glass on: cuts a hole (and asks for a glass view) for every open popup menu,
/// combo list and tooltip. The holes go on a layer that paints after all windows and before the
/// popups, so the popups' text and controls draw over the glass.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn popup_surfaces(ctx: &egui::Context) -> Vec<NativeSurface> {
    let popups: Vec<Rect> = ctx.memory(|m| {
        let visible = m.areas().visible_layer_ids();
        m.layer_ids().filter(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Tooltip) && visible.contains(l)).filter_map(|l| m.area_rect(l.id)).collect()
    });
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("glass_popup_holes")));
    popups
        .into_iter()
        .map(|rect| {
            hole(&painter, rect, POPUP_RADIUS);
            NativeSurface { rect, radius: POPUP_RADIUS }
        })
        .collect()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn take_native_surfaces(ctx: &egui::Context) -> Vec<NativeSurface> {
    let mut all = ctx.data_mut(|d| d.remove_temp::<Vec<(egui::LayerId, Rect, f32)>>(native_id())).unwrap_or_default();
    let order = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
    let rank = |l: &egui::LayerId| order.iter().position(|o| o == l).map_or(0, |i| i + 1);
    all.sort_by_key(|(l, _, _)| rank(l));
    all.into_iter().map(|(_, rect, radius)| NativeSurface { rect, radius }).collect()
}

/// What the surfaces read each frame: whether glass is on, the look, and the renderer.
#[derive(Clone)]
pub struct GlassCtx {
    pub on: bool,
    /// The system's own glass is drawing the surfaces; they only cut holes.
    pub native: bool,
    pub look: GlassLook,
    pub gl: Arc<Mutex<GlassGl>>,
    pub failed: Arc<AtomicBool>,
}

fn islands_id() -> egui::Id {
    egui::Id::new("beatcraft_glass_islands")
}

/// The panels drawn this frame with a gap around them: the glass rect and the gap. Taken once the
/// frame's panels have been shown.
pub fn take_islands(ctx: &egui::Context) -> Vec<(Rect, egui::Margin)> {
    ctx.data_mut(|d| d.remove_temp::<Vec<(Rect, egui::Margin)>>(islands_id())).unwrap_or_default()
}

fn data_id() -> egui::Id {
    egui::Id::new("beatcraft_glass")
}

/// Publishes this frame's glass state to every surface.
pub fn publish(ctx: &egui::Context, state: &GlassCtx) {
    ctx.data_mut(|d| d.insert_temp(data_id(), state.clone()));
}

fn current(ctx: &egui::Context) -> Option<GlassCtx> {
    ctx.data(|d| d.get_temp::<GlassCtx>(data_id())).filter(|g| g.on)
}

/// True while glass is on.
pub fn active(ctx: &egui::Context) -> bool {
    current(ctx).is_some()
}

/// The soft shadow under a floating window or a docked island.
pub fn shadow(floating: bool) -> Shadow {
    if floating {
        Shadow { offset: [0, 14], blur: 36, spread: 0, color: Color32::from_black_alpha(128) }
    } else {
        Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(102) }
    }
}

/// Makes a floating window glass: no fill (the glass surface, with its shadow, is the fill).
/// With glass off the window is left exactly as it was.
pub trait WindowExt {
    fn glass(self, ctx: &egui::Context) -> Self;
}

impl WindowExt for egui::Window<'_> {
    fn glass(self, ctx: &egui::Context) -> Self {
        if active(ctx) {
            self.frame(egui::Frame::new().corner_radius(WINDOW_RADIUS).inner_margin(egui::Margin::same(6)))
        } else {
            self
        }
    }
}

/// How far a surface's shadow can reach past its rect, in points.
const SHADOW_REACH: f32 = 70.0;
pub const WINDOW_RADIUS: u8 = 16;
pub const ISLAND_RADIUS: u8 = 14;

/// Draws a glass surface over `rect` as the next thing in `painter`'s layer: the backdrop is copied
/// and blurred first, then the soft `shadow` (so it never darkens the blurred copy), then the glass
/// is composited over it. Does nothing while glass is off.
pub fn surface(painter: &Painter, rect: Rect, radius: f32, shadow: Option<Shadow>) {
    let Some(g) = current(painter.ctx()) else { return };
    if g.native {
        if let Some(sh) = shadow {
            painter.add(sh.as_shape(rect, CornerRadius::same(radius as u8)));
        }
        hole(painter, rect, radius);
        painter.ctx().data_mut(|d| d.get_temp_mut_or_default::<Vec<(egui::LayerId, Rect, f32)>>(native_id()).push((painter.layer_id(), rect, radius)));
        return;
    }
    if g.failed.load(Ordering::Relaxed) {
        if let Some(sh) = shadow {
            painter.add(sh.as_shape(rect, CornerRadius::same(radius as u8)));
        }
        let alpha = g.look.tint_alpha.max(0.92);
        painter.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(TINT[0], TINT[1], TINT[2], (alpha * 255.0).round() as u8));
        return;
    }
    let paint_rect = rect.expand(2.0);
    let s = Surface { rect, radius, look: g.look };
    let callback = |phase: Phase| {
        let (gl, failed) = (g.gl.clone(), g.failed.clone());
        Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
            if let Ok(mut r) = gl.lock() {
                r.draw(&info, painter, s, phase, &failed);
            }
        }))
    };
    painter.add(egui::PaintCallback { rect: paint_rect, callback: callback(Phase::Capture) });
    if let Some(sh) = shadow {
        painter.add(sh.as_shape(rect, CornerRadius::same(radius as u8)));
    }
    painter.add(egui::PaintCallback { rect: paint_rect, callback: callback(Phase::Composite) });
}

/// The glass of a floating window: call first thing in its content closure. The surface covers the
/// window's whole area (as of the last frame), title bar included.
pub fn window_surface(ui: &egui::Ui, id: egui::Id) {
    if !active(ui.ctx()) {
        return;
    }
    let Some(rect) = ui.ctx().memory(|m| m.area_rect(id)) else { return };
    surface(&ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(rect.expand(SHADOW_REACH)), rect, f32::from(WINDOW_RADIUS), Some(shadow(true)));
}

/// The frame of a docked panel: with glass on, no fill (the surface is drawn in the closure) and
/// the `outer` gap around it; with glass off, exactly the solid frame the panel always had.
pub fn panel_frame(ctx: &egui::Context, solid: Color32, inner: egui::Margin, outer: egui::Margin) -> egui::Frame {
    if active(ctx) {
        egui::Frame::new().inner_margin(inner).outer_margin(outer)
    } else {
        egui::Frame::new().fill(solid).inner_margin(inner)
    }
}

/// The glass of a docked panel: call first thing in its closure. `inner` is the panel's inner margin,
/// so the surface covers the panel up to its outer gap.
pub fn panel_surface(ui: &egui::Ui, inner: egui::Margin, outer: egui::Margin, radius: f32, shadowed: bool) {
    if !active(ui.ctx()) {
        return;
    }
    let content = ui.max_rect();
    let rect = Rect::from_min_max(content.min - vec2(f32::from(inner.left), f32::from(inner.top)), content.max + vec2(f32::from(inner.right), f32::from(inner.bottom)));
    let painter = ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(rect.expand(SHADOW_REACH));
    ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<Vec<(Rect, egui::Margin)>>(islands_id()).push((rect, outer)));
    surface(&painter, rect, radius, shadowed.then(|| shadow(false)));
}
