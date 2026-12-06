//! The system's own glass (macOS 26 and later): one `NSGlassEffectView` per glass surface, and a
//! plain-view copy of the playlist under them for the glass to show. Both sit below egui's GL view,
//! which is transparent where a surface is (see `glass::hole`). All of it is main-thread AppKit.

use crate::glass::{NativeRect, NativeSurface};
use crate::look::NativeLook;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSBox, NSBoxType, NSColor, NSGlassEffectView, NSGlassEffectViewStyle,
    NSTitlePosition, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::RawWindowHandle;

/// Whether this system has the glass view class (macOS 26 and later). Looked up by name at run
/// time, so an older system just says no instead of failing to load.
pub fn available() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}

/// The views of one pool and what each currently shows.
struct Pool<T, S> {
    views: Vec<(Retained<T>, Option<S>)>,
    shown: usize,
}

impl<T, S> Default for Pool<T, S> {
    fn default() -> Self {
        Self { views: Vec::new(), shown: 0 }
    }
}

pub struct NativeGlass {
    mtm: MainThreadMarker,
    gl_view: Retained<NSView>,
    container: Retained<NSView>,
    backdrop_root: Retained<NSView>,
    glass_root: Retained<NSView>,
    boxes: Pool<NSBox, (NSRect, [u8; 4], f32)>,
    glass: Pool<NSGlassEffectView, (NSRect, f32)>,
    last_backdrop: Vec<NativeRect>,
    last_zoom: f32,
    last_look: Option<NativeLook>,
    pub window_number: isize,
}

/// An egui rectangle as an AppKit one: egui points times the zoom factor are AppKit points, and
/// AppKit counts y from the bottom.
fn ns_rect(r: egui::Rect, height: f32, zoom: f32) -> NSRect {
    let z = f64::from(zoom);
    NSRect::new(NSPoint::new(f64::from(r.min.x) * z, f64::from(height) - f64::from(r.max.y) * z), NSSize::new(f64::from(r.width()) * z, f64::from(r.height()) * z))
}

fn ns_color(c: [u8; 4]) -> Retained<NSColor> {
    let f = |v: u8| f64::from(v) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(f(c[0]), f(c[1]), f(c[2]), f(c[3]))
}

impl NativeGlass {
    /// Sets the layers up under winit's view. `None` when the class is missing, the handle is not an
    /// AppKit one, or this is not the main thread.
    pub fn new(handle: RawWindowHandle) -> Option<Self> {
        if !available() {
            return None;
        }
        let mtm = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(h) = handle else { return None };
        // SAFETY: the pointer is the NSView winit made for this window, alive while the window is.
        let gl_view: Retained<NSView> = unsafe { Retained::retain(h.ns_view.as_ptr().cast::<NSView>())? };
        let window = gl_view.window()?;
        let parent = unsafe { gl_view.superview()? };
        let frame = gl_view.frame();
        let container = NSView::initWithFrame(mtm.alloc::<NSView>(), frame);
        container.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        // SAFETY: the dark appearance name is a constant AppKit provides.
        let dark = unsafe { NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua) };
        container.setAppearance(dark.as_deref());
        let root = |mtm: MainThreadMarker| {
            let v = NSView::initWithFrame(mtm.alloc::<NSView>(), NSRect::new(NSPoint::new(0.0, 0.0), frame.size));
            v.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
            v
        };
        let backdrop_root = root(mtm);
        let glass_root = root(mtm);
        container.addSubview(&backdrop_root);
        container.addSubview(&glass_root);
        parent.addSubview_positioned_relativeTo(&container, NSWindowOrderingMode::Below, Some(&gl_view));
        Some(Self {
            mtm,
            gl_view,
            container,
            backdrop_root,
            glass_root,
            boxes: Pool::default(),
            glass: Pool::default(),
            last_backdrop: Vec::new(),
            last_zoom: 1.0,
            last_look: None,
            window_number: window.windowNumber(),
        })
    }

    /// Shows exactly these surfaces and backdrop rectangles, touching only what changed.
    pub fn sync(&mut self, surfaces: &[NativeSurface], backdrop: &[NativeRect], look: NativeLook, zoom: f32) {
        let height = self.gl_view.bounds().size.height as f32;
        self.sync_backdrop(backdrop, height, zoom);
        self.sync_glass(surfaces, look, height, zoom);
    }

    fn sync_backdrop(&mut self, backdrop: &[NativeRect], height: f32, zoom: f32) {
        if self.last_backdrop == backdrop && self.last_zoom == zoom {
            return;
        }
        self.last_backdrop = backdrop.to_vec();
        self.last_zoom = zoom;
        let pool = &mut self.boxes;
        while pool.views.len() < backdrop.len() {
            let b = NSBox::initWithFrame(self.mtm.alloc::<NSBox>(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)));
            b.setBoxType(NSBoxType::Custom);
            b.setTitlePosition(NSTitlePosition::NoTitle);
            b.setBorderWidth(0.0);
            b.setContentViewMargins(NSSize::new(0.0, 0.0));
            self.backdrop_root.addSubview(&b);
            pool.views.push((b, None));
        }
        for (i, r) in backdrop.iter().enumerate() {
            let (view, shown) = &mut pool.views[i];
            let want = (ns_rect(r.rect, height, zoom), [r.color.r(), r.color.g(), r.color.b(), r.color.a()], r.radius * zoom);
            if *shown != Some(want) {
                view.setFrame(want.0);
                view.setFillColor(&ns_color(want.1));
                view.setCornerRadius(f64::from(want.2));
                *shown = Some(want);
            }
            view.setHidden(false);
        }
        for (view, shown) in pool.views.iter_mut().skip(backdrop.len()) {
            if shown.take().is_some() {
                view.setHidden(true);
            }
        }
        pool.shown = backdrop.len();
    }

    fn sync_glass(&mut self, surfaces: &[NativeSurface], look: NativeLook, height: f32, zoom: f32) {
        let restyle = self.last_look != Some(look);
        self.last_look = Some(look);
        let pool = &mut self.glass;
        while pool.views.len() < surfaces.len() {
            let g = NSGlassEffectView::initWithFrame(self.mtm.alloc::<NSGlassEffectView>(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)));
            self.glass_root.addSubview(&g);
            pool.views.push((g, None));
        }
        let tint = (look.tint_alpha > 0.0).then(|| ns_color([crate::look::TINT[0], crate::look::TINT[1], crate::look::TINT[2], (look.tint_alpha * 255.0).round() as u8]));
        let style = if look.clear { NSGlassEffectViewStyle::Clear } else { NSGlassEffectViewStyle::Regular };
        for (i, s) in surfaces.iter().enumerate() {
            let (view, shown) = &mut pool.views[i];
            let want = (ns_rect(s.rect, height, zoom), s.radius * zoom);
            if restyle || shown.is_none() {
                view.setStyle(style);
                view.setTintColor(tint.as_deref());
            }
            if *shown != Some(want) {
                view.setFrame(want.0);
                view.setCornerRadius(f64::from(want.1));
                *shown = Some(want);
            }
            view.setHidden(false);
        }
        for (view, shown) in pool.views.iter_mut().skip(surfaces.len()) {
            if shown.take().is_some() {
                view.setHidden(true);
            }
        }
    }
}

impl Drop for NativeGlass {
    fn drop(&mut self) {
        self.container.removeFromSuperview();
    }
}
