//! Sample channels: reading a WAV file into memory that the audio thread shares without copying.
//!
//! The decoded audio is immutable and reference counted (`Arc<[f32]>` per audio channel), so
//! cloning a project, an undo snapshot or the engine's copy only bumps a counter. The project file
//! stores the path and root key, never the audio.

use std::path::Path;
use std::sync::Arc;

/// The longest sample we load, in frames (about six minutes at 44.1 kHz). Longer files are refused
/// rather than filling memory.
pub const MAX_SAMPLE_FRAMES: u32 = 16_000_000;
/// The sample rates we accept.
pub const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 1_000..=384_000;

/// The most octave levels kept below the file itself: enough to read 64 times faster than the file's
/// own rate without folding (a high-rate file six octaves above its root key).
pub const MIP_LEVELS: usize = 6;
/// The taps of the half-band low-pass filter used before each halving.
const HALF_TAPS: usize = 31;

/// One octave level: the audio low-passed below half its Nyquist and kept at every other frame.
#[derive(Clone, Debug)]
struct Mip {
    left: Arc<[f32]>,
    right: Arc<[f32]>,
}

/// Decoded audio, as floats in -1..1. A mono file shares one buffer for both sides.
///
/// Reading a file faster than one frame per output sample (a file at a higher rate than the device,
/// or a key above the root) would fold its top octaves back into the audible band. So the audio is
/// also kept at lower octave levels, each band-limited and half as long, built once when the file is
/// loaded; [`SampleAudio::frame_at_step`] reads the level that fits the reading speed.
#[derive(Clone, Debug)]
pub struct SampleAudio {
    pub rate: u32,
    pub stereo: bool,
    pub left: Arc<[f32]>,
    pub right: Arc<[f32]>,
    mips: Arc<[Mip]>,
}

/// The half-band filter: a Blackman-windowed sinc cut at 0.22 of the input rate, summing to 1.
fn half_band() -> [f32; HALF_TAPS] {
    let mut h = [0.0f32; HALF_TAPS];
    let c = (HALF_TAPS / 2) as f64;
    let fc = 0.22f64;
    for (t, v) in h.iter_mut().enumerate() {
        let x = t as f64 - c;
        let sinc = if x == 0.0 { 2.0 * fc } else { (std::f64::consts::TAU * fc * x).sin() / (std::f64::consts::PI * x) };
        let w = 0.42 - 0.5 * (std::f64::consts::TAU * t as f64 / (HALF_TAPS - 1) as f64).cos() + 0.08 * (2.0 * std::f64::consts::TAU * t as f64 / (HALF_TAPS - 1) as f64).cos();
        *v = (sinc * w) as f32;
    }
    let sum: f32 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h
}

/// `x` low-passed by `h` and kept at every other frame.
fn halve(x: &[f32], h: &[f32; HALF_TAPS]) -> Vec<f32> {
    let c = HALF_TAPS / 2;
    (0..x.len().div_ceil(2))
        .map(|j| {
            let mid = 2 * j;
            let mut acc = 0.0f32;
            for (t, &k) in h.iter().enumerate() {
                if let Some(&v) = (mid + t).checked_sub(c).and_then(|i| x.get(i)) {
                    acc += v * k;
                }
            }
            acc
        })
        .collect()
}

/// The value at fractional frame `pos` of one buffer pair, linear between frames; silence past the end.
#[inline]
fn lerp_at(left: &[f32], right: &[f32], pos: f64) -> (f32, f32) {
    let n = left.len().min(right.len());
    let i = pos as usize;
    if n == 0 || i >= n {
        return (0.0, 0.0);
    }
    let frac = (pos - i as f64) as f32;
    let (l0, r0) = (left[i], right[i]);
    let (l1, r1) = if i + 1 < n { (left[i + 1], right[i + 1]) } else { (0.0, 0.0) };
    (l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac)
}

impl SampleAudio {
    /// Builds audio from plain buffers. `right` is `None` for mono.
    pub fn new(rate: u32, left: Vec<f32>, right: Option<Vec<f32>>) -> Self {
        let left: Arc<[f32]> = left.into();
        let (stereo, right) = match right {
            Some(r) => (true, r.into()),
            None => (false, Arc::clone(&left)),
        };
        let h = half_band();
        let mut mips: Vec<Mip> = Vec::new();
        let (mut l, mut r) = (Arc::clone(&left), Arc::clone(&right));
        while mips.len() < MIP_LEVELS && l.len() >= 2 {
            let nl: Arc<[f32]> = halve(&l, &h).into();
            let nr: Arc<[f32]> = if stereo { halve(&r, &h).into() } else { Arc::clone(&nl) };
            mips.push(Mip { left: Arc::clone(&nl), right: Arc::clone(&nr) });
            (l, r) = (nl, nr);
        }
        Self { rate, stereo, left, right, mips: mips.into() }
    }

    /// The (left, right) value at fractional frame `pos` when the file is read `step` frames per output
    /// sample. Above one frame per sample it reads the octave levels around `log2(step)`, blended, so
    /// the parts too high to play back fade out instead of folding down. `None` once `pos` is past the
    /// last frame. Does not allocate.
    #[inline]
    pub fn frame_at_step(&self, pos: f64, step: f64) -> Option<(f32, f32)> {
        let base = self.frame_at(pos)?;
        // NaN or at most one frame per sample: the plain reading
        if step.is_nan() || step <= 1.0 || self.mips.is_empty() {
            return Some(base);
        }
        let lvl = step.log2().min(self.mips.len() as f64);
        let k = lvl.floor() as usize;
        let frac = (lvl - k as f64) as f32;
        let read = |k: usize| match k {
            0 => base,
            k => {
                let m = &self.mips[k - 1];
                lerp_at(&m.left, &m.right, pos / (1u64 << k) as f64)
            }
        };
        let a = read(k);
        if frac <= 0.0 || k >= self.mips.len() {
            return Some(a);
        }
        let b = read(k + 1);
        Some((a.0 + (b.0 - a.0) * frac, a.1 + (b.1 - a.1) * frac))
    }

    pub fn frames(&self) -> usize {
        self.left.len().min(self.right.len())
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }

    /// The (left, right) value at a fractional frame position, linearly interpolated between the
    /// two frames around it. `None` once `pos` is past the last frame. Does not allocate.
    #[inline]
    pub fn frame_at(&self, pos: f64) -> Option<(f32, f32)> {
        let n = self.frames();
        if pos.is_nan() || pos < 0.0 || n == 0 {
            return None;
        }
        let i = pos as usize;
        if i >= n {
            return None;
        }
        let frac = (pos - i as f64) as f32;
        let j = (i + 1).min(n - 1);
        let (l0, l1) = (self.left[i], self.left[j]);
        let (r0, r1) = (self.right[i], self.right[j]);
        // past the last frame the next value is silence, so the end fades over one frame
        let (l1, r1) = if i + 1 >= n { (0.0, 0.0) } else { (l1, r1) };
        Some((l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac))
    }
}

/// Reads a WAV file: PCM at 8, 16, 24 or 32 bits, or 32-bit float; mono or stereo.
pub fn read_wav(path: &Path) -> Result<SampleAudio, String> {
    let reader = hound::WavReader::open(path).map_err(|e| describe(path, e))?;
    decode(reader).map_err(|e| format!("{}: {e}", path.display()))
}

fn describe(path: &Path, e: hound::Error) -> String {
    match e {
        hound::Error::IoError(io) if io.kind() == std::io::ErrorKind::NotFound => format!("{}: file not found", path.display()),
        hound::Error::IoError(io) => format!("{}: {io}", path.display()),
        other => format!("{}: not a WAV file we can read ({other})", path.display()),
    }
}

fn decode<R: std::io::Read>(mut reader: hound::WavReader<R>) -> Result<SampleAudio, String> {
    let spec = reader.spec();
    let chans = spec.channels as usize;
    if !(1..=2).contains(&chans) {
        return Err(format!("{chans} audio channels; only mono or stereo files can be loaded"));
    }
    if !SAMPLE_RATES.contains(&spec.sample_rate) {
        return Err(format!("unsupported sample rate {} Hz", spec.sample_rate));
    }
    let frames = reader.duration();
    if frames > MAX_SAMPLE_FRAMES {
        return Err(format!("too long: {frames} frames (at most {MAX_SAMPLE_FRAMES})"));
    }
    if frames == 0 {
        return Err("the file holds no audio".into());
    }
    let mut left = Vec::with_capacity(frames as usize);
    let mut right = if chans == 2 { Vec::with_capacity(frames as usize) } else { Vec::new() };
    let mut push = |i: usize, v: f32| {
        if chans == 2 && i % 2 == 1 {
            right.push(v);
        } else {
            left.push(v);
        }
    };
    match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => {
            for (i, s) in reader.samples::<f32>().enumerate() {
                let v = s.map_err(|e| format!("unreadable audio data ({e})"))?;
                push(i, if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
            }
        }
        (hound::SampleFormat::Int, bits @ (8 | 16 | 24 | 32)) => {
            let scale = 1.0 / (1u64 << (bits - 1)) as f64;
            for (i, s) in reader.samples::<i32>().enumerate() {
                let v = s.map_err(|e| format!("unreadable audio data ({e})"))?;
                push(i, (v as f64 * scale) as f32);
            }
        }
        (fmt, bits) => return Err(format!("unsupported sample format ({bits}-bit {fmt:?})")),
    }
    if chans == 2 {
        // a cut-off last frame leaves one side a sample longer
        let n = left.len().min(right.len());
        left.truncate(n);
        right.truncate(n);
    }
    if left.is_empty() {
        return Err("the file holds no audio".into());
    }
    Ok(SampleAudio::new(spec.sample_rate, left, if chans == 2 { Some(right) } else { None }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes a sine WAV for a test (never shipped): `hz` at `rate`, `secs` long, in the given format.
    pub(crate) fn write_sine(path: &Path, hz: f32, rate: u32, secs: f32, channels: u16, bits: u16, float: bool) {
        let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: bits, sample_format: if float { hound::SampleFormat::Float } else { hound::SampleFormat::Int } };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        let n = (secs * rate as f32) as usize;
        for i in 0..n {
            let v = (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin() * 0.5;
            for _ in 0..channels {
                if float {
                    w.write_sample(v).unwrap();
                } else if bits == 8 {
                    w.write_sample((v * 127.0) as i8).unwrap();
                } else {
                    let max = ((1i64 << (bits - 1)) - 1) as f32;
                    w.write_sample((v * max) as i32).unwrap();
                }
            }
        }
        w.finalize().unwrap();
    }

    pub(crate) fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("beatcraft-sample-tests-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn reads_every_supported_format() {
        for (bits, float, chans) in [(8, false, 1), (16, false, 2), (24, false, 1), (32, false, 2), (32, true, 1)] {
            let path = temp_path(&format!("fmt-{bits}-{float}-{chans}.wav"));
            write_sine(&path, 440.0, 22050, 0.1, chans, bits, float);
            let a = read_wav(&path).unwrap_or_else(|e| panic!("{bits} {float}: {e}"));
            assert_eq!((a.rate, a.stereo, a.frames()), (22050, chans == 2, 2205), "{bits} {float}");
            let peak = a.left.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!((peak - 0.5).abs() < 0.02, "{bits} {float}: peak {peak}");
        }
    }

    #[test]
    fn missing_and_garbage_files_are_errors() {
        let e = read_wav(&temp_path("does-not-exist.wav")).unwrap_err();
        assert!(e.contains("not found"), "{e}");
        let junk = temp_path("junk.wav");
        std::fs::write(&junk, b"definitely not a wave file").unwrap();
        let e = read_wav(&junk).unwrap_err();
        assert!(e.contains("not a WAV"), "{e}");
    }

    /// Amplitude of `hz` in `x` (sampled at `sr`), by correlation with a sine and a cosine.
    fn amplitude(x: &[f32], hz: f64, sr: f64) -> f64 {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, &v) in x.iter().enumerate() {
            let ph = std::f64::consts::TAU * hz * i as f64 / sr;
            s += f64::from(v) * ph.sin();
            c += f64::from(v) * ph.cos();
        }
        2.0 * (s * s + c * c).sqrt() / x.len() as f64
    }

    #[test]
    fn reading_faster_than_the_file_does_not_fold_high_partials_down() {
        // a 96 kHz file holding a 30 kHz tone, read on a 44.1 kHz device: the tone is above the output
        // Nyquist, so it must vanish rather than fold down to 44.1 - 30 = 14.1 kHz
        let (rate, out) = (96_000.0f64, 44_100.0f64);
        let a = SampleAudio::new(rate as u32, (0..96_000).map(|i| (std::f64::consts::TAU * 30_000.0 * i as f64 / rate).sin() as f32 * 0.5).collect(), None);
        let step = rate / out;
        let read = |f: &dyn Fn(f64) -> f32| (0..20_000).map(|i| f(1000.0 + i as f64 * step)).collect::<Vec<f32>>();
        let plain = read(&|p| a.frame_at(p).unwrap().0);
        let banded = read(&|p| a.frame_at_step(p, step).unwrap().0);
        assert!(amplitude(&plain, 14_100.0, out) > 0.05, "plain linear reading folds the tone down");
        assert!(amplitude(&banded, 14_100.0, out) < 0.01, "folded tone: {}", amplitude(&banded, 14_100.0, out));
        // a tone well inside the band passes at about its level, also an octave up
        let b = SampleAudio::new(44_100, (0..44_100).map(|i| (std::f64::consts::TAU * 1000.0 * i as f64 / 44_100.0).sin() as f32 * 0.5).collect(), None);
        let up: Vec<f32> = (0..10_000).map(|i| b.frame_at_step(1000.0 + i as f64 * 2.0, 2.0).unwrap().0).collect();
        let amp = amplitude(&up, 2000.0, 44_100.0);
        assert!((amp - 0.5).abs() < 0.03, "a 1 kHz tone an octave up keeps its level: {amp}");
        // at or below one frame per sample the reading is the plain one
        assert_eq!(b.frame_at_step(10.5, 1.0), b.frame_at(10.5));
        assert_eq!(b.frame_at_step(10.5, 0.5), b.frame_at(10.5));
        assert_eq!(b.frame_at_step(44_100.0, 4.0), None);
    }

    #[test]
    fn interpolates_between_frames_and_ends() {
        let a = SampleAudio::new(100, vec![0.0, 1.0, 0.5], None);
        assert_eq!(a.frame_at(0.5), Some((0.5, 0.5)));
        assert_eq!(a.frame_at(1.5), Some((0.75, 0.75)));
        assert_eq!(a.frame_at(3.0), None);
        assert_eq!(a.frame_at(-1.0), None);
        assert_eq!(a.frame_at(f64::NAN), None);
    }
}
