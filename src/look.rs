//! The glass look: the user's settings and the recipe that turns the Clear to Tinted amount into the
//! numbers the renderer uses. Pure, so it is tested under `cargo test` through the CLI binary.

use serde::{Deserialize, Serialize};

/// The glass tint colour (`#1E2428`).
pub const TINT: [u8; 3] = [0x1e, 0x24, 0x28];
/// Text on glass: the main colour (`#EEF2F4`) and the quieter one (`#CBD3D8`).
pub const TEXT_PRIMARY: [u8; 3] = [0xee, 0xf2, 0xf4];
pub const TEXT_SECONDARY: [u8; 3] = [0xcb, 0xd3, 0xd8];

/// The appearance settings, saved apart from projects.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassPrefs {
    pub enabled: bool,
    /// 0 is clear glass, 1 is tinted (nearly solid).
    pub amount: f32,
    /// Start from the system's own glass setting (macOS only).
    pub follow_system: bool,
}

impl Default for GlassPrefs {
    fn default() -> Self {
        Self { enabled: true, amount: 0.5, follow_system: true }
    }
}

impl GlassPrefs {
    pub fn sanitized(self) -> Self {
        Self { amount: if self.amount.is_finite() { self.amount.clamp(0.0, 1.0) } else { 0.5 }, ..self }
    }
}

/// The numbers the glass renderer uses at one amount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassLook {
    /// How much of the tint colour covers the blurred backdrop (0..1).
    pub tint_alpha: f32,
    /// The most luminance the blurred backdrop keeps before the tint goes over it: brighter
    /// content is scaled down to it, darker content passes unchanged.
    pub luma_cap: f32,
    /// Blur radius in logical pixels.
    pub blur_px: f32,
    pub saturation: f32,
    /// How strongly the backdrop bends at the edge.
    pub refraction: f32,
    /// How bright the edge highlight is.
    pub rim_light: f32,
}

/// Clear, medium and tinted: (tint_alpha, luma_cap, blur_px, saturation, refraction, rim_light).
const ANCHORS: [[f32; 6]; 3] = [[0.28, 0.20, 18.0, 1.50, 1.00, 1.00], [0.50, 0.28, 22.0, 1.30, 0.60, 0.70], [0.94, 0.40, 28.0, 1.00, 0.25, 0.45]];

impl GlassLook {
    /// The look at `amount` (0 clear, 1 tinted), straight lines between the three anchors.
    pub fn at(amount: f32) -> Self {
        let a = if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 0.5 };
        let (lo, hi, t) = if a <= 0.5 { (ANCHORS[0], ANCHORS[1], a * 2.0) } else { (ANCHORS[1], ANCHORS[2], (a - 0.5) * 2.0) };
        let v: Vec<f32> = (0..6).map(|i| if t >= 1.0 { hi[i] } else { lo[i] + (hi[i] - lo[i]) * t }).collect();
        Self { tint_alpha: v[0], luma_cap: v[1], blur_px: v[2], saturation: v[3], refraction: v[4], rim_light: v[5] }
    }

    /// The luminance of the glass over a backdrop colour: the backdrop capped at `luma_cap`, mixed
    /// with the tint.
    pub fn worst_luminance(&self, backdrop: [u8; 3]) -> f32 {
        (1.0 - self.tint_alpha) * luminance(backdrop).min(self.luma_cap) + self.tint_alpha * luminance(TINT)
    }
}

/// How the system's own glass is set for a given setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeLook {
    /// The see-through style instead of the regular one.
    pub clear: bool,
    /// How much of the glass tint colour is added (0 means untinted).
    pub tint_alpha: f32,
    /// How much the playlist copy under the glass is darkened (1 leaves it alone), so the text
    /// on the glass stays readable over bright clips.
    pub backdrop_shade: f32,
}

/// The most tint the slider adds. Measured on the system glass: a window that is active and one
/// that has never been active draw heavily tinted glass in opposite ways (dark against bright), so
/// the tint stays small and the "tinted" end is made calm by darkening the playlist copy under it.
const NATIVE_TINT_MAX: f32 = 0.25;

/// Maps the Clear to Tinted setting onto the system glass. Following the system leaves the glass
/// untinted so the system's own slider decides. Otherwise the left third is the clear style with a
/// little tint, and the rest is the regular style with a little more; the playlist copy under the
/// glass gets darker toward the tinted end, which keeps the text on it readable.
pub fn native_look(prefs: GlassPrefs) -> NativeLook {
    if prefs.follow_system {
        return NativeLook { clear: false, tint_alpha: 0.0, backdrop_shade: 0.75 };
    }
    let a = prefs.sanitized().amount;
    if a < 0.34 {
        NativeLook { clear: true, tint_alpha: 0.20 * a / 0.34, backdrop_shade: 0.45 }
    } else {
        let t = (a - 0.34) / 0.66;
        NativeLook { clear: false, tint_alpha: 0.10 + (NATIVE_TINT_MAX - 0.10) * t, backdrop_shade: 0.47 - 0.15 * t }
    }
}

/// The starting amount from the system's two appearance settings, given what `defaults read` printed
/// for each (`None` when it printed nothing or failed): Reduce transparency on gives 1, otherwise the
/// system's glass slider, clamped to 0..1. `None` when the system says nothing usable.
pub fn system_amount(glass_stdout: Option<&str>, reduce_transparency_stdout: Option<&str>) -> Option<f32> {
    if reduce_transparency_stdout.map(str::trim) == Some("1") {
        return Some(1.0);
    }
    glass_stdout?.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
}

fn linear(c: u8) -> f32 {
    let v = c as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance of an sRGB colour.
pub fn luminance(c: [u8; 3]) -> f32 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// WCAG contrast ratio of a text colour on a background of the given relative luminance.
pub fn contrast(fg: [u8; 3], bg_linear_luminance: f32) -> f32 {
    let (a, b) = (luminance(fg), bg_linear_luminance);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arr(l: GlassLook) -> [f32; 6] {
        [l.tint_alpha, l.luma_cap, l.blur_px, l.saturation, l.refraction, l.rim_light]
    }

    #[test]
    fn anchors_are_exact() {
        for (amount, anchor) in [(0.0, ANCHORS[0]), (0.5, ANCHORS[1]), (1.0, ANCHORS[2])] {
            assert_eq!(arr(GlassLook::at(amount)), anchor, "amount {amount}");
        }
    }

    #[test]
    fn quarter_amounts_are_midpoints() {
        for (amount, lo, hi) in [(0.25, ANCHORS[0], ANCHORS[1]), (0.75, ANCHORS[1], ANCHORS[2])] {
            let got = arr(GlassLook::at(amount));
            for i in 0..6 {
                assert!((got[i] - (lo[i] + hi[i]) / 2.0).abs() < 1e-5, "amount {amount} value {i}");
            }
        }
    }

    #[test]
    fn out_of_range_and_nan_amounts_clamp() {
        assert_eq!(GlassLook::at(-3.0), GlassLook::at(0.0));
        assert_eq!(GlassLook::at(9.0), GlassLook::at(1.0));
        assert_eq!(GlassLook::at(f32::NAN), GlassLook::at(0.5));
        assert_eq!(GlassLook::at(f32::INFINITY), GlassLook::at(0.5));
    }

    #[test]
    fn tint_and_blur_never_decrease_with_amount() {
        let mut prev = GlassLook::at(0.0);
        for i in 1..=100 {
            let now = GlassLook::at(i as f32 / 100.0);
            assert!(now.tint_alpha >= prev.tint_alpha && now.blur_px >= prev.blur_px, "step {i}");
            prev = now;
        }
    }

    #[test]
    fn text_stays_readable_over_white_and_the_brightest_clip() {
        for step in 0..=20 {
            let amount = step as f32 / 20.0;
            let look = GlassLook::at(amount);
            for backdrop in [[255, 255, 255], [0xe8, 0xc8, 0x4a]] {
                let l = look.worst_luminance(backdrop);
                assert!(contrast(TEXT_PRIMARY, l) >= 4.5, "primary at {amount} over {backdrop:?}: {}", contrast(TEXT_PRIMARY, l));
                assert!(contrast(TEXT_SECONDARY, l) >= 3.0, "secondary at {amount} over {backdrop:?}: {}", contrast(TEXT_SECONDARY, l));
            }
        }
    }

    #[test]
    fn the_system_amount_is_read_from_the_two_defaults() {
        assert_eq!(system_amount(Some("0.8038477\n"), None), Some(0.803_847_7));
        assert_eq!(system_amount(Some("0.8038477\n"), Some("0\n")), Some(0.803_847_7));
        assert_eq!(system_amount(Some("0.3"), Some("1\n")), Some(1.0));
        assert_eq!(system_amount(None, Some("1\n")), Some(1.0));
        assert_eq!(system_amount(Some("2.5"), None), Some(1.0));
        assert_eq!(system_amount(Some("-1"), None), Some(0.0));
        assert_eq!(system_amount(Some("banana"), None), None);
        assert_eq!(system_amount(Some("NaN"), None), None);
        assert_eq!(system_amount(None, None), None);
    }

    #[test]
    fn native_glass_follows_the_slider_or_the_system() {
        let p = |amount, follow_system| GlassPrefs { enabled: true, amount, follow_system };
        let follow = native_look(p(0.9, true));
        assert_eq!((follow.clear, follow.tint_alpha), (false, 0.0));
        assert!(native_look(p(0.0, false)).clear);
        assert_eq!(native_look(p(0.0, false)).tint_alpha, 0.0);
        assert!(native_look(p(0.33, false)).clear);
        assert!(!native_look(p(0.34, false)).clear);
        assert!((native_look(p(1.0, false)).tint_alpha - NATIVE_TINT_MAX).abs() < 1e-6);
        assert_eq!(native_look(p(f32::NAN, false)), native_look(p(0.5, false)));
    }

    #[test]
    fn native_tint_rises_and_the_backdrop_darkens_with_the_slider() {
        let (mut prev, mut prev_shade) = (0.0, 1.0);
        for step in 0..=100 {
            let look = native_look(GlassPrefs { enabled: true, amount: step as f32 / 100.0, follow_system: false });
            assert!(look.tint_alpha <= NATIVE_TINT_MAX && (0.0..=1.0).contains(&look.backdrop_shade));
            if step != 34 {
                assert!(look.tint_alpha >= prev, "step {step}");
                assert!(look.backdrop_shade <= prev_shade, "step {step}");
            }
            prev = look.tint_alpha;
            prev_shade = look.backdrop_shade;
        }
    }

    #[test]
    fn prefs_defaults_round_trip_and_clamp() {
        assert_eq!(serde_json::from_str::<GlassPrefs>("{}").unwrap(), GlassPrefs::default());
        let p = GlassPrefs { enabled: false, amount: 0.3, follow_system: false };
        assert_eq!(serde_json::from_str::<GlassPrefs>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
        assert_eq!(GlassPrefs { amount: 4.0, ..p }.sanitized().amount, 1.0);
        assert_eq!(GlassPrefs { amount: -1.0, ..p }.sanitized().amount, 0.0);
        assert_eq!(GlassPrefs { amount: f32::NAN, ..p }.sanitized().amount, 0.5);
    }
}
