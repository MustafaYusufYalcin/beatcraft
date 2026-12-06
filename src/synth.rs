//! Built-in instruments and insert effects (our own simple designs).

use crate::model::{Compressor, FilterMode, FxKind, Insert, InstKind, LfoTarget, SynthParams, FX_SLOTS, LFO_CUTOFF_OCTAVES, LFO_PITCH_SEMIS, ROOT_KEY};
use crate::sample::SampleAudio;
use std::f32::consts::TAU;

pub struct Rng(u32);
impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Simple state-variable low-pass.
#[derive(Default, Clone)]
pub struct Svf {
    low: f32,
    band: f32,
}
impl Svf {
    #[inline]
    pub fn lp(&mut self, x: f32, cutoff_hz: f32, reso: f32, sr: f32) -> f32 {
        let f = (2.0 * (std::f32::consts::PI * cutoff_hz.min(sr * 0.22) / sr).sin()).min(1.2);
        let q = 1.0 - reso.clamp(0.0, 0.95);
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        self.low
    }
    #[inline]
    pub fn hp(&mut self, x: f32, cutoff_hz: f32, sr: f32) -> f32 {
        self.hp_reso(x, cutoff_hz, 0.0, sr)
    }
    #[inline]
    pub fn hp_reso(&mut self, x: f32, cutoff_hz: f32, reso: f32, sr: f32) -> f32 {
        let f = (2.0 * (std::f32::consts::PI * cutoff_hz.min(sr * 0.22) / sr).sin()).min(1.2);
        let q = 1.0 - reso.clamp(0.0, 0.92);
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        high
    }
    #[inline]
    pub fn bp(&mut self, x: f32, cutoff_hz: f32, reso: f32, sr: f32) -> f32 {
        let f = (2.0 * (std::f32::consts::PI * cutoff_hz.min(sr * 0.22) / sr).sin()).min(1.2);
        let q = 1.0 - reso.clamp(0.0, 0.92);
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        self.band
    }
}

/// Direct Form II Transposed biquad filter (Robert Bristow-Johnson Audio EQ Cookbook formulas).
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }
}

impl Biquad {
    pub fn low_shelf(f0: f32, db: f32, sr: f32) -> Self {
        let mut q = Self::default();
        q.set_low_shelf(f0, db, sr);
        q
    }
    pub fn peaking(f0: f32, db: f32, q_val: f32, sr: f32) -> Self {
        let mut q = Self::default();
        q.set_peaking(f0, db, q_val, sr);
        q
    }
    pub fn high_shelf(f0: f32, db: f32, sr: f32) -> Self {
        let mut q = Self::default();
        q.set_high_shelf(f0, db, sr);
        q
    }

    pub fn set_low_shelf(&mut self, f0: f32, db: f32, sr: f32) {
        if db.abs() < 0.01 {
            (self.b0, self.b1, self.b2, self.a1, self.a2) = (1.0, 0.0, 0.0, 0.0, 0.0);
            return;
        }
        let w0 = TAU * f0.clamp(20.0, sr * 0.45) / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let a = 10f32.powf(db.clamp(-12.0, 12.0) / 40.0);
        let slope = 0.85f32;
        let alpha = (sin_w * 0.5) * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).max(0.0).sqrt();
        let tsa = 2.0 * a.sqrt() * alpha;
        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w + tsa);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w - tsa);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w + tsa;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w - tsa;
        self.set_norm(b0, b1, b2, a0, a1, a2);
    }

    pub fn set_peaking(&mut self, f0: f32, db: f32, q: f32, sr: f32) {
        if db.abs() < 0.01 {
            (self.b0, self.b1, self.b2, self.a1, self.a2) = (1.0, 0.0, 0.0, 0.0, 0.0);
            return;
        }
        let w0 = TAU * f0.clamp(20.0, sr * 0.45) / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let a = 10f32.powf(db.clamp(-12.0, 12.0) / 40.0);
        let alpha = sin_w / (2.0 * q.max(0.1));
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / a;
        self.set_norm(b0, b1, b2, a0, a1, a2);
    }

    pub fn set_high_shelf(&mut self, f0: f32, db: f32, sr: f32) {
        if db.abs() < 0.01 {
            (self.b0, self.b1, self.b2, self.a1, self.a2) = (1.0, 0.0, 0.0, 0.0, 0.0);
            return;
        }
        let w0 = TAU * f0.clamp(20.0, sr * 0.45) / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let a = 10f32.powf(db.clamp(-12.0, 12.0) / 40.0);
        let slope = 0.85f32;
        let alpha = (sin_w * 0.5) * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).max(0.0).sqrt();
        let tsa = 2.0 * a.sqrt() * alpha;
        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w + tsa);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w - tsa);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w + tsa;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w - tsa;
        self.set_norm(b0, b1, b2, a0, a1, a2);
    }

    #[inline]
    fn set_norm(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        let inv = 1.0 / a0;
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// Exact magnitude response in dB at `hz` Hz.
    pub fn mag_db(&self, hz: f32, sr: f32) -> f32 {
        let w = TAU * hz / sr;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        let m2 = (nr * nr + ni * ni) / (dr * dr + di * di).max(1e-12);
        10.0 * m2.max(1e-12).log10()
    }
}

pub const EQ_LOW_HZ: f32 = 120.0;
pub const EQ_MID_HZ: f32 = 1000.0;
pub const EQ_HIGH_HZ: f32 = 5500.0;

/// Combined 3-band EQ response in dB at `hz` Hz (shared between DSP and the Mixer EQ graph).
pub fn eq3_response_db(lo_db: f32, mid_db: f32, hi_db: f32, hz: f32, sr: f32) -> f32 {
    Biquad::low_shelf(EQ_LOW_HZ, lo_db, sr).mag_db(hz, sr) + Biquad::peaking(EQ_MID_HZ, mid_db, 1.0, sr).mag_db(hz, sr) + Biquad::high_shelf(EQ_HIGH_HZ, hi_db, sr).mag_db(hz, sr)
}

pub fn midi_hz(key: f32) -> f32 {
    440.0 * 2f32.powf((key - 69.0) / 12.0)
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

/// How fast a sampler voice's filter mix and cutoff follow a change, in seconds (a one-pole time constant).
const SAMPLER_GLIDE_SEC: f32 = 0.005;

pub struct Voice {
    pub channel: usize,
    pub key: u8,
    pub live: bool,
    /// Added to the channel's pan when the voice is mixed (a step's own pan; 0 otherwise).
    pub pan: f32,
    /// Frequency factor for the drums that don't follow the key (kick, snare, clap, hats): a
    /// step's own pitch. 1 otherwise.
    drum_rate: f32,
    kind: InstKind,
    params: SynthParams,
    vel: f32,
    hz: f32,
    t: f32,        // seconds since start
    gate_len: f32, // seconds until release (f32::MAX for held live notes)
    released_at: Option<f32>,
    rel_level: f32,
    phases: [f32; 3],
    filt: Svf,
    filt2: Svf,
    rng: Rng,
    /// LFO phase in cycles (0..1); every note starts the LFO from zero.
    lfo_phase: f32,
    /// Sampler: the read position in the file, in frames, and the frequency of the root key.
    pos: f64,
    root_hz: f32,
    /// Sampler: the share of the filtered signal (0 = the file untouched, 1 = filtered) and the cutoff
    /// (0..1) as the filter hears it. Both glide toward their targets sample by sample, so opening the
    /// filter fully or automating the cutoff while a note sounds doesn't click. Negative until the
    /// first sample, which starts them at their targets.
    samp_wet: f32,
    samp_cut: f32,
    pub done: bool,
}

impl Voice {
    #[allow(clippy::too_many_arguments)]
    pub fn new(channel: usize, kind: InstKind, params: SynthParams, key: u8, pitch: f32, vel: f32, gate_len: f32, live: bool, seed: u32) -> Self {
        Self {
            channel,
            key,
            live,
            pan: 0.0,
            drum_rate: 1.0,
            kind,
            params,
            vel,
            hz: midi_hz(key as f32 + pitch),
            t: 0.0,
            gate_len,
            released_at: None,
            rel_level: 0.0,
            phases: [0.0, 0.33, 0.66],
            filt: Svf::default(),
            filt2: Svf::default(),
            rng: Rng::new(seed),
            lfo_phase: 0.0,
            pos: 0.0,
            root_hz: midi_hz(ROOT_KEY as f32),
            samp_wet: -1.0,
            samp_cut: -1.0,
            done: false,
        }
    }

    /// Sets the key at which a sampler plays its file at the original pitch.
    pub fn with_root_key(mut self, root_key: u8) -> Self {
        self.root_hz = midi_hz(root_key.min(127) as f32);
        self
    }

    /// Advances the LFO by one sample. Returns the pitch factor and the cutoff offset in octaves;
    /// with the amount at 0 they are exactly 1 and 0, so the sound is unchanged.
    #[inline]
    fn lfo(&mut self, dt: f32) -> (f32, f32) {
        let p = &self.params;
        if p.lfo_amount <= 0.0 {
            return (1.0, 0.0);
        }
        let s = (self.lfo_phase * TAU).sin() * p.lfo_amount;
        self.lfo_phase = (self.lfo_phase + p.lfo_rate * dt) % 1.0;
        match p.lfo_target {
            LfoTarget::Pitch => ((s * LFO_PITCH_SEMIS / 12.0).exp2(), 0.0),
            LfoTarget::Cutoff => (1.0, s * LFO_CUTOFF_OCTAVES),
        }
    }

    /// Tunes the drums that ignore the key by `semitones` (a step's own pitch). The voices that
    /// follow the key get the same offset through `Voice::new`'s pitch instead.
    pub fn set_drum_pitch(&mut self, semitones: f32) {
        self.drum_rate = 2f32.powf(semitones / 12.0);
    }

    /// Moves the instrument's filter cutoff (0..1) while the voice sounds (automation).
    pub fn set_cutoff(&mut self, cutoff: f32) {
        self.params.cutoff = cutoff.clamp(0.0, 1.0);
    }

    pub fn release(&mut self) {
        if self.released_at.is_none() {
            self.gate_len = self.t;
        }
    }

    fn adsr(&mut self) -> f32 {
        let p = &self.params;
        let held = |t: f32| -> f32 {
            if t < p.attack {
                t / p.attack.max(1e-4)
            } else {
                let d = t - p.attack;
                p.sustain + (1.0 - p.sustain) * (-d / p.decay.max(1e-3) * 3.0).exp()
            }
        };
        if self.t < self.gate_len {
            held(self.t)
        } else {
            if self.released_at.is_none() {
                self.released_at = Some(self.t);
                self.rel_level = held(self.gate_len);
            }
            let r = self.t - self.released_at.unwrap();
            let v = self.rel_level * (-r / p.release.max(1e-3) * 4.0).exp();
            if v < 0.0005 {
                self.done = true;
            }
            v
        }
    }

    /// Render one stereo sample. `audio` is the channel's sample file, read in place by samplers;
    /// the other instruments give the same value on both sides.
    #[inline]
    pub fn sample_lr(&mut self, sr: f32, audio: Option<&SampleAudio>) -> (f32, f32) {
        if self.kind == InstKind::Sampler {
            return self.sampler(sr, audio);
        }
        let x = self.synth(sr);
        (x, x)
    }

    fn sampler(&mut self, sr: f32, audio: Option<&SampleAudio>) -> (f32, f32) {
        let dt = 1.0 / sr;
        let (pm, cm) = self.lfo(dt);
        let Some(a) = audio else {
            self.done = true;
            return (0.0, 0.0);
        };
        // the file's own rate to ours, times the interval from the root key
        let step = f64::from(a.rate) / f64::from(sr) * f64::from(self.hz / self.root_hz * pm);
        let Some((l, r)) = a.frame_at_step(self.pos, step) else {
            self.done = true;
            return (0.0, 0.0);
        };
        self.pos += step;
        let env = self.adsr();
        let p = self.params;
        // A fully open filter with no cutoff LFO leaves the file untouched. The filter runs all the
        // time so its state is warm, and the output crossfades between the file and the filter.
        let wet_target = if p.cutoff >= 0.999 && !(p.lfo_amount > 0.0 && p.lfo_target == LfoTarget::Cutoff) { 0.0 } else { 1.0 };
        if self.samp_wet < 0.0 {
            self.samp_wet = wet_target;
            self.samp_cut = p.cutoff;
        }
        // about 5 ms to glide
        let glide = 1.0 - (-dt / SAMPLER_GLIDE_SEC).exp();
        self.samp_wet += (wet_target - self.samp_wet) * glide;
        if (self.samp_wet - wet_target).abs() < 1e-4 {
            self.samp_wet = wet_target;
        }
        self.samp_cut += (p.cutoff - self.samp_cut) * glide;
        let cut = 60.0 * 2f32.powf(self.samp_cut * 8.5 + cm);
        let (fl, fr) = (self.filt.lp(l, cut, p.reso, sr), self.filt2.lp(r, cut, p.reso, sr));
        let w = self.samp_wet;
        let (l, r) = if w <= 0.0 { (l, r) } else { (l + (fl - l) * w, r + (fr - r) * w) };
        self.t += dt;
        let g = env * self.vel;
        (l * g, r * g)
    }

    fn synth(&mut self, sr: f32) -> f32 {
        let dt = 1.0 / sr;
        let t = self.t;
        let tone = self.params.tone;
        let (pm, cm) = self.lfo(dt);
        let out = match self.kind {
            InstKind::Kick => {
                let f = (45.0 + (120.0 + 160.0 * tone) * (-t * 28.0).exp()) * pm * self.drum_rate;
                self.phases[0] = (self.phases[0] + f * dt) % 1.0;
                let body = (self.phases[0] * TAU).sin() * (-t * 6.5).exp();
                let click = self.rng.next() * (-t * 300.0).exp() * 0.25;
                if t > 0.9 {
                    self.done = true;
                }
                (body * 1.3 + click).tanh()
            }
            InstKind::Snare => {
                let f = (180.0 + 60.0 * tone) * pm * self.drum_rate;
                self.phases[0] = (self.phases[0] + f * dt) % 1.0;
                let body = (self.phases[0] * TAU).sin() * (-t * 22.0).exp() * 0.6;
                let n = self.filt.hp(self.rng.next(), 1500.0 * self.drum_rate, sr) * (-t * 14.0).exp();
                if t > 0.6 {
                    self.done = true;
                }
                body + n * 0.9
            }
            InstKind::Clap => {
                let env = if t < 0.03 {
                    let ph = (t / 0.01).fract();
                    (-ph * 6.0).exp()
                } else {
                    (-(t - 0.03) * 18.0).exp()
                };
                let n = self.filt.hp(self.rng.next(), (900.0 + 800.0 * tone) * self.drum_rate, sr);
                let n = self.filt2.lp(n, 5000.0 * self.drum_rate, 0.3, sr);
                if t > 0.6 {
                    self.done = true;
                }
                n * env * 1.6
            }
            InstKind::HiHat | InstKind::OpenHat => {
                let decay = if self.kind == InstKind::HiHat { 45.0 } else { 7.0 };
                let n = self.filt.hp(self.rng.next(), (6500.0 + 2500.0 * tone) * self.drum_rate, sr);
                if t > 1.2 {
                    self.done = true;
                }
                n * (-t * decay).exp() * 0.8
            }
            InstKind::Tom => {
                let f = self.hz * pm * 0.5 * (1.0 + 0.6 * (-t * 20.0).exp());
                self.phases[0] = (self.phases[0] + f * dt) % 1.0;
                if t > 1.0 {
                    self.done = true;
                }
                (self.phases[0] * TAU).sin() * (-t * 7.0).exp()
            }
            _ => {
                let env = self.adsr();
                let p = self.params;
                let hz = self.hz * pm;
                let raw = match self.kind {
                    InstKind::Bass => {
                        self.phases[0] = (self.phases[0] + hz * dt) % 1.0;
                        self.phases[1] = (self.phases[1] + hz * 0.5 * dt) % 1.0;
                        let saw = 2.0 * self.phases[0] - 1.0 - poly_blep(self.phases[0], hz * dt);
                        (self.phases[1] * TAU).sin() * 0.9 + saw * 0.35
                    }
                    InstKind::Sub808 => {
                        // Tuned 808 bass: brief pitch punch into deep sub with warm harmonic saturation
                        let f = hz * 0.5 * (1.0 + (1.2 + tone * 1.4) * (-t * 42.0).exp());
                        self.phases[0] = (self.phases[0] + f * dt) % 1.0;
                        let s = (self.phases[0] * TAU).sin();
                        let drive = 1.0 + tone * 2.2;
                        (s * drive).tanh() * 0.95
                    }
                    InstKind::Lead | InstKind::Pad => {
                        let det = if self.kind == InstKind::Pad { 0.006 } else { 0.004 } * (0.5 + tone);
                        let mut s = 0.0;
                        for (i, m) in [1.0 - det, 1.0, 1.0 + det].iter().enumerate() {
                            let f = hz * m;
                            self.phases[i] = (self.phases[i] + f * dt) % 1.0;
                            s += 2.0 * self.phases[i] - 1.0 - poly_blep(self.phases[i], f * dt);
                        }
                        s * 0.4
                    }
                    InstKind::Pluck => {
                        self.phases[0] = (self.phases[0] + hz * dt) % 1.0;
                        let ph = self.phases[0];
                        let sq = if ph < 0.5 { 1.0 } else { -1.0 } + poly_blep(ph, hz * dt) - poly_blep((ph + 0.5) % 1.0, hz * dt);
                        let saw = 2.0 * ph - 1.0 - poly_blep(ph, hz * dt);
                        sq * 0.4 + saw * 0.4
                    }
                    InstKind::Bell => {
                        // Glassy inharmonic FM bell (carrier + 3.5x modulator)
                        self.phases[1] = (self.phases[1] + hz * 3.5 * dt) % 1.0;
                        let idx = (2.4 + tone * 2.5) * (-t * 4.5).exp();
                        let m = (self.phases[1] * TAU).sin() * idx;
                        self.phases[0] = (self.phases[0] + hz * dt) % 1.0;
                        ((self.phases[0] * TAU) + m).sin() * 0.78
                    }
                    _ => {
                        // E-keys: two-operator FM
                        self.phases[1] = (self.phases[1] + hz * 2.0 * dt) % 1.0;
                        let m = (self.phases[1] * TAU).sin() * (1.6 * (-t * 3.0).exp() + 0.2);
                        self.phases[0] = (self.phases[0] + hz * dt) % 1.0;
                        ((self.phases[0] * TAU) + m).sin() * 0.8
                    }
                };
                // filter with a short envelope sweep for plucks/leads
                let sweep = match self.kind {
                    InstKind::Pluck => 1.0 + 6.0 * (-t * 14.0).exp(),
                    InstKind::Lead => 1.0 + 1.5 * (-t * 6.0).exp(),
                    InstKind::Bass => 1.0 + 3.0 * (-t * 10.0).exp(),
                    _ => 1.0,
                };
                let cut = (60.0 * 2f32.powf(p.cutoff * 8.5 + cm)) * sweep;
                let ramp = (t / 0.0015).min(1.0);
                self.filt.lp(raw, cut, p.reso, sr) * env * ramp
            }
        };
        self.t += dt;
        out * self.vel
    }
}

const PHASER_STAGES: usize = 4;
const PHASER_COEF_INTERVAL: usize = 32;
const PHASER_LFO_HZ: f32 = 0.4;
const PHASER_MIN_HZ: f32 = 300.0;
const PHASER_MAX_HZ: f32 = 2400.0;
const FLANGER_LFO_HZ: f32 = 0.25;

/// Zeroes values small enough to become subnormal once they keep decaying.
fn flush_tiny(v: f32) -> f32 {
    if v.abs() < 1e-20 {
        0.0
    } else {
        v
    }
}

/// Insert effects: 3-band biquad EQ, multimode filter, soft clipper, stereo chorus,
/// tempo-synced ping-pong delay, room reverb, compressor, soft limiter, phaser, flanger and noise
/// gate — run in slot order with per-slot enable and mix, then an optional polarity flip.
pub struct InsertFx {
    lp_l: Svf,
    lp_r: Svf,
    eq_lo_l: Biquad,
    eq_lo_r: Biquad,
    eq_mid_l: Biquad,
    eq_mid_r: Biquad,
    eq_hi_l: Biquad,
    eq_hi_r: Biquad,
    eq_cached: [f32; 3],
    chorus_l: Vec<f32>,
    chorus_r: Vec<f32>,
    cpos: usize,
    cphase: f32,
    ph_x1: [[f32; PHASER_STAGES]; 2],
    ph_y1: [[f32; PHASER_STAGES]; 2],
    ph_wet: [f32; 2], // the last stage's output, fed back to the first stage
    ph_coef: [f32; 2],
    ph_count: usize,
    ph_phase: f32,
    flange_l: Vec<f32>,
    flange_r: Vec<f32>,
    fpos: usize,
    fphase: f32,
    gate_env: f32,
    gate_open: bool,
    gate_hold: usize, // samples left before an open gate may close
    gate_gain: f32,
    comp_env: f32, // the compressor's level envelope: the stereo peak, rising at the attack rate and falling at the release rate
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    dpos: usize,
    combs: Vec<(Vec<f32>, usize, f32)>,
    allp: Vec<(Vec<f32>, usize)>,
}

/// The insert values that automation can move during playback. The engine passes these instead of a
/// copy of the insert, so the audio thread never clones one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveKnobs {
    pub lowpass: f32,
    pub delay: f32,
    pub reverb: f32,
}

impl LiveKnobs {
    pub fn of(ins: &Insert) -> Self {
        Self { lowpass: ins.lowpass, delay: ins.delay, reverb: ins.reverb }
    }
}

impl InsertFx {
    pub fn new(sr: f32) -> Self {
        let max_delay = (sr * 3.0) as usize;
        let max_chorus = ((sr * 0.05) as usize).max(64);
        let max_flange = ((sr * 0.012) as usize).max(64);
        let comb_ms = [29.7f32, 37.1, 41.1, 43.7, 31.3, 39.9];
        let ap_ms = [5.0f32, 1.7];
        Self {
            lp_l: Svf::default(),
            lp_r: Svf::default(),
            eq_lo_l: Biquad::default(),
            eq_lo_r: Biquad::default(),
            eq_mid_l: Biquad::default(),
            eq_mid_r: Biquad::default(),
            eq_hi_l: Biquad::default(),
            eq_hi_r: Biquad::default(),
            eq_cached: [0.0; 3],
            chorus_l: vec![0.0; max_chorus],
            chorus_r: vec![0.0; max_chorus],
            cpos: 0,
            cphase: 0.0,
            ph_x1: [[0.0; PHASER_STAGES]; 2],
            ph_y1: [[0.0; PHASER_STAGES]; 2],
            ph_wet: [0.0; 2],
            ph_coef: [0.0; 2],
            ph_count: 0,
            ph_phase: 0.0,
            flange_l: vec![0.0; max_flange],
            flange_r: vec![0.0; max_flange],
            fpos: 0,
            fphase: 0.0,
            gate_env: 0.0,
            gate_open: false,
            gate_hold: 0,
            gate_gain: 0.0,
            comp_env: 0.0,
            delay_l: vec![0.0; max_delay],
            delay_r: vec![0.0; max_delay],
            dpos: 0,
            combs: comb_ms.iter().map(|ms| (vec![0.0; (sr * ms / 1000.0) as usize], 0usize, 0.0f32)).collect(),
            allp: ap_ms.iter().map(|ms| (vec![0.0; (sr * ms / 1000.0) as usize], 0usize)).collect(),
        }
    }

    /// Process all enabled effect slots on `ins` in slot order (0..FX_SLOTS).
    /// `beat_samples` is the length of one quarter note in samples. `key`, when given, is the sidechain:
    /// the per-sample stereo peak of another insert, which the compressor follows instead of its own input.
    #[allow(clippy::too_many_arguments)]
    pub fn process_insert(&mut self, l: &mut [f32], r: &mut [f32], ins: &Insert, live: LiveKnobs, key: Option<&[f32]>, beat_samples: f32, sr: f32) {
        let mut seen = [false; FxKind::ALL.len()];
        for s in 0..FX_SLOTS.min(ins.slots.len()) {
            let Some(kind) = ins.slots[s] else { continue };
            if !ins.slot_enabled.get(s).copied().unwrap_or(true) {
                continue;
            }
            let mix = ins.slot_mix.get(s).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            if mix <= 0.0001 {
                continue;
            }
            let kidx = match kind {
                FxKind::Eq => 0,
                FxKind::Filter => 1,
                FxKind::Drive => 2,
                FxKind::Chorus => 3,
                FxKind::Delay => 4,
                FxKind::Reverb => 5,
                FxKind::Compressor => 6,
                FxKind::Limiter => 7,
                FxKind::Phaser => 8,
                FxKind::Flanger => 9,
                FxKind::Gate => 10,
            };
            // Each effect holds one filter/delay state per insert, so run each kind once in its first enabled slot.
            if seen[kidx] {
                continue;
            }
            seen[kidx] = true;
            match kind {
                FxKind::Eq => self.apply_eq(l, r, [ins.eq_low, ins.eq_mid, ins.eq_high], mix, sr),
                FxKind::Filter => self.apply_filter(l, r, live.lowpass, ins.filter_mode, ins.filter_reso, mix, sr),
                FxKind::Drive => self.apply_drive(l, r, ins.drive, mix),
                FxKind::Chorus => self.apply_chorus(l, r, ins.chorus * mix, sr),
                FxKind::Delay => {
                    let ds = (beat_samples * ins.delay_sync.beats()).round() as usize;
                    self.apply_delay(l, r, live.delay * mix, ds, ins.delay_feedback);
                }
                FxKind::Reverb => self.apply_reverb(l, r, live.reverb * mix),
                FxKind::Compressor => self.apply_compressor(l, r, key, ins.compressor.unwrap_or_default(), mix, sr),
                FxKind::Limiter => {
                    for i in 0..l.len() {
                        l[i] = l[i] * (1.0 - mix) + l[i].tanh() * mix;
                        r[i] = r[i] * (1.0 - mix) + r[i].tanh() * mix;
                    }
                }
                FxKind::Phaser => self.apply_phaser(l, r, ins.phaser * mix, sr),
                FxKind::Flanger => self.apply_flanger(l, r, ins.flanger * mix, sr),
                FxKind::Gate => self.apply_gate(l, r, ins.gate_threshold_db, mix, sr),
            }
        }
        if ins.invert {
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                *a = -*a;
                *b = -*b;
            }
        }
    }

    fn apply_eq(&mut self, l: &mut [f32], r: &mut [f32], gains_db: [f32; 3], mix: f32, sr: f32) {
        let [lo_db, mid_db, hi_db] = gains_db;
        if lo_db.abs() < 0.05 && mid_db.abs() < 0.05 && hi_db.abs() < 0.05 {
            return;
        }
        if (self.eq_cached[0] - lo_db).abs() > 1e-4 {
            self.eq_lo_l.set_low_shelf(EQ_LOW_HZ, lo_db, sr);
            self.eq_lo_r.set_low_shelf(EQ_LOW_HZ, lo_db, sr);
            self.eq_cached[0] = lo_db;
        }
        if (self.eq_cached[1] - mid_db).abs() > 1e-4 {
            self.eq_mid_l.set_peaking(EQ_MID_HZ, mid_db, 1.0, sr);
            self.eq_mid_r.set_peaking(EQ_MID_HZ, mid_db, 1.0, sr);
            self.eq_cached[1] = mid_db;
        }
        if (self.eq_cached[2] - hi_db).abs() > 1e-4 {
            self.eq_hi_l.set_high_shelf(EQ_HIGH_HZ, hi_db, sr);
            self.eq_hi_r.set_high_shelf(EQ_HIGH_HZ, hi_db, sr);
            self.eq_cached[2] = hi_db;
        }
        for i in 0..l.len() {
            let dry_l = l[i];
            let dry_r = r[i];
            let wl = self.eq_hi_l.process(self.eq_mid_l.process(self.eq_lo_l.process(dry_l)));
            let wr = self.eq_hi_r.process(self.eq_mid_r.process(self.eq_lo_r.process(dry_r)));
            l[i] = dry_l * (1.0 - mix) + wl * mix;
            r[i] = dry_r * (1.0 - mix) + wr * mix;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_filter(&mut self, l: &mut [f32], r: &mut [f32], cutoff: f32, mode: FilterMode, reso: f32, mix: f32, sr: f32) {
        if mode == FilterMode::LowPass && cutoff >= 0.999 {
            return;
        }
        let cut = 60.0 * 2f32.powf(cutoff.clamp(0.0, 1.0) * 8.5);
        for i in 0..l.len() {
            let (wl, wr) = match mode {
                FilterMode::LowPass => (self.lp_l.lp(l[i], cut, reso, sr), self.lp_r.lp(r[i], cut, reso, sr)),
                FilterMode::HighPass => (self.lp_l.hp_reso(l[i], cut, reso, sr), self.lp_r.hp_reso(r[i], cut, reso, sr)),
                FilterMode::BandPass => (self.lp_l.bp(l[i], cut, reso, sr), self.lp_r.bp(r[i], cut, reso, sr)),
            };
            l[i] = l[i] * (1.0 - mix) + wl * mix;
            r[i] = r[i] * (1.0 - mix) + wr * mix;
        }
    }

    fn apply_drive(&self, l: &mut [f32], r: &mut [f32], drive: f32, mix: f32) {
        if drive <= 0.001 {
            return;
        }
        let pre = 1.0 + drive.clamp(0.0, 1.0) * 7.0;
        let comp = 1.0 / (1.0 + drive.clamp(0.0, 1.0) * 1.4);
        for i in 0..l.len() {
            let wl = (l[i] * pre).tanh() * comp;
            let wr = (r[i] * pre).tanh() * comp;
            l[i] = l[i] * (1.0 - mix) + wl * mix;
            r[i] = r[i] * (1.0 - mix) + wr * mix;
        }
    }

    fn apply_chorus(&mut self, l: &mut [f32], r: &mut [f32], amount: f32, sr: f32) {
        if amount <= 0.001 {
            return;
        }
        let n = self.chorus_l.len();
        let base = sr * 0.014;
        let depth = sr * 0.005;
        let inc = 0.75 / sr;
        for i in 0..l.len() {
            let a = l[i];
            let b = r[i];
            self.chorus_l[self.cpos] = a;
            self.chorus_r[self.cpos] = b;
            let dl = (base + depth * (self.cphase * TAU).sin()).clamp(1.0, (n - 2) as f32);
            let dr = (base + depth * ((self.cphase + 0.25) * TAU).sin()).clamp(1.0, (n - 2) as f32);
            let read = |buf: &[f32], pos: usize, d: f32| {
                let d0 = d.floor() as usize;
                let frac = d - d0 as f32;
                let i0 = (pos + n - d0) % n;
                let i1 = (pos + n - d0 - 1) % n;
                buf[i0] * (1.0 - frac) + buf[i1] * frac
            };
            let wl = read(&self.chorus_l, self.cpos, dl);
            let wr = read(&self.chorus_r, self.cpos, dr);
            self.cpos = (self.cpos + 1) % n;
            self.cphase = (self.cphase + inc) % 1.0;
            l[i] = a * (1.0 - amount * 0.35) + wl * (amount * 0.65);
            r[i] = b * (1.0 - amount * 0.35) + wr * (amount * 0.65);
        }
    }

    /// Phaser: four first-order all-pass stages in series per channel, y = c*x + x1 - c*y1 with
    /// c = (t - 1) / (t + 1) and t = tan(pi * fc / sr). The corner fc sweeps exponentially between
    /// 300 Hz and 2400 Hz with a 0.4 Hz sine LFO (the right channel a quarter cycle ahead); c is
    /// recomputed every 32 samples. The last stage feeds back into the first at 0.5 * amount. Output is
    /// dry * (1 - 0.5 * amount) + wet * 0.5 * amount.
    fn apply_phaser(&mut self, l: &mut [f32], r: &mut [f32], amount: f32, sr: f32) {
        if amount <= 0.001 {
            return;
        }
        let inc = PHASER_LFO_HZ / sr;
        for i in 0..l.len() {
            if self.ph_count.is_multiple_of(PHASER_COEF_INTERVAL) {
                for (ch, offset) in [0.0f32, 0.25].into_iter().enumerate() {
                    let lfo = ((self.ph_phase + offset) * TAU).sin();
                    let fc = PHASER_MIN_HZ * (PHASER_MAX_HZ / PHASER_MIN_HZ).powf(0.5 + 0.5 * lfo);
                    let t = (std::f32::consts::PI * fc / sr).tan();
                    self.ph_coef[ch] = (t - 1.0) / (t + 1.0);
                }
            }
            self.ph_count = self.ph_count.wrapping_add(1);
            self.ph_phase = (self.ph_phase + inc) % 1.0;
            for (ch, buf) in [&mut *l, &mut *r].into_iter().enumerate() {
                let dry = buf[i];
                let c = self.ph_coef[ch];
                let mut x = dry + self.ph_wet[ch] * 0.5 * amount;
                for st in 0..PHASER_STAGES {
                    let y = flush_tiny(c * x + self.ph_x1[ch][st] - c * self.ph_y1[ch][st]);
                    self.ph_x1[ch][st] = x;
                    self.ph_y1[ch][st] = y;
                    x = y;
                }
                self.ph_wet[ch] = x;
                buf[i] = dry * (1.0 - 0.5 * amount) + x * 0.5 * amount;
            }
        }
    }

    /// Flanger: a short modulated delay line per channel (12 ms of buffer). The delay is 3 ms +
    /// 2 ms * sin(LFO) with a 0.25 Hz LFO (the right channel a quarter cycle ahead), read with linear
    /// interpolation. 0.6 * amount of the delayed signal is written back into the line. Output is
    /// dry * (1 - 0.5 * amount) + wet * 0.5 * amount.
    fn apply_flanger(&mut self, l: &mut [f32], r: &mut [f32], amount: f32, sr: f32) {
        if amount <= 0.001 {
            return;
        }
        let n = self.flange_l.len();
        let max_delay = (n - 2) as f32;
        let inc = FLANGER_LFO_HZ / sr;
        let feedback = 0.6 * amount;
        for i in 0..l.len() {
            for (ch, (buf, line)) in [(&mut *l, &mut self.flange_l), (&mut *r, &mut self.flange_r)].into_iter().enumerate() {
                let offset = if ch == 0 { 0.0 } else { 0.25 };
                let delay = (sr * (0.003 + 0.002 * ((self.fphase + offset) * TAU).sin())).clamp(1.0, max_delay);
                let d0 = delay.floor() as usize;
                let frac = delay - d0 as f32;
                let wet = line[(self.fpos + n - d0) % n] * (1.0 - frac) + line[(self.fpos + n - d0 - 1) % n] * frac;
                let dry = buf[i];
                line[self.fpos] = flush_tiny(dry + wet * feedback);
                buf[i] = dry * (1.0 - 0.5 * amount) + wet * 0.5 * amount;
            }
            self.fpos = (self.fpos + 1) % n;
            self.fphase = (self.fphase + inc) % 1.0;
        }
    }

    /// Noise gate: the stereo peak goes through an envelope follower (instant rise, 100 ms
    /// release). The gate opens when the envelope is above the threshold and closes once it has stayed
    /// below the threshold - 6 dB for a 20 ms hold. The gain moves toward 1 with a 2 ms time constant
    /// and toward 0 with an 80 ms one. Output is dry * (1 - mix) + dry * gain * mix.
    fn apply_gate(&mut self, l: &mut [f32], r: &mut [f32], threshold_db: f32, mix: f32, sr: f32) {
        let open_level = 10f32.powf(threshold_db.clamp(-80.0, 0.0) / 20.0);
        let close_level = open_level * 10f32.powf(-6.0 / 20.0);
        let release = (-1.0 / (0.1 * sr)).exp();
        let up = 1.0 - (-1.0 / (0.002 * sr)).exp();
        let down = 1.0 - (-1.0 / (0.08 * sr)).exp();
        let hold_samples = (0.02 * sr) as usize;
        for i in 0..l.len() {
            let level = l[i].abs().max(r[i].abs());
            self.gate_env = flush_tiny(if level > self.gate_env { level } else { self.gate_env * release });
            if self.gate_env > open_level {
                self.gate_open = true;
            }
            if self.gate_env >= close_level {
                self.gate_hold = hold_samples;
            } else if self.gate_open {
                if self.gate_hold > 0 {
                    self.gate_hold -= 1;
                } else {
                    self.gate_open = false;
                }
            }
            let (target, coef) = if self.gate_open { (1.0, up) } else { (0.0, down) };
            self.gate_gain = flush_tiny(self.gate_gain + (target - self.gate_gain) * coef);
            let g = (1.0 - mix) + self.gate_gain * mix;
            l[i] *= g;
            r[i] *= g;
        }
    }

    fn apply_delay(&mut self, l: &mut [f32], r: &mut [f32], delay: f32, delay_samples: usize, feedback: f32) {
        if delay <= 0.001 {
            return;
        }
        let fb = feedback.clamp(0.0, 0.88);
        let n = self.delay_l.len();
        let ds = delay_samples.clamp(1, n - 1);
        for i in 0..l.len() {
            let rp = (self.dpos + n - ds) % n;
            let dl = self.delay_l[rp];
            let dr = self.delay_r[rp];
            self.delay_l[self.dpos] = l[i] + dr * fb;
            self.delay_r[self.dpos] = r[i] + dl * fb;
            self.dpos = (self.dpos + 1) % n;
            l[i] += dl * delay;
            r[i] += dr * delay;
        }
    }

    fn apply_reverb(&mut self, l: &mut [f32], r: &mut [f32], reverb: f32) {
        if reverb <= 0.001 {
            return;
        }
        for i in 0..l.len() {
            let input = (l[i] + r[i]) * 0.5 * 0.3;
            let mut acc_l = 0.0;
            let mut acc_r = 0.0;
            for (k, (buf, pos, store)) in self.combs.iter_mut().enumerate() {
                let y = buf[*pos];
                *store = y * 0.7 + *store * 0.3;
                buf[*pos] = input + *store * 0.82;
                *pos = (*pos + 1) % buf.len();
                if k % 2 == 0 {
                    acc_l += y;
                } else {
                    acc_r += y;
                }
            }
            let mut y = (acc_l + acc_r) * 0.5;
            for (buf, pos) in self.allp.iter_mut() {
                let bv = buf[*pos];
                let o = -y + bv;
                buf[*pos] = y + bv * 0.5;
                *pos = (*pos + 1) % buf.len();
                y = o;
            }
            l[i] += (y * 0.6 + acc_l * 0.2) * reverb;
            r[i] += (y * 0.6 + acc_r * 0.2) * reverb;
        }
    }

    /// Feed-forward compressor: a stereo-linked peak detector, an attack/release envelope follower on
    /// that peak, and a hard-knee gain computer in dB on the envelope. `mix` blends the compressed signal
    /// with the dry one. With a sidechain `key` (one peak per sample, as long as `l`), the detector follows
    /// the key instead of the input, so another track's level sets this track's gain reduction.
    fn apply_compressor(&mut self, l: &mut [f32], r: &mut [f32], key: Option<&[f32]>, c: Compressor, mix: f32, sr: f32) {
        let att = 1.0 - (-1.0 / (c.attack_ms.max(0.01) * 0.001 * sr)).exp();
        let rel = 1.0 - (-1.0 / (c.release_ms.max(0.01) * 0.001 * sr)).exp();
        // Above the threshold, each dB of overshoot leaves 1/ratio dB at the output.
        let reduce_share = 1.0 - 1.0 / c.ratio.max(1.0);
        for i in 0..l.len() {
            let peak = match key {
                Some(k) => k.get(i).copied().unwrap_or(0.0),
                None => l[i].abs().max(r[i].abs()),
            };
            // the envelope follows a rising peak at the attack rate and a falling one at the release rate
            let coeff = if peak > self.comp_env { att } else { rel };
            self.comp_env += coeff * (peak - self.comp_env);
            // Flush a decayed envelope to zero: otherwise it settles at a subnormal value on silence,
            // which is slow to compute on CPUs that don't flush subnormals themselves.
            if self.comp_env < 1e-9 {
                self.comp_env = 0.0;
            }
            let over_db = (20.0 * self.comp_env.max(1e-6).log10() - c.threshold_db).max(0.0);
            let reduction_db = over_db * reduce_share;
            let gain = 10f32.powf((c.makeup_db - reduction_db) / 20.0);
            l[i] = l[i] * (1.0 - mix) + l[i] * gain * mix;
            r[i] = r[i] * (1.0 - mix) + r[i] * gain * mix;
        }
    }

    /// Process low-pass, delay and reverb in place. `delay_samples` is a dotted 1/8 at the current tempo.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], lowpass: f32, delay: f32, reverb: f32, delay_samples: usize, sr: f32) {
        self.apply_filter(l, r, lowpass, FilterMode::LowPass, 0.1, 1.0, sr);
        self.apply_delay(l, r, delay, delay_samples, 0.45);
        self.apply_reverb(l, r, reverb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 44100.0;

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn every_instrument_sounds_and_finishes() {
        let audio = sine_audio(220.0, 1.0);
        for kind in InstKind::ALL {
            let mut v = Voice::new(0, kind, kind.default_params(), 60, 0.0, 0.8, 0.2, false, 7);
            let mut peak = 0.0f32;
            let mut frames = 0;
            while frames < SR as usize * 10 && !v.done {
                let x = v.sample_lr(SR, Some(&audio)).0;
                assert!(x.is_finite(), "{kind:?} produced a non-finite sample");
                peak = peak.max(x.abs());
                frames += 1;
            }
            assert!(peak > 0.01, "{kind:?} peak {peak}");
            assert!(v.done, "{kind:?} never finished");
        }
    }

    fn sine_audio(hz: f32, secs: f32) -> SampleAudio {
        let n = (SR * secs) as usize;
        SampleAudio::new(SR as u32, (0..n).map(|i| (TAU * hz * i as f32 / SR).sin() * 0.5).collect(), None)
    }

    /// Upward zero crossings of the left side over `frames` samples of a held note.
    fn crossings(v: &mut Voice, audio: Option<&SampleAudio>, frames: usize) -> usize {
        let mut prev = 0.0f32;
        let mut count = 0;
        for _ in 0..frames {
            let x = v.sample_lr(SR, audio).0;
            if prev < 0.0 && x >= 0.0 {
                count += 1;
            }
            prev = x;
        }
        count
    }

    #[test]
    fn sampler_plays_at_root_and_resamples_other_keys() {
        let audio = sine_audio(441.0, 1.0);
        let p = InstKind::Sampler.default_params();
        let mut root = Voice::new(0, InstKind::Sampler, p, 60, 0.0, 1.0, 10.0, false, 1);
        let mut up = Voice::new(0, InstKind::Sampler, p, 72, 0.0, 1.0, 10.0, false, 1);
        let mut moved_root = Voice::new(0, InstKind::Sampler, p, 72, 0.0, 1.0, 10.0, false, 1).with_root_key(72);
        let frames = SR as usize / 4;
        let (a, b, c) = (crossings(&mut root, Some(&audio), frames), crossings(&mut up, Some(&audio), frames), crossings(&mut moved_root, Some(&audio), frames));
        assert!((a as i32 - 110).abs() <= 1, "root key plays the file's own pitch: {a}");
        assert!((b as i32 - 2 * a as i32).abs() <= 2, "an octave up doubles the pitch: {a} -> {b}");
        assert!((c as i32 - a as i32).abs() <= 1, "the root key plays the original pitch: {c}");
        // an octave up reads the file twice as fast, so it ends in half the time
        let mut v = Voice::new(0, InstKind::Sampler, p, 72, 0.0, 1.0, 10.0, false, 1);
        let mut n = 0;
        while !v.done && n < SR as usize * 2 {
            v.sample_lr(SR, Some(&audio));
            n += 1;
        }
        assert!((n as i32 - SR as i32 / 2).abs() < 10, "{n}");
    }

    #[test]
    fn sampler_without_audio_is_silent_and_finishes() {
        let mut v = Voice::new(0, InstKind::Sampler, InstKind::Sampler.default_params(), 60, 0.0, 1.0, 1.0, false, 1);
        assert_eq!(v.sample_lr(SR, None), (0.0, 0.0));
        assert!(v.done);
    }

    #[test]
    fn sampler_keeps_stereo_sides_apart() {
        let audio = SampleAudio::new(SR as u32, vec![0.5; 1000], Some(vec![-0.25; 1000]));
        let mut v = Voice::new(0, InstKind::Sampler, InstKind::Sampler.default_params(), 60, 0.0, 1.0, 10.0, false, 1);
        for _ in 0..200 {
            v.sample_lr(SR, Some(&audio));
        }
        let (l, r) = v.sample_lr(SR, Some(&audio));
        assert!(l > 0.4 && r < -0.2, "{l} {r}");
    }

    #[test]
    fn sampler_cutoff_moving_through_fully_open_does_not_click() {
        // a steady file: anything but a smooth output is the filter switching in or out
        let audio = SampleAudio::new(SR as u32, vec![0.8; SR as usize], None);
        let mut p = InstKind::Sampler.default_params();
        p.cutoff = 1.0;
        p.sustain = 1.0;
        let mut v = Voice::new(0, InstKind::Sampler, p, 60, 0.0, 1.0, 10.0, false, 1);
        let mut prev = 0.0;
        for _ in 0..4000 {
            prev = v.sample_lr(SR, Some(&audio)).0;
        }
        let mut biggest = 0.0f32;
        for (at, cutoff) in [(0, 0.5), (3000, 1.0), (6000, 0.998), (9000, 1.0)] {
            v.set_cutoff(cutoff);
            for _ in at..at + 3000 {
                let x = v.sample_lr(SR, Some(&audio)).0;
                biggest = biggest.max((x - prev).abs());
                prev = x;
            }
        }
        assert!(biggest < 0.02, "largest jump between samples {biggest}");
        // once back fully open and settled, the file plays untouched
        assert!((prev - 0.8).abs() < 1e-3, "{prev}");
    }

    #[test]
    fn lfo_off_leaves_every_instrument_unchanged() {
        let audio = sine_audio(220.0, 0.5);
        for kind in InstKind::ALL {
            let base = kind.default_params();
            let mut other = base;
            other.lfo_rate = 13.0;
            other.lfo_target = LfoTarget::Cutoff;
            let mut a = Voice::new(0, kind, base, 60, 0.0, 0.8, 0.2, false, 7);
            let mut b = Voice::new(0, kind, other, 60, 0.0, 0.8, 0.2, false, 7);
            for _ in 0..4000 {
                assert_eq!(a.sample_lr(SR, Some(&audio)), b.sample_lr(SR, Some(&audio)), "{kind:?}");
            }
        }
    }

    #[test]
    fn lfo_moves_pitch_and_cutoff() {
        // pitch: a slow, deep LFO starting upward raises the pitch over its first quarter cycle
        let mut p = InstKind::Lead.default_params();
        p.sustain = 1.0;
        p.lfo_rate = 1.0;
        p.lfo_amount = 1.0;
        let plain = InstKind::Lead.default_params();
        let frames = SR as usize / 4;
        let mut still = Voice::new(0, InstKind::Lead, plain, 57, 0.0, 1.0, 10.0, false, 3);
        let mut wobble = Voice::new(0, InstKind::Lead, p, 57, 0.0, 1.0, 10.0, false, 3);
        let (a, b) = (crossings(&mut still, None, frames), crossings(&mut wobble, None, frames));
        assert!(b > a + 2, "pitch LFO raises the pitch: {a} -> {b}");
        // cutoff: on a sampler the LFO brings in the filter, so the output differs from the dry file
        let audio = sine_audio(3000.0, 0.5);
        let mut q = InstKind::Sampler.default_params();
        q.cutoff = 0.7;
        let mut dry = Voice::new(0, InstKind::Sampler, q, 60, 0.0, 1.0, 10.0, false, 1);
        q.lfo_target = LfoTarget::Cutoff;
        q.lfo_amount = 1.0;
        q.lfo_rate = 4.0;
        let mut swept = Voice::new(0, InstKind::Sampler, q, 60, 0.0, 1.0, 10.0, false, 1);
        let x: Vec<f32> = (0..8000).map(|_| dry.sample_lr(SR, Some(&audio)).0).collect();
        let y: Vec<f32> = (0..8000).map(|_| swept.sample_lr(SR, Some(&audio)).0).collect();
        assert!((rms(&x) - rms(&y)).abs() > 0.01, "{} vs {}", rms(&x), rms(&y));
    }

    #[test]
    fn midi_pitch() {
        assert!((midi_hz(69.0) - 440.0).abs() < 1e-3);
        assert!((midi_hz(57.0) - 220.0).abs() < 1e-3);
    }

    #[test]
    fn rng_is_deterministic_and_bounded() {
        let (mut a, mut b) = (Rng::new(99), Rng::new(99));
        for _ in 0..1000 {
            let x = a.next();
            assert_eq!(x, b.next());
            assert!((-1.0..=1.0).contains(&x));
        }
        let mut z = Rng::new(0);
        assert!((0..10).any(|_| z.next() != 0.0));
    }

    #[test]
    fn delay_repeats_an_impulse_after_the_delay_time() {
        let mut fx = InsertFx::new(SR);
        let mut l = vec![0.0f32; 1500];
        let mut r = vec![0.0f32; 1500];
        l[0] = 1.0;
        fx.process(&mut l, &mut r, 1.0, 1.0, 0.0, 1000, SR);
        assert!((l[1000] - 1.0).abs() < 1e-6, "{}", l[1000]);
        assert!(l[1..1000].iter().all(|v| *v == 0.0));
        assert!(r.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn lowpass_reduces_noise_energy() {
        let mut rng = Rng::new(5);
        let mut l: Vec<f32> = (0..20000).map(|_| rng.next()).collect();
        let mut r = l.clone();
        let before = rms(&l);
        InsertFx::new(SR).process(&mut l, &mut r, 0.2, 0.0, 0.0, 1000, SR);
        assert!(rms(&l) < before * 0.5, "{} vs {before}", rms(&l));
    }

    #[test]
    fn reverb_leaves_a_tail() {
        let mut l = vec![0.0f32; 2205];
        let mut r = vec![0.0f32; 2205];
        l[0] = 1.0;
        r[0] = 1.0;
        InsertFx::new(SR).process(&mut l, &mut r, 1.0, 0.0, 0.5, 1000, SR);
        assert!(l.iter().all(|v| v.is_finite()));
        assert!(l[1500..].iter().any(|v| v.abs() > 1e-6));
    }

    #[test]
    fn new_effects_process_cleanly_and_respect_slot_bypass_and_mix() {
        let mut ins = Insert::new(1);
        ins.slots[0] = Some(FxKind::Eq);
        ins.slots[1] = Some(FxKind::Drive);
        ins.slots[2] = Some(FxKind::Chorus);
        ins.slots[3] = Some(FxKind::Compressor);
        ins.slots[4] = Some(FxKind::Limiter);
        ins.eq_low = 6.0;
        ins.eq_high = -6.0;
        ins.drive = 0.7;
        ins.chorus = 0.5;
        ins.compressor = Some(Compressor { threshold_db: -24.0, ratio: 6.0, ..Compressor::default() });
        let mut l: Vec<f32> = (0..1024).map(|i| (i as f32 * 0.08).sin() * 0.9).collect();
        let mut r = l.clone();
        let dry = l.clone();
        InsertFx::new(SR).process_insert(&mut l, &mut r, &ins, LiveKnobs::of(&ins), None, 1333.33, SR);
        assert!(l.iter().all(|v| v.is_finite()) && r.iter().all(|v| v.is_finite()));
        assert!(l != dry, "active slots should process signal");
        assert!(l != r, "stereo chorus should widen L/R");

        // Bypass all slots -> output matches input
        ins.slot_enabled.fill(false);
        let mut l2 = dry.clone();
        let mut r2 = dry.clone();
        InsertFx::new(SR).process_insert(&mut l2, &mut r2, &ins, LiveKnobs::of(&ins), None, 1333.33, SR);
        assert_eq!(l2, dry);
        assert_eq!(r2, dry);
    }

    #[test]
    fn biquad_eq_response_is_flat_at_zero_and_boosts_intended_bands() {
        assert!(eq3_response_db(0.0, 0.0, 0.0, 100.0, SR).abs() < 1e-4);
        assert!(eq3_response_db(0.0, 0.0, 0.0, 1000.0, SR).abs() < 1e-4);
        assert!(eq3_response_db(0.0, 0.0, 0.0, 8000.0, SR).abs() < 1e-4);
        // Low shelf +6 dB boosts 40 Hz by ~6 dB and barely touches 4 kHz
        let lo = eq3_response_db(6.0, 0.0, 0.0, 40.0, SR);
        let hi_leak = eq3_response_db(6.0, 0.0, 0.0, 4000.0, SR);
        assert!((lo - 6.0).abs() < 0.8, "low shelf at 40 Hz: {lo} dB");
        assert!(hi_leak.abs() < 0.5, "low shelf leak at 4 kHz: {hi_leak} dB");
        // Peaking +6 dB peaks right at EQ_MID_HZ
        let mid = eq3_response_db(0.0, 6.0, 0.0, EQ_MID_HZ, SR);
        assert!((mid - 6.0).abs() < 0.1, "peaking at 1 kHz: {mid} dB");
    }

    /// Run the compressor over a constant level and return the last output sample.
    fn comp_settle(c: Compressor, level: f32, n: usize) -> f32 {
        let mut fx = InsertFx::new(SR);
        let mut l = vec![level; n];
        let mut r = vec![level; n];
        fx.apply_compressor(&mut l, &mut r, None, c, 1.0, SR);
        *l.last().unwrap()
    }

    #[test]
    fn compressor_sidechain_key_drives_the_gain_instead_of_the_input() {
        let c = Compressor { threshold_db: -30.0, ratio: 10.0, attack_ms: 0.5, release_ms: 50.0, makeup_db: 0.0 };
        // A quiet input under the threshold, keyed by a loud signal: reduced.
        let mut fx = InsertFx::new(SR);
        let (mut l, mut r) = (vec![0.01f32; 2048], vec![0.01f32; 2048]);
        fx.apply_compressor(&mut l, &mut r, Some(&[0.9f32; 2048]), c, 1.0, SR);
        assert!(l[2047] < 0.01 * 0.1, "a loud key ducks a quiet input: {}", l[2047]);
        // A loud input keyed by silence: untouched.
        let mut fx = InsertFx::new(SR);
        let (mut l, mut r) = (vec![0.9f32; 2048], vec![0.9f32; 2048]);
        fx.apply_compressor(&mut l, &mut r, Some(&[0.0f32; 2048]), c, 1.0, SR);
        assert_eq!(l[2047], 0.9, "a silent key leaves a loud input alone");
    }

    #[test]
    fn compressor_envelope_decays_to_zero_not_to_a_subnormal() {
        let c = Compressor { threshold_db: -30.0, ratio: 10.0, attack_ms: 0.5, release_ms: 50.0, makeup_db: 0.0 };
        let mut fx = InsertFx::new(SR);
        let (mut l, mut r) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        fx.apply_compressor(&mut l, &mut r, Some(&[1.0f32; 4096]), c, 1.0, SR);
        // ten seconds of a silent key: the envelope must end at exactly zero
        for _ in 0..(10.0 * SR) as usize / 4096 {
            fx.apply_compressor(&mut l, &mut r, Some(&[0.0f32; 4096]), c, 1.0, SR);
        }
        assert_eq!(fx.comp_env, 0.0, "envelope {:e} is subnormal: {}", fx.comp_env, fx.comp_env.is_subnormal());
    }

    #[test]
    fn compressor_reduces_gain_above_threshold_by_the_ratio() {
        let c = Compressor { threshold_db: -18.0, ratio: 4.0, attack_ms: 1.0, release_ms: 50.0, makeup_db: 0.0 };
        let level = 0.5f32; // about -6 dBFS, 12 dB over the threshold
        let out = comp_settle(c, level, (SR * 0.5) as usize);
        // Above the threshold 12 dB of overshoot at 4:1 leaves 3 dB, so 9 dB is taken off.
        let reduction_db = (20.0 * level.log10() - c.threshold_db) * (1.0 - 1.0 / c.ratio);
        let want = level * 10f32.powf(-reduction_db / 20.0);
        assert!((reduction_db - 9.0).abs() < 0.1, "reduction {reduction_db} dB");
        assert!((out - want).abs() < 1e-3, "out {out}, want {want}");
    }

    #[test]
    fn compressor_leaves_signal_below_threshold_alone() {
        let level = 0.05f32; // about -26 dBFS, below the -18 dB default threshold
        let mut fx = InsertFx::new(SR);
        let mut l = vec![level; 4096];
        let mut r = l.clone();
        fx.apply_compressor(&mut l, &mut r, None, Compressor::default(), 1.0, SR);
        assert!(l.iter().chain(r.iter()).all(|v| (v - level).abs() < 1e-6), "no gain change below the threshold");
    }

    #[test]
    fn compressor_makeup_gain_applies_below_threshold() {
        let c = Compressor { makeup_db: 6.0, ..Compressor::default() };
        let out = comp_settle(c, 0.05, 4096);
        assert!((out - 0.05 * 10f32.powf(6.0 / 20.0)).abs() < 1e-4, "out {out}");
    }

    #[test]
    fn compressor_ratio_one_is_transparent_and_mix_zero_is_dry() {
        let out = comp_settle(Compressor { ratio: 1.0, ..Compressor::default() }, 0.5, 4096);
        assert!((out - 0.5).abs() < 1e-5, "ratio 1 must not reduce: {out}");
        let mut fx = InsertFx::new(SR);
        let mut l = vec![0.5f32; 4096];
        let mut r = l.clone();
        fx.apply_compressor(&mut l, &mut r, None, Compressor::default(), 0.0, SR);
        assert!(l.iter().all(|v| *v == 0.5), "mix 0 keeps the dry signal");
    }

    #[test]
    fn compressor_gain_is_steady_on_a_steady_tone() {
        // A 1 kHz tone at 0.8 peak: the gain must not ripple at the signal rate, and the reduction settles on
        // the 4:1 law (12.05 dB at this level). The attack is short enough to catch each peak: a slow attack
        // spanning several cycles averages the tone and settles lower, which is what attack time means.
        let c = Compressor { threshold_db: -18.0, ratio: 4.0, attack_ms: 0.1, release_ms: 50.0, makeup_db: 0.0 };
        let n = (SR * 0.4) as usize;
        let input: Vec<f32> = (0..n).map(|i| 0.8 * (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin()).collect();
        let mut fx = InsertFx::new(SR);
        let mut l = input.clone();
        let mut r = input.clone();
        fx.apply_compressor(&mut l, &mut r, None, c, 1.0, SR);
        let reductions: Vec<f32> = (n - 4410..n).filter(|&i| input[i].abs() > 0.01).map(|i| -20.0 * (l[i] / input[i]).log10()).collect();
        let lo = reductions.iter().cloned().fold(f32::MAX, f32::min);
        let hi = reductions.iter().cloned().fold(f32::MIN, f32::max);
        let mean = reductions.iter().sum::<f32>() / reductions.len() as f32;
        assert!(hi - lo < 0.5, "gain ripples by {} dB on a steady tone", hi - lo);
        assert!((mean - 12.05).abs() < 0.5, "settled reduction {mean} dB, expected about 12.05");
    }

    #[test]
    fn compressor_attack_sets_how_fast_reduction_arrives() {
        let fast = comp_settle(Compressor { attack_ms: 1.0, ..Compressor::default() }, 0.5, 441); // 10 ms in
        let slow = comp_settle(Compressor { attack_ms: 100.0, ..Compressor::default() }, 0.5, 441);
        assert!(fast < slow, "fast attack {fast} should be quieter than slow attack {slow} after 10 ms");
    }

    const FX_SR: f32 = 48000.0;

    /// Runs `input` (the same on both channels) through `process_insert` in blocks of 256.
    fn run_insert(fx: &mut InsertFx, ins: &Insert, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(input.len());
        for chunk in input.chunks(256) {
            let mut l = chunk.to_vec();
            let mut r = chunk.to_vec();
            fx.process_insert(&mut l, &mut r, ins, LiveKnobs::of(ins), None, FX_SR * 0.5, FX_SR);
            out.extend_from_slice(&l);
        }
        out
    }

    fn sine(amp: f32, secs: f32) -> Vec<f32> {
        (0..(FX_SR * secs) as usize).map(|i| amp * (std::f32::consts::TAU * 440.0 * i as f32 / FX_SR).sin()).collect()
    }

    fn peak(v: &[f32]) -> f32 {
        v.iter().fold(0.0, |m, x| m.max(x.abs()))
    }

    fn modulation_effect_checks(kind: FxKind, set_amount: fn(&mut Insert, f32)) {
        let input = sine(0.5, 1.0);
        let mut ins = Insert::new(1);
        let unloaded = run_insert(&mut InsertFx::new(FX_SR), &ins, &input);
        assert!(unloaded.iter().zip(&input).all(|(a, b)| a.to_bits() == b.to_bits()), "{kind:?}: an empty slot leaves the signal alone");
        ins.slots[0] = Some(kind);
        set_amount(&mut ins, 1.0);
        let mut fx = InsertFx::new(FX_SR);
        let out = run_insert(&mut fx, &ins, &input);
        let diff = out.iter().zip(&input).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(diff > 0.01, "{kind:?} changes the sound (max difference {diff})");
        assert!(out.iter().all(|v| v.is_finite()), "{kind:?} stays finite");
        assert!(peak(&out) <= 1.5, "{kind:?} peak {}", peak(&out));
        let tail = run_insert(&mut fx, &ins, &vec![0.0; (FX_SR * 2.0) as usize]);
        assert!(tail[tail.len() - 256..].iter().all(|v| *v == 0.0 || v.abs() < 1e-12), "{kind:?} decays to silence");
    }

    #[test]
    fn phaser_changes_the_sound_stays_bounded_and_decays() {
        modulation_effect_checks(FxKind::Phaser, |ins, v| ins.phaser = v);
    }

    #[test]
    fn flanger_changes_the_sound_stays_bounded_and_decays() {
        modulation_effect_checks(FxKind::Flanger, |ins, v| ins.flanger = v);
    }

    #[test]
    fn gate_closes_below_the_threshold_and_opens_above_it() {
        let mut ins = Insert::new(1);
        ins.slots[0] = Some(FxKind::Gate);
        ins.gate_threshold_db = -40.0;
        let quiet = run_insert(&mut InsertFx::new(FX_SR), &ins, &sine(0.001, 0.4));
        assert!(peak(&quiet[(FX_SR * 0.3) as usize..]) < 0.0001, "a -60 dBFS tone is gated");
        let loud = run_insert(&mut InsertFx::new(FX_SR), &ins, &sine(0.1, 0.2));
        let p = peak(&loud[(FX_SR * 0.05) as usize..]);
        assert!((20.0 * (p / 0.1).log10()).abs() < 1.0, "a -20 dBFS tone passes: peak {p}");
    }

    #[test]
    fn gate_with_no_mix_or_no_slot_is_transparent() {
        let input = sine(0.001, 0.2);
        let mut ins = Insert::new(1);
        let unloaded = run_insert(&mut InsertFx::new(FX_SR), &ins, &input);
        assert!(unloaded.iter().zip(&input).all(|(a, b)| a.to_bits() == b.to_bits()));
        ins.slots[0] = Some(FxKind::Gate);
        ins.slot_mix[0] = 0.0;
        let dry = run_insert(&mut InsertFx::new(FX_SR), &ins, &input);
        assert!(dry.iter().zip(&input).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn invert_negates_the_output_even_with_no_slot_loaded() {
        let input = sine(0.5, 0.1);
        let mut ins = Insert::new(1);
        ins.invert = true;
        let out = run_insert(&mut InsertFx::new(FX_SR), &ins, &input);
        assert!(out.iter().zip(&input).all(|(a, b)| *a == -*b));
    }
}
