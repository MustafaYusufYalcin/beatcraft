//! Project data: channels, patterns, playlist, mixer, and the timing and gain rules BeatCraft uses.

use serde::{Deserialize, Serialize};

// ---- timing, range and gain constants ----
pub const DEFAULT_TEMPO: f32 = 140.0;
pub const PPQ: u32 = 96; // ticks per quarter note
pub const STEPS_PER_BEAT: u32 = 4; // 1/16 steps
pub const MAX_PATTERNS: usize = 999;
pub const BEATS_PER_BAR: u32 = 4;
pub const STEP_TICKS: u32 = PPQ / 4; // 24
pub const STEPS_PER_BAR: u32 = BEATS_PER_BAR * PPQ / STEP_TICKS; // 16
pub const DEFAULT_PATTERN_STEPS: usize = 16;
pub const BAR_TICKS: u32 = STEPS_PER_BAR * STEP_TICKS;
pub const MAX_SONG_BARS: u32 = 1000;
pub const MAX_TICKS: u32 = MAX_SONG_BARS * BAR_TICKS;
pub const TEMPO_MIN: f32 = 20.0;
pub const TEMPO_MAX: f32 = 400.0;
pub const SWING_MAX_DELAY: f32 = 0.5;
pub const SAMPLE_RATE: u32 = 44100;
pub const CHANNEL_DEFAULT_VOLUME: f32 = 0.8;
pub const CHANNEL_DEFAULT_PAN: f32 = 0.0;
/// Fader position that is 0 dB; the top of the fader is (1 / FADER_UNITY)^3, about +5.8 dB.
pub const FADER_UNITY: f32 = 0.8;

/// Cubic taper: fine control at low levels. x in 0..1 (and a little above) -> linear gain, 1 is 0 dB.
pub fn taper(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    x * x * x
}

/// Channel volume knob (0..1) to linear gain: 1.0 is 0 dB.
pub fn channel_gain(v: f32) -> f32 {
    taper(v)
}

/// Snap a swing amount to whole percent.
pub fn snap_swing(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 100.0).round() / 100.0
}
/// The count-in lengths the app offers, in bars. 0 means no count-in.
pub const COUNT_IN_BARS: [u8; 4] = [0, 1, 2, 4];
/// Keeps a count-in length on the offered list: the longest one not above `bars`.
pub fn snap_count_in(bars: u8) -> u8 {
    COUNT_IN_BARS.iter().copied().filter(|&b| b <= bars).max().unwrap_or(0)
}
pub const MIXER_INSERTS: usize = 125;
pub const MIXER_TRACKS: usize = MIXER_INSERTS + 2; // master + inserts + current
pub const FX_SLOTS: usize = 10;
pub const PLAYLIST_TRACKS: usize = 500;
pub const ROOT_KEY: u8 = 60; // C5 in this app's naming

/// Mixer fader position (0..1) to linear gain: FADER_UNITY (0.8) is 0 dB, the top is about +5.8 dB.
pub fn fader_gain(v: f32) -> f32 {
    taper(v / FADER_UNITY)
}

pub fn fader_db(v: f32) -> f32 {
    let g = fader_gain(v);
    if g <= 0.000_01 {
        f32::NEG_INFINITY
    } else {
        20.0 * g.log10()
    }
}

/// Constant-power pan law. pan in -1..1 -> (left, right) gains, both 1/sqrt(2) at centre.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (a.cos(), a.sin())
}

/// Where an item at index `i` ends up when the item at `from` is moved to `to` in the same list.
pub fn moved_index(i: usize, from: usize, to: usize) -> usize {
    if i == from {
        to
    } else if from < to && i > from && i <= to {
        i - 1
    } else if to < from && i >= to && i < from {
        i + 1
    } else {
        i
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstKind {
    Kick,
    Snare,
    Clap,
    HiHat,
    OpenHat,
    Tom,
    Bass,
    Sub808,
    Lead,
    Pad,
    Pluck,
    Keys,
    Bell,
    /// Plays an audio file chosen by the user (see [`SampleSlot`]).
    Sampler,
}

impl InstKind {
    pub const ALL: [InstKind; 14] = [
        InstKind::Kick,
        InstKind::Snare,
        InstKind::Clap,
        InstKind::HiHat,
        InstKind::OpenHat,
        InstKind::Tom,
        InstKind::Bass,
        InstKind::Sub808,
        InstKind::Lead,
        InstKind::Pad,
        InstKind::Pluck,
        InstKind::Keys,
        InstKind::Bell,
        InstKind::Sampler,
    ];
    /// The instruments to offer in the menus. Without file access (the web build) nothing can load a
    /// sample, so the Sampler, which would stay silent, is left out.
    pub fn offered(file_access: bool) -> impl Iterator<Item = InstKind> {
        InstKind::ALL.into_iter().filter(move |k| file_access || *k != InstKind::Sampler)
    }
    pub fn label(self) -> &'static str {
        match self {
            InstKind::Kick => "Kick",
            InstKind::Snare => "Snare",
            InstKind::Clap => "Clap",
            InstKind::HiHat => "Hat",
            InstKind::OpenHat => "Open hat",
            InstKind::Tom => "Tom",
            InstKind::Bass => "Sub bass",
            InstKind::Sub808 => "808 bass",
            InstKind::Lead => "Saw lead",
            InstKind::Pad => "Warm pad",
            InstKind::Pluck => "Pluck",
            InstKind::Keys => "E-keys",
            InstKind::Bell => "FM bell",
            InstKind::Sampler => "Sampler",
        }
    }
    pub fn is_drum(self) -> bool {
        matches!(self, InstKind::Kick | InstKind::Snare | InstKind::Clap | InstKind::HiHat | InstKind::OpenHat | InstKind::Tom)
    }
    pub fn default_params(self) -> SynthParams {
        let mut p = SynthParams::default();
        match self {
            InstKind::Bass => {
                p.attack = 0.003;
                p.decay = 0.25;
                p.sustain = 0.8;
                p.release = 0.08;
                p.cutoff = 0.35;
            }
            InstKind::Sub808 => {
                p.attack = 0.002;
                p.decay = 0.95;
                p.sustain = 0.2;
                p.release = 0.14;
                p.cutoff = 0.45;
                p.reso = 0.08;
                p.tone = 0.45;
            }
            InstKind::Lead => {
                p.attack = 0.005;
                p.decay = 0.3;
                p.sustain = 0.6;
                p.release = 0.18;
                p.cutoff = 0.65;
                p.reso = 0.3;
            }
            InstKind::Pad => {
                p.attack = 0.45;
                p.decay = 0.8;
                p.sustain = 0.8;
                p.release = 0.9;
                p.cutoff = 0.45;
            }
            InstKind::Pluck => {
                p.attack = 0.001;
                p.decay = 0.22;
                p.sustain = 0.0;
                p.release = 0.15;
                p.cutoff = 0.7;
                p.reso = 0.2;
            }
            InstKind::Keys => {
                p.attack = 0.002;
                p.decay = 1.2;
                p.sustain = 0.25;
                p.release = 0.35;
                p.cutoff = 0.8;
            }
            InstKind::Bell => {
                p.attack = 0.001;
                p.decay = 1.4;
                p.sustain = 0.05;
                p.release = 0.7;
                p.cutoff = 0.95;
                p.tone = 0.55;
            }
            InstKind::Sampler => {
                // plays the file as it is while the note is held, with a short fade at the end
                p.attack = 0.001;
                p.decay = 0.3;
                p.sustain = 1.0;
                p.release = 0.3;
                p.cutoff = 1.0;
            }
            _ => {}
        }
        p
    }
}

/// What a channel's LFO moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LfoTarget {
    /// Vibrato: up to [`LFO_PITCH_SEMIS`] semitones either way at full amount.
    #[default]
    Pitch,
    /// Filter sweep: up to [`LFO_CUTOFF_OCTAVES`] octaves either way at full amount.
    Cutoff,
}

impl LfoTarget {
    pub const ALL: [LfoTarget; 2] = [LfoTarget::Pitch, LfoTarget::Cutoff];
    pub fn label(self) -> &'static str {
        match self {
            LfoTarget::Pitch => "Pitch",
            LfoTarget::Cutoff => "Cutoff",
        }
    }
}

/// LFO rate range in Hz, and the rate a channel starts with.
pub const LFO_RATE_MIN: f32 = 0.05;
pub const LFO_RATE_MAX: f32 = 20.0;
pub const LFO_RATE_DEFAULT: f32 = 5.0;
/// How far a full-amount LFO moves the pitch (semitones) or the cutoff (octaves), each way.
pub const LFO_PITCH_SEMIS: f32 = 2.0;
pub const LFO_CUTOFF_OCTAVES: f32 = 3.0;

fn default_lfo_rate() -> f32 {
    LFO_RATE_DEFAULT
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct SynthParams {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub cutoff: f32, // 0..1
    pub reso: f32,   // 0..1
    pub tone: f32,   // drum tone / osc detune 0..1
    /// LFO speed in Hz ([`LFO_RATE_MIN`]..[`LFO_RATE_MAX`]).
    #[serde(default = "default_lfo_rate")]
    pub lfo_rate: f32,
    /// LFO depth 0..1; 0 (the default) switches it off, so older projects sound the same.
    #[serde(default)]
    pub lfo_amount: f32,
    #[serde(default)]
    pub lfo_target: LfoTarget,
}

impl Default for SynthParams {
    fn default() -> Self {
        Self { attack: 0.001, decay: 0.3, sustain: 0.0, release: 0.1, cutoff: 1.0, reso: 0.0, tone: 0.5, lfo_rate: LFO_RATE_DEFAULT, lfo_amount: 0.0, lfo_target: LfoTarget::Pitch }
    }
}

fn default_root_key() -> u8 {
    ROOT_KEY
}

/// The audio file a [`InstKind::Sampler`] channel plays. The project saves the path and root key;
/// the audio is read again when the project is opened. A file that cannot be read leaves the
/// channel silent, with the reason in `error`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SampleSlot {
    pub path: String,
    /// The key that plays the file at its own pitch (60 = C5).
    #[serde(default = "default_root_key")]
    pub root_key: u8,
    #[serde(skip)]
    pub audio: Option<crate::sample::SampleAudio>,
    #[serde(skip)]
    pub error: Option<String>,
}

/// Two slots are the same edit when they name the same file and root key; the audio follows the path.
impl PartialEq for SampleSlot {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.root_key == other.root_key
    }
}

impl SampleSlot {
    /// Reads the file at `path`. Fails with the reason when it cannot be read.
    pub fn load(path: &str, root_key: u8) -> Result<SampleSlot, String> {
        let audio = crate::sample::read_wav(std::path::Path::new(path))?;
        Ok(SampleSlot { path: path.to_string(), root_key: root_key.min(127), audio: Some(audio), error: None })
    }

    /// Reads the file again (after opening a project). Never fails: an unreadable file leaves the
    /// slot silent and records why.
    pub fn reload(&mut self) {
        match crate::sample::read_wav(std::path::Path::new(&self.path)) {
            Ok(a) => {
                self.audio = Some(a);
                self.error = None;
            }
            Err(e) => {
                self.audio = None;
                self.error = Some(e);
            }
        }
    }

    /// The file name without its folders, for the UI.
    pub fn file_name(&self) -> String {
        std::path::Path::new(&self.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.clone())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Channel {
    pub name: String,
    pub kind: InstKind,
    pub volume: f32,
    pub pan: f32,
    pub pitch: f32, // semitones
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    pub insert: usize, // 0 = master, 1..=125 inserts
    pub color: [u8; 3],
    pub params: SynthParams,
    /// The audio file of a sampler channel. Kept when the instrument changes, so switching back
    /// to Sampler finds it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<SampleSlot>,
}

impl Channel {
    pub fn new(kind: InstKind, insert: usize) -> Self {
        Self {
            name: kind.label().to_string(),
            kind,
            volume: CHANNEL_DEFAULT_VOLUME,
            pan: CHANNEL_DEFAULT_PAN,
            pitch: 0.0,
            mute: false,
            solo: false,
            insert,
            color: default_color(kind),
            params: kind.default_params(),
            sample: None,
        }
    }

    /// Makes this a Sampler channel playing `slot`. A channel that was another instrument takes
    /// the Sampler's envelope and filter but keeps its LFO; a channel still named after its
    /// instrument is renamed after the file.
    pub fn make_sampler(&mut self, slot: SampleSlot) {
        if self.kind != InstKind::Sampler {
            let old = self.params;
            self.params = InstKind::Sampler.default_params();
            self.params.lfo_rate = old.lfo_rate;
            self.params.lfo_amount = old.lfo_amount;
            self.params.lfo_target = old.lfo_target;
            self.kind = InstKind::Sampler;
        }
        let generic = InstKind::ALL.iter().any(|k| self.name == k.label() || self.name.strip_prefix(k.label()).is_some_and(|rest| rest.trim().parse::<u32>().is_ok()));
        if generic || self.sample.as_ref().is_some_and(|s| self.name == file_stem(&s.path)) {
            let stem = file_stem(&slot.path);
            if !stem.is_empty() {
                self.name = stem;
            }
        }
        self.sample = Some(slot);
    }
}

fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn default_color(kind: InstKind) -> [u8; 3] {
    match kind {
        InstKind::Kick => [235, 120, 90],
        InstKind::Snare => [235, 170, 80],
        InstKind::Clap => [230, 200, 90],
        InstKind::HiHat | InstKind::OpenHat => [150, 210, 110],
        InstKind::Tom => [210, 140, 200],
        InstKind::Bass => [90, 170, 235],
        InstKind::Sub808 => [230, 95, 130],
        InstKind::Lead => [120, 140, 240],
        InstKind::Pad => [170, 120, 230],
        InstKind::Pluck => [90, 210, 200],
        InstKind::Keys => [220, 110, 160],
        InstKind::Bell => [130, 215, 245],
        InstKind::Sampler => [225, 185, 120],
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub key: u8,
    pub start: u32, // ticks
    pub len: u32,   // ticks
    pub vel: f32,
    #[serde(default)]
    pub muted: bool,
}

/// Lowest and highest per-step pitch offset, in semitones.
pub const STEP_PITCH_RANGE: f32 = 12.0;
/// Largest per-step start delay, as a fraction of a step.
pub const STEP_SHIFT_MAX: f32 = 0.95;

/// The per-step values beside velocity. All zero is neutral: the step plays as it always did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepParams {
    /// Semitones added to the channel's pitch, whole numbers from -12 to 12.
    pub pitch: f32,
    /// Added to the channel's pan, -1 (left) to 1 (right).
    pub pan: f32,
    /// Start delay as a fraction of one step, 0 to 0.95.
    pub shift: f32,
}

/// Which per-step value a command or the graph editor works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepParam {
    Velocity,
    Pitch,
    Pan,
    Shift,
}

impl StepParam {
    pub const ALL: [StepParam; 4] = [StepParam::Velocity, StepParam::Pitch, StepParam::Pan, StepParam::Shift];
    pub fn label(self) -> &'static str {
        match self {
            StepParam::Velocity => "Velocity",
            StepParam::Pitch => "Pitch",
            StepParam::Pan => "Pan",
            StepParam::Shift => "Shift",
        }
    }
    /// The value range and the value a reset puts back: (lowest, highest, neutral).
    pub fn range(self) -> (f32, f32, f32) {
        match self {
            StepParam::Velocity => (0.0, 1.0, 0.8),
            StepParam::Pitch => (-STEP_PITCH_RANGE, STEP_PITCH_RANGE, 0.0),
            StepParam::Pan => (-1.0, 1.0, 0.0),
            StepParam::Shift => (0.0, STEP_SHIFT_MAX, 0.0),
        }
    }
    /// `v` made valid for this value: clamped to the range, pitch rounded to whole semitones,
    /// anything not finite turned into the neutral value (0 for velocity, which turns the step off).
    pub fn clamp(self, v: f32) -> f32 {
        let (lo, hi, _) = self.range();
        if !v.is_finite() {
            return 0.0;
        }
        let v = v.clamp(lo, hi);
        if self == StepParam::Pitch {
            v.round()
        } else {
            v
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ChannelPattern {
    pub steps: Vec<f32>, // velocity, 0 = off
    pub notes: Vec<Note>,
    /// Per-step pitch offset in semitones, one per step (see `StepParams`). Absent in older files.
    #[serde(default)]
    pub step_pitch: Vec<f32>,
    /// Per-step pan offset, one per step. Absent in older files.
    #[serde(default)]
    pub step_pan: Vec<f32>,
    /// Per-step start delay as a fraction of a step, one per step. Absent in older files.
    #[serde(default)]
    pub step_shift: Vec<f32>,
}

impl ChannelPattern {
    /// Sizes the velocities and the per-step values to `n` steps; new steps are off and neutral.
    pub fn resize_steps(&mut self, n: usize) {
        self.steps.resize(n, 0.0);
        self.step_pitch.resize(n, 0.0);
        self.step_pan.resize(n, 0.0);
        self.step_shift.resize(n, 0.0);
    }
    /// Whether every per-step list holds exactly `n` values.
    pub fn is_sized(&self, n: usize) -> bool {
        self.steps.len() == n && self.step_pitch.len() == n && self.step_pan.len() == n && self.step_shift.len() == n
    }
    /// The per-step values of step `s`; neutral when the step doesn't exist.
    pub fn params(&self, s: usize) -> StepParams {
        let at = |v: &Vec<f32>| v.get(s).copied().unwrap_or(0.0);
        StepParams { pitch: at(&self.step_pitch), pan: at(&self.step_pan), shift: at(&self.step_shift) }
    }
    /// One value of step `s`: its velocity or a per-step value. 0 when the step doesn't exist.
    pub fn get(&self, which: StepParam, s: usize) -> f32 {
        let list = match which {
            StepParam::Velocity => &self.steps,
            StepParam::Pitch => &self.step_pitch,
            StepParam::Pan => &self.step_pan,
            StepParam::Shift => &self.step_shift,
        };
        list.get(s).copied().unwrap_or(0.0)
    }
    /// Sets one value of step `s`, made valid with `StepParam::clamp`. Does nothing when the step
    /// doesn't exist.
    pub fn set(&mut self, which: StepParam, s: usize, v: f32) {
        let list = match which {
            StepParam::Velocity => &mut self.steps,
            StepParam::Pitch => &mut self.step_pitch,
            StepParam::Pan => &mut self.step_pan,
            StepParam::Shift => &mut self.step_shift,
        };
        if let Some(cell) = list.get_mut(s) {
            *cell = which.clamp(v);
        }
    }
    /// Puts every per-step value of steps `from..=to` back to neutral (velocities are kept).
    pub fn reset_step_params(&mut self, from: usize, to: usize) {
        for list in [&mut self.step_pitch, &mut self.step_pan, &mut self.step_shift] {
            list.iter_mut().take(to.saturating_add(1)).skip(from).for_each(|v| *v = 0.0);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub steps: usize,
    pub color: [u8; 3],
    pub data: Vec<ChannelPattern>, // index = channel
}

impl Pattern {
    pub fn new(index: usize, channels: usize) -> Self {
        let hues: [[u8; 3]; 6] = [[96, 150, 200], [120, 186, 106], [200, 128, 96], [176, 112, 196], [200, 170, 80], [90, 180, 180]];
        let mut p = Self { name: format!("Pattern {}", index + 1), steps: DEFAULT_PATTERN_STEPS, color: hues[index % hues.len()], data: Vec::new() };
        p.ensure_channels(channels);
        p
    }
    pub fn ensure_channels(&mut self, n: usize) {
        while self.data.len() < n {
            self.data.push(ChannelPattern::default());
        }
        for d in &mut self.data {
            d.resize_steps(self.steps);
        }
    }
    /// Changes the step count, padding or cutting every channel's steps to match.
    pub fn set_steps(&mut self, n: usize, channels: usize) {
        self.steps = n;
        self.ensure_channels(channels);
    }
    /// Length in ticks: whole bars covering steps and notes.
    pub fn length_ticks(&self) -> u32 {
        let mut end = self.steps as u32 * STEP_TICKS;
        for d in &self.data {
            for n in &d.notes {
                end = end.max(n.start + n.len);
            }
        }
        // Auto length: round the content up to whole beats and count STEPS_PER_BEAT
        // steps per beat. An empty pattern still plays one bar.
        let steps = end.div_ceil(PPQ) * STEPS_PER_BEAT;
        (steps * STEP_TICKS).max(STEPS_PER_BAR * STEP_TICKS)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Clip {
    pub track: usize,
    pub pattern: usize,
    pub start: u32, // ticks
    pub len: u32,   // ticks
    #[serde(default)]
    pub offset: u32, // ticks into pattern
    #[serde(default)]
    pub muted: bool,
}

/// The most markers a project holds.
pub const MAX_MARKERS: usize = 999;
/// The longest marker name, in characters; longer names are cut.
pub const MARKER_NAME_MAX: usize = 48;

/// A named time marker on the playlist ruler, at the start of a bar (counted from 0).
/// [`Project::markers`] is kept sorted by bar.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Marker {
    pub bar: u32,
    pub name: String,
}

/// A marker name as it is stored: trimmed, cut to [`MARKER_NAME_MAX`] characters, `None` when empty.
pub fn clean_marker_name(name: &str) -> Option<String> {
    let n: String = name.trim().chars().take(MARKER_NAME_MAX).collect();
    let n = n.trim_end().to_string();
    (!n.is_empty()).then_some(n)
}

fn default_slot_enabled() -> Vec<bool> {
    vec![true; FX_SLOTS]
}

fn default_slot_mix() -> Vec<f32> {
    vec![1.0; FX_SLOTS]
}

fn default_drive() -> f32 {
    0.35
}

fn default_chorus() -> f32 {
    0.35
}

fn default_phaser() -> f32 {
    0.5
}

fn default_flanger() -> f32 {
    0.5
}

fn default_gate_threshold_db() -> f32 {
    -40.0
}

fn default_filter_reso() -> f32 {
    0.12
}

fn default_delay_feedback() -> f32 {
    0.45
}

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterMode {
    #[default]
    LowPass,
    HighPass,
    BandPass,
}

impl FilterMode {
    pub const ALL: [FilterMode; 3] = [FilterMode::LowPass, FilterMode::HighPass, FilterMode::BandPass];

    pub fn label(self) -> &'static str {
        match self {
            FilterMode::LowPass => "LP",
            FilterMode::HighPass => "HP",
            FilterMode::BandPass => "BP",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DelaySync {
    Eighth,
    #[default]
    DottedEighth,
    Quarter,
    Half,
}

impl DelaySync {
    pub const ALL: [DelaySync; 4] = [DelaySync::Eighth, DelaySync::DottedEighth, DelaySync::Quarter, DelaySync::Half];

    pub fn label(self) -> &'static str {
        match self {
            DelaySync::Eighth => "1/8",
            DelaySync::DottedEighth => "3/16",
            DelaySync::Quarter => "1/4",
            DelaySync::Half => "1/2",
        }
    }

    pub fn beats(self) -> f32 {
        match self {
            DelaySync::Eighth => 0.5,
            DelaySync::DottedEighth => 0.75,
            DelaySync::Quarter => 1.0,
            DelaySync::Half => 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutomationTarget {
    MasterVolume,
    MixerVolume(usize),
    MixerCutoff(usize),
    MixerDelay(usize),
    MixerReverb(usize),
    ChannelVolume(usize),
    /// The song tempo. The curve's 0..1 maps linearly onto [`TEMPO_MIN`]..[`TEMPO_MAX`].
    Tempo,
    /// A channel's pan. The curve's 0..1 maps onto -1 (left)..1 (right).
    ChannelPan(usize),
    /// The filter cutoff of a channel's instrument (`SynthParams::cutoff`, 0..1).
    ChannelCutoff(usize),
}

impl AutomationTarget {
    pub fn label(self, p: &Project) -> String {
        let ins = |i: usize| p.mixer.get(i).map(|m| m.name.as_str()).unwrap_or("Insert").to_string();
        let ch = |i: usize| p.channels.get(i).map(|c| c.name.as_str()).unwrap_or("Channel").to_string();
        match self {
            AutomationTarget::MasterVolume => "Master volume".into(),
            AutomationTarget::Tempo => "Tempo".into(),
            AutomationTarget::MixerVolume(i) => format!("{} volume", ins(i)),
            AutomationTarget::MixerCutoff(i) => format!("{} filter", ins(i)),
            AutomationTarget::MixerDelay(i) => format!("{} delay", ins(i)),
            AutomationTarget::MixerReverb(i) => format!("{} reverb", ins(i)),
            AutomationTarget::ChannelVolume(i) => format!("{} level", ch(i)),
            AutomationTarget::ChannelPan(i) => format!("{} pan", ch(i)),
            AutomationTarget::ChannelCutoff(i) => format!("{} cutoff", ch(i)),
        }
    }

    /// Whether the channel or mixer track the target names is in the project.
    pub fn exists_in(self, p: &Project) -> bool {
        match self {
            AutomationTarget::MasterVolume | AutomationTarget::Tempo => true,
            AutomationTarget::MixerVolume(i) | AutomationTarget::MixerCutoff(i) | AutomationTarget::MixerDelay(i) | AutomationTarget::MixerReverb(i) => i < MIXER_TRACKS,
            AutomationTarget::ChannelVolume(c) | AutomationTarget::ChannelPan(c) | AutomationTarget::ChannelCutoff(c) => c < p.channels.len(),
        }
    }

    /// Whether a new clip of this target may be made: the target exists and moving it changes the
    /// sound. Drum voices have no filter, so a drum channel's cutoff is not offered. Saved clips are
    /// kept by [`AutomationTarget::exists_in`] alone, so changing a channel's instrument loses nothing.
    pub fn can_add(self, p: &Project) -> bool {
        self.exists_in(p)
            && match self {
                AutomationTarget::ChannelCutoff(c) => p.channels.get(c).is_some_and(|ch| !ch.kind.is_drum()),
                _ => true,
            }
    }

    /// The target's own value now, as a curve value 0..1 (a new clip starts flat at it).
    pub fn current_unit(self, p: &Project) -> f32 {
        let v = match self {
            AutomationTarget::MasterVolume => p.master_volume,
            AutomationTarget::Tempo => tempo_to_unit(p.tempo),
            AutomationTarget::MixerVolume(i) => p.mixer.get(i).map_or(FADER_UNITY, |m| m.volume),
            AutomationTarget::MixerCutoff(i) => p.mixer.get(i).map_or(1.0, |m| m.lowpass),
            AutomationTarget::MixerDelay(i) => p.mixer.get(i).map_or(0.0, |m| m.delay),
            AutomationTarget::MixerReverb(i) => p.mixer.get(i).map_or(0.0, |m| m.reverb),
            AutomationTarget::ChannelVolume(i) => p.channels.get(i).map_or(CHANNEL_DEFAULT_VOLUME, |c| c.volume),
            AutomationTarget::ChannelPan(i) => p.channels.get(i).map_or(0.5, |c| (c.pan + 1.0) * 0.5),
            AutomationTarget::ChannelCutoff(i) => p.channels.get(i).map_or(1.0, |c| c.params.cutoff),
        };
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.5
        }
    }

    /// A curve value in the target's own unit, for tooltips.
    pub fn describe(self, v: f32) -> String {
        match self {
            AutomationTarget::Tempo => format!("{:.1} BPM", unit_to_tempo(v)),
            AutomationTarget::MasterVolume | AutomationTarget::MixerVolume(_) => format!("{:.1} dB", fader_db(v)),
            AutomationTarget::ChannelPan(_) => {
                let pan = v * 2.0 - 1.0;
                if pan.abs() < 0.01 {
                    "centred".into()
                } else if pan < 0.0 {
                    format!("{:.0}% left", -pan * 100.0)
                } else {
                    format!("{:.0}% right", pan * 100.0)
                }
            }
            _ => format!("{:.0}%", v * 100.0),
        }
    }

    /// The same target with its channel index passed through `f`, which maps an old channel index
    /// to the new one after channels were removed, inserted or moved. `None` when `f` drops the
    /// channel; targets that name no channel are kept as they are.
    fn remap_channel(self, f: impl Fn(usize) -> Option<usize>) -> Option<Self> {
        Some(match self {
            AutomationTarget::ChannelVolume(c) => AutomationTarget::ChannelVolume(f(c)?),
            AutomationTarget::ChannelPan(c) => AutomationTarget::ChannelPan(f(c)?),
            AutomationTarget::ChannelCutoff(c) => AutomationTarget::ChannelCutoff(f(c)?),
            t => t,
        })
    }
}

/// A tempo automation value (0..1) in BPM: linear over the whole tempo range.
pub fn unit_to_tempo(v: f32) -> f32 {
    TEMPO_MIN + v.clamp(0.0, 1.0) * (TEMPO_MAX - TEMPO_MIN)
}

/// A tempo in BPM as a tempo automation value (0..1).
pub fn tempo_to_unit(bpm: f32) -> f32 {
    ((clamp_tempo(bpm) - TEMPO_MIN) / (TEMPO_MAX - TEMPO_MIN)).clamp(0.0, 1.0)
}

/// The most points one automation curve keeps.
pub const MAX_AUTO_POINTS: usize = 4096;

/// How an automation segment travels from its starting point to the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurveShape {
    /// A straight line.
    #[default]
    Linear,
    /// The starting value holds for the whole segment and jumps at the next point.
    Hold,
    /// An ease-in, ease-out line: the smoothstep 3t² − 2t³.
    Smooth,
}

impl CurveShape {
    pub const ALL: [CurveShape; 3] = [CurveShape::Linear, CurveShape::Hold, CurveShape::Smooth];

    pub fn label(self) -> &'static str {
        match self {
            CurveShape::Linear => "Line",
            CurveShape::Hold => "Hold",
            CurveShape::Smooth => "Smooth",
        }
    }

    #[allow(dead_code)] // only the command layer names shapes by id
    pub fn id(self) -> &'static str {
        match self {
            CurveShape::Linear => "linear",
            CurveShape::Hold => "hold",
            CurveShape::Smooth => "smooth",
        }
    }

    /// The next shape when cycling Line, Hold, Smooth.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    pub fn is_linear(&self) -> bool {
        *self == CurveShape::Linear
    }

    /// Maps the position `frac` (0..1) along a segment to how far the value has travelled (0..1).
    pub fn ease(self, frac: f32) -> f32 {
        match self {
            CurveShape::Linear => frac,
            CurveShape::Hold => 0.0,
            CurveShape::Smooth => frac * frac * (3.0 - 2.0 * frac),
        }
    }
}

/// The value of a curve at `tick`: each segment follows the shape of the point it starts at, held
/// flat before the first and after the last point. `None` when there are no points.
pub fn curve_value(points: &[AutoPoint], tick: f64) -> Option<f32> {
    let first = points.first()?;
    if tick <= first.tick as f64 {
        return Some(first.value);
    }
    let last = points[points.len() - 1];
    if tick >= last.tick as f64 {
        return Some(last.value);
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if tick >= a.tick as f64 && tick <= b.tick as f64 {
            let span = (b.tick as f64 - a.tick as f64).max(1.0);
            let frac = ((tick - a.tick as f64) / span) as f32;
            if a.shape == CurveShape::Hold && tick >= b.tick as f64 {
                return Some(b.value.clamp(0.0, 1.0));
            }
            return Some((a.value + (b.value - a.value) * a.shape.ease(frac)).clamp(0.0, 1.0));
        }
    }
    Some(last.value)
}

/// A curve placed on a playlist track. While the song plays over it, it sets its target; where no
/// automation clip covers the playhead the target keeps its own value. Point ticks count from the
/// clip's start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationClip {
    pub track: usize,
    pub start: u32, // ticks
    pub len: u32,   // ticks
    pub target: AutomationTarget,
    pub points: Vec<AutoPoint>,
    #[serde(default)]
    pub muted: bool,
}

impl AutomationClip {
    /// A clip whose curve holds `value` flat from its start to its end.
    pub fn flat(track: usize, start: u32, len: u32, target: AutomationTarget, value: f32) -> Self {
        Self { track, start, len, target, points: vec![AutoPoint::new(0, value), AutoPoint::new(len, value)], muted: false }
    }

    /// The curve's value at song position `tick`, or `None` when the clip doesn't cover it.
    pub fn value_at(&self, tick: f64) -> Option<f32> {
        let rel = tick - self.start as f64;
        if self.muted || rel < 0.0 || rel >= self.len as f64 {
            return None;
        }
        curve_value(&self.points, rel)
    }

    /// Sorts the points and keeps them inside the clip and in 0..1.
    pub fn tidy(&mut self) {
        self.points.truncate(MAX_AUTO_POINTS);
        for pt in &mut self.points {
            pt.tick = pt.tick.min(self.len);
            pt.value = if pt.value.is_finite() { pt.value.clamp(0.0, 1.0) } else { 0.5 };
        }
        self.points.sort_by_key(|pt| pt.tick);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutoPoint {
    pub tick: u32,
    pub value: f32,
    /// The shape of the segment that starts at this point and runs to the next one.
    #[serde(default, skip_serializing_if = "CurveShape::is_linear")]
    pub shape: CurveShape,
}

impl AutoPoint {
    pub fn new(tick: u32, value: f32) -> Self {
        Self { tick, value, shape: CurveShape::Linear }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationLane {
    pub name: String,
    pub target: AutomationTarget,
    pub color: [u8; 3],
    pub points: Vec<AutoPoint>,
    #[serde(default)]
    pub muted: bool,
}

impl AutomationLane {
    pub fn value_at(&self, tick: f64) -> Option<f32> {
        if self.muted {
            return None;
        }
        curve_value(&self.points, tick)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Insert {
    pub name: String,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub lowpass: f32, // 0..1 (1 = open)
    pub delay: f32,   // wet 0..1
    pub reverb: f32,  // wet 0..1
    pub slots: Vec<Option<FxKind>>,
    #[serde(default = "default_slot_enabled")]
    pub slot_enabled: Vec<bool>,
    #[serde(default = "default_slot_mix")]
    pub slot_mix: Vec<f32>,
    #[serde(default)]
    pub stereo_sep: f32, // -1 (mono) .. 0 (normal) .. +1 (wide)
    #[serde(default)]
    pub eq_low: f32, // -12..+12 dB
    #[serde(default)]
    pub eq_mid: f32, // -12..+12 dB
    #[serde(default)]
    pub eq_high: f32, // -12..+12 dB
    #[serde(default = "default_drive")]
    pub drive: f32, // 0..1
    #[serde(default = "default_chorus")]
    pub chorus: f32, // 0..1
    #[serde(default = "default_phaser")]
    pub phaser: f32, // 0..1
    #[serde(default = "default_flanger")]
    pub flanger: f32, // 0..1
    #[serde(default = "default_gate_threshold_db")]
    pub gate_threshold_db: f32, // -80..0 dB
    /// Flips the polarity of the insert's output.
    #[serde(default)]
    pub invert: bool,
    /// Compressor settings. `None` only while an old project is being read; `sanitize` fills it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compressor: Option<Compressor>,
    /// The single compressor amount (0..1) that older projects saved. It is read and never written;
    /// `sanitize` turns it into `compressor` when the settings are missing.
    #[serde(default, rename = "comp", skip_serializing)]
    pub legacy_comp: Option<f32>,
    #[serde(default)]
    pub filter_mode: FilterMode,
    #[serde(default = "default_filter_reso")]
    pub filter_reso: f32, // 0..0.9
    #[serde(default)]
    pub delay_sync: DelaySync,
    #[serde(default = "default_delay_feedback")]
    pub delay_feedback: f32, // 0..0.88
    #[serde(default)]
    pub route_to: usize, // 0 = Master, 1..=MIXER_INSERTS = bus insert
    #[serde(default)]
    pub send_to: Option<usize>, // optional parallel Aux Send insert
    #[serde(default)]
    pub send_amount: f32, // 0..1
    /// Sidechain source of the compressor: another insert (1..=MIXER_INSERTS) whose output drives the
    /// compressor's level detector instead of this insert's own signal. `None` keys from itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comp_sidechain: Option<usize>,
}

/// Settings of the compressor effect on one insert: a feed-forward compressor with a hard knee.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compressor {
    pub threshold_db: f32, // -60..0 dB
    pub ratio: f32,        // 1..20, where 1 does nothing
    pub attack_ms: f32,    // 0.1..200 ms
    pub release_ms: f32,   // 5..1000 ms
    pub makeup_db: f32,    // 0..24 dB
}

impl Default for Compressor {
    fn default() -> Self {
        Self { threshold_db: -18.0, ratio: 4.0, attack_ms: 5.0, release_ms: 100.0, makeup_db: 0.0 }
    }
}

impl Compressor {
    pub const THRESHOLD_DB: (f32, f32) = (-60.0, 0.0);
    pub const RATIO: (f32, f32) = (1.0, 20.0);
    pub const ATTACK_MS: (f32, f32) = (0.1, 200.0);
    pub const RELEASE_MS: (f32, f32) = (5.0, 1000.0);
    pub const MAKEUP_DB: (f32, f32) = (0.0, 24.0);

    /// Settings for an old single amount (0..1). The threshold, ratio and makeup gain follow the
    /// curve the amount used to drive, converted to dB; the attack and release are the old 5 ms and 90 ms.
    pub fn from_legacy_amount(amount: f32) -> Self {
        let a = amount.clamp(0.0, 1.0);
        Self { threshold_db: 20.0 * (0.55 - a * 0.42).log10(), ratio: 1.0 + a * 5.0, attack_ms: 5.0, release_ms: 90.0, makeup_db: 20.0 * (1.0 + a * 0.45).log10() }
    }

    /// Clamp every setting to its range. A value that is not a finite number takes the default.
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        let fit = |v: f32, (lo, hi): (f32, f32), def: f32| if v.is_finite() { v.clamp(lo, hi) } else { def };
        Self {
            threshold_db: fit(self.threshold_db, Self::THRESHOLD_DB, d.threshold_db),
            ratio: fit(self.ratio, Self::RATIO, d.ratio),
            attack_ms: fit(self.attack_ms, Self::ATTACK_MS, d.attack_ms),
            release_ms: fit(self.release_ms, Self::RELEASE_MS, d.release_ms),
            makeup_db: fit(self.makeup_db, Self::MAKEUP_DB, d.makeup_db),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FxKind {
    Eq,
    Filter,
    Drive,
    Chorus,
    Delay,
    Reverb,
    Compressor,
    Limiter,
    Phaser,
    Flanger,
    Gate,
}

impl FxKind {
    pub const ALL: [FxKind; 11] = [
        FxKind::Eq,
        FxKind::Filter,
        FxKind::Drive,
        FxKind::Chorus,
        FxKind::Delay,
        FxKind::Reverb,
        FxKind::Compressor,
        FxKind::Limiter,
        FxKind::Phaser,
        FxKind::Flanger,
        FxKind::Gate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FxKind::Eq => "3-band EQ",
            FxKind::Filter => "Low-pass filter",
            FxKind::Drive => "Soft clipper",
            FxKind::Chorus => "Stereo chorus",
            FxKind::Delay => "Echo delay",
            FxKind::Reverb => "Room reverb",
            FxKind::Compressor => "Compressor",
            FxKind::Limiter => "Soft limiter",
            FxKind::Phaser => "Phaser",
            FxKind::Flanger => "Flanger",
            FxKind::Gate => "Noise gate",
        }
    }
}

impl Insert {
    pub fn new(index: usize) -> Self {
        let name = if index == 0 {
            "Master".to_string()
        } else if index == MIXER_TRACKS - 1 {
            "Current".to_string()
        } else {
            format!("Insert {}", index)
        };
        let mut slots = vec![None; FX_SLOTS];
        if index == 0 {
            slots[0] = Some(FxKind::Limiter);
        }
        Self {
            name,
            volume: FADER_UNITY,
            pan: 0.0,
            mute: false,
            solo: false,
            lowpass: 1.0,
            delay: 0.0,
            reverb: 0.0,
            slots,
            slot_enabled: default_slot_enabled(),
            slot_mix: default_slot_mix(),
            stereo_sep: 0.0,
            eq_low: 0.0,
            eq_mid: 0.0,
            eq_high: 0.0,
            drive: default_drive(),
            chorus: default_chorus(),
            phaser: default_phaser(),
            flanger: default_flanger(),
            gate_threshold_db: default_gate_threshold_db(),
            invert: false,
            compressor: Some(Compressor::default()),
            legacy_comp: None,
            filter_mode: FilterMode::LowPass,
            filter_reso: default_filter_reso(),
            delay_sync: DelaySync::DottedEighth,
            delay_feedback: default_delay_feedback(),
            route_to: 0,
            send_to: None,
            send_amount: 0.0,
            comp_sidechain: None,
        }
    }

    /// Returns the wet/dry mix (0..1) if an enabled slot holds `kind`, else `None`.
    pub fn fx_mix(&self, kind: FxKind) -> Option<f32> {
        for (i, slot) in self.slots.iter().enumerate() {
            if *slot == Some(kind) && self.slot_enabled.get(i).copied().unwrap_or(true) {
                return Some(self.slot_mix.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0));
            }
        }
        None
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub name: String,
    pub tempo: f32,
    pub swing: f32,
    pub master_volume: f32,
    pub master_pitch: f32,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub clips: Vec<Clip>,
    pub track_names: Vec<String>,
    #[serde(default)]
    pub track_mutes: Vec<bool>,
    #[serde(default)]
    pub track_solos: Vec<bool>,
    #[serde(default)]
    pub loop_range: Option<(u32, u32)>,
    /// Named time markers on the playlist ruler, sorted by bar.
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub automations: Vec<AutomationLane>,
    /// Automation clips on the playlist. Optional: missing means none.
    #[serde(default)]
    pub auto_clips: Vec<AutomationClip>,
    pub mixer: Vec<Insert>,
    /// Whether live playback clicks on every beat (the MET button).
    #[serde(default)]
    pub metronome: bool,
    /// Bars of clicks before live playback starts: 0, 1, 2 or 4 (see [`COUNT_IN_BARS`]).
    #[serde(default)]
    pub count_in_bars: u8,
}

impl Project {
    pub fn empty() -> Self {
        let mut p = Self {
            name: "Untitled".into(),
            tempo: DEFAULT_TEMPO,
            swing: 0.0,
            master_volume: FADER_UNITY,
            master_pitch: 0.0,
            channels: Vec::new(),
            patterns: Vec::new(),
            clips: Vec::new(),
            track_names: (1..=PLAYLIST_TRACKS).map(|i| format!("Track {}", i)).collect(),
            track_mutes: vec![false; PLAYLIST_TRACKS],
            track_solos: vec![false; PLAYLIST_TRACKS],
            loop_range: None,
            markers: Vec::new(),
            automations: Vec::new(),
            auto_clips: Vec::new(),
            mixer: (0..MIXER_TRACKS).map(Insert::new).collect(),
            metronome: false,
            count_in_bars: 0,
        };
        // Four drum channels to start from.
        for k in [InstKind::Kick, InstKind::Clap, InstKind::HiHat, InstKind::Snare] {
            p.add_channel(k);
        }
        p.patterns.push(Pattern::new(0, p.channels.len()));
        p
    }

    /// The transport settings (metronome and count-in). They are saved with the project, but they
    /// are not edits: undo and redo leave them alone.
    pub fn transport(&self) -> (bool, u8) {
        (self.metronome, self.count_in_bars)
    }

    pub fn set_transport(&mut self, (metronome, count_in_bars): (bool, u8)) {
        self.metronome = metronome;
        self.count_in_bars = count_in_bars;
    }

    /// Make a deserialized project safe for the engine, the UI and the commands.
    pub fn sanitize(&mut self) {
        self.tempo = if self.tempo.is_finite() { self.tempo } else { DEFAULT_TEMPO };
        self.tempo = clamp_tempo(self.tempo);
        self.swing = snap_swing(if self.swing.is_finite() { self.swing } else { 0.0 });
        self.master_volume = if self.master_volume.is_finite() { self.master_volume.clamp(0.0, 1.0) } else { FADER_UNITY };
        self.master_pitch = if self.master_pitch.is_finite() { self.master_pitch.clamp(-12.0, 12.0) } else { 0.0 };
        self.count_in_bars = snap_count_in(self.count_in_bars);

        self.mixer.truncate(MIXER_TRACKS);
        for i in self.mixer.len()..MIXER_TRACKS {
            self.mixer.push(Insert::new(i));
        }
        for (i, ins) in self.mixer.iter_mut().enumerate() {
            let d = Insert::new(i);
            ins.slots.resize(FX_SLOTS, None);
            ins.slot_enabled.resize(FX_SLOTS, true);
            ins.slot_mix.resize(FX_SLOTS, 1.0);
            for m in &mut ins.slot_mix {
                *m = if m.is_finite() { m.clamp(0.0, 1.0) } else { 1.0 };
            }
            let unit = |v: f32, def: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { def };
            ins.volume = unit(ins.volume, d.volume);
            ins.lowpass = unit(ins.lowpass, d.lowpass);
            ins.delay = unit(ins.delay, d.delay);
            ins.reverb = unit(ins.reverb, d.reverb);
            ins.drive = unit(ins.drive, d.drive);
            ins.chorus = unit(ins.chorus, d.chorus);
            ins.phaser = unit(ins.phaser, d.phaser);
            ins.flanger = unit(ins.flanger, d.flanger);
            ins.gate_threshold_db = if ins.gate_threshold_db.is_finite() { ins.gate_threshold_db.clamp(-80.0, 0.0) } else { d.gate_threshold_db };
            // Older projects hold one amount instead of the settings; derive the settings from it once.
            let legacy_amount = ins.legacy_comp.take().unwrap_or(0.4);
            ins.compressor = Some(match ins.compressor {
                Some(c) => c.sanitized(),
                None => Compressor::from_legacy_amount(unit(legacy_amount, 0.4)),
            });
            ins.pan = if ins.pan.is_finite() { ins.pan.clamp(-1.0, 1.0) } else { d.pan };
            ins.stereo_sep = if ins.stereo_sep.is_finite() { ins.stereo_sep.clamp(-1.0, 1.0) } else { 0.0 };
            let eq = |v: f32| if v.is_finite() { v.clamp(-12.0, 12.0) } else { 0.0 };
            ins.eq_low = eq(ins.eq_low);
            ins.eq_mid = eq(ins.eq_mid);
            ins.eq_high = eq(ins.eq_high);
            ins.filter_reso = if ins.filter_reso.is_finite() { ins.filter_reso.clamp(0.0, 0.9) } else { default_filter_reso() };
            ins.delay_feedback = if ins.delay_feedback.is_finite() { ins.delay_feedback.clamp(0.0, 0.88) } else { default_delay_feedback() };
            ins.send_amount = unit(ins.send_amount, 0.0);
            if i == 0 || i == MIXER_TRACKS - 1 || ins.route_to > MIXER_INSERTS || ins.route_to == i {
                ins.route_to = 0;
            }
            ins.send_to = ins.send_to.filter(|&dst| i > 0 && i <= MIXER_INSERTS && dst > 0 && dst <= MIXER_INSERTS && dst != i);
            ins.comp_sidechain = ins.comp_sidechain.filter(|&src| i > 0 && i <= MIXER_INSERTS && src > 0 && src <= MIXER_INSERTS && src != i);
        }
        // Break any bus loops, through OUT, SEND and sidechain links alike, so mixer processing is always
        // acyclic. Each link that would close a loop is dropped (a sidechain first, so the audio routing is
        // kept); links are only ever removed, so one pass is enough.
        for i in 1..=MIXER_INSERTS {
            if self.mixer[i].comp_sidechain.is_some_and(|src| link_closes_loop(&self.mixer, src, i)) {
                self.mixer[i].comp_sidechain = None;
            }
            if self.mixer[i].send_to.is_some_and(|dst| link_closes_loop(&self.mixer, i, dst)) {
                self.mixer[i].send_to = None;
            }
            let out = self.mixer[i].route_to;
            if out != 0 && link_closes_loop(&self.mixer, i, out) {
                self.mixer[i].route_to = 0;
            }
        }

        self.ensure_tracks();
        self.loop_range = self.loop_range.and_then(|(a, b)| {
            let a = a.min(MAX_TICKS);
            let b = b.min(MAX_TICKS);
            (a < b).then_some((a, b))
        });
        self.markers.truncate(MAX_MARKERS);
        for m in &mut self.markers {
            m.bar = m.bar.min(MAX_SONG_BARS - 1);
            m.name = clean_marker_name(&m.name).unwrap_or_else(|| "Marker".into());
        }
        self.markers.sort_by_key(|m| m.bar);

        if self.channels.is_empty() {
            self.add_channel(InstKind::Kick);
        }
        for c in &mut self.channels {
            c.insert = c.insert.min(MIXER_INSERTS);
            c.volume = if c.volume.is_finite() { c.volume.clamp(0.0, 1.0) } else { CHANNEL_DEFAULT_VOLUME };
            c.pan = if c.pan.is_finite() { c.pan.clamp(-1.0, 1.0) } else { 0.0 };
            c.pitch = if c.pitch.is_finite() { c.pitch.clamp(-24.0, 24.0) } else { 0.0 };
            let q = c.params;
            if ![q.attack, q.decay, q.sustain, q.release, q.cutoff, q.reso, q.tone].iter().all(|v| v.is_finite()) {
                c.params = c.kind.default_params();
            }
            let q = &mut c.params;
            q.lfo_rate = if q.lfo_rate.is_finite() { q.lfo_rate.clamp(LFO_RATE_MIN, LFO_RATE_MAX) } else { LFO_RATE_DEFAULT };
            q.lfo_amount = if q.lfo_amount.is_finite() { q.lfo_amount.clamp(0.0, 1.0) } else { 0.0 };
            if let Some(s) = &mut c.sample {
                s.root_key = s.root_key.min(127);
            }
        }

        let n = self.channels.len();
        if self.patterns.is_empty() {
            self.patterns.push(Pattern::new(0, n));
        }
        self.patterns.truncate(MAX_PATTERNS);
        for pat in &mut self.patterns {
            pat.steps = match pat.steps {
                0..=16 => 16,
                17..=32 => 32,
                _ => 64,
            };
            pat.data.truncate(n);
            pat.ensure_channels(n);
            for d in &mut pat.data {
                for v in &mut d.steps {
                    *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
                }
                for (list, which) in [(&mut d.step_pitch, StepParam::Pitch), (&mut d.step_pan, StepParam::Pan), (&mut d.step_shift, StepParam::Shift)] {
                    list.iter_mut().for_each(|v| *v = which.clamp(*v));
                }
                for note in &mut d.notes {
                    note.key = note.key.min(127);
                    note.vel = if note.vel.is_finite() { note.vel.clamp(0.05, 1.0) } else { 0.8 };
                    note.start = note.start.min(MAX_TICKS - 1);
                    note.len = note.len.clamp(1, MAX_TICKS - note.start);
                }
            }
        }

        let patterns = self.patterns.len();
        self.clips.retain(|c| c.pattern < patterns && c.track < PLAYLIST_TRACKS && c.start < MAX_TICKS);
        for c in &mut self.clips {
            c.len = c.len.clamp(1, MAX_TICKS - c.start);
            let plen = self.patterns[c.pattern].length_ticks().max(1);
            c.offset %= plen;
        }

        let lanes = std::mem::take(&mut self.automations);
        self.automations = lanes.into_iter().filter(|lane| lane.target.exists_in(self)).collect();
        for lane in &mut self.automations {
            lane.points.truncate(MAX_AUTO_POINTS);
            for pt in &mut lane.points {
                pt.tick = pt.tick.min(MAX_TICKS);
                pt.value = if pt.value.is_finite() { pt.value.clamp(0.0, 1.0) } else { 0.5 };
            }
            lane.points.sort_by_key(|pt| pt.tick);
        }
        let clips = std::mem::take(&mut self.auto_clips);
        self.auto_clips = clips.into_iter().filter(|c| c.target.exists_in(self) && c.track < PLAYLIST_TRACKS && c.start < MAX_TICKS).collect();
        for c in &mut self.auto_clips {
            c.len = c.len.clamp(1, MAX_TICKS - c.start);
            c.tidy();
        }
    }

    /// The value automation gives `target` at song position `tick`: the last automation clip that
    /// covers it (on a track that isn't muted), else the last automation lane, else `None` (the
    /// target keeps its own value). The engine applies the same rule without allocating (tests check
    /// the engine against it); the MIDI export reads the tempo curve through it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // the web build has no MIDI export
    pub fn auto_value(&self, target: AutomationTarget, tick: f64) -> Option<f32> {
        let from_clips = self.auto_clips.iter().rev().filter(|c| c.target == target && !self.track_mutes.get(c.track).copied().unwrap_or(false)).find_map(|c| c.value_at(tick));
        from_clips.or_else(|| self.automations.iter().rev().filter(|l| l.target == target).find_map(|l| l.value_at(tick)))
    }

    /// What moves `target` in song playback, for a control to say so: the playlist track of the first
    /// automation clip on it (clips win over lanes), or the lane's name. `None` when nothing does.
    /// Muted clips and lanes, and clips on muted tracks, don't count.
    pub fn automated_by(&self, target: AutomationTarget) -> Option<String> {
        let clip = self.auto_clips.iter().find(|c| c.target == target && !c.muted && !self.track_mutes.get(c.track).copied().unwrap_or(false));
        if let Some(c) = clip {
            let track = self.track_names.get(c.track).cloned().unwrap_or_else(|| format!("Track {}", c.track + 1));
            return Some(format!("an automation clip on {track}"));
        }
        self.automations.iter().find(|l| l.target == target && !l.muted).map(|l| format!("the automation lane {}", l.name))
    }

    /// Whether any automation clip or lane moves the tempo.
    pub fn has_tempo_automation(&self) -> bool {
        self.auto_clips.iter().any(|c| c.target == AutomationTarget::Tempo && !c.muted) || self.automations.iter().any(|l| l.target == AutomationTarget::Tempo && !l.muted)
    }

    /// Gives every playlist track a name, a mute flag and a solo flag (older files may lack them).
    pub fn ensure_tracks(&mut self) {
        self.track_names.truncate(PLAYLIST_TRACKS);
        for i in self.track_names.len()..PLAYLIST_TRACKS {
            self.track_names.push(format!("Track {}", i + 1));
        }
        self.track_mutes.resize(PLAYLIST_TRACKS, false);
        self.track_solos.resize(PLAYLIST_TRACKS, false);
    }

    /// Reads a project and the audio files its sampler channels name.
    pub fn from_json(text: &str) -> Result<Project, String> {
        let mut p = Self::from_json_without_samples(text)?;
        p.load_samples();
        Ok(p)
    }

    /// Reads a project without touching the files its sampler channels name; their audio stays
    /// empty until [`Project::load_samples`] (or [`SampleSlot::reload`]) reads it.
    pub fn from_json_without_samples(text: &str) -> Result<Project, String> {
        let mut p: Project = serde_json::from_str(text).map_err(|e| format!("not a BeatCraft project: {e}"))?;
        p.sanitize();
        Ok(p)
    }

    /// Adds a marker at `bar` (clamped to the song's last bar) and returns its index. It goes after any
    /// marker already at that bar, so the list stays sorted. `None` when the project is full.
    pub fn add_marker(&mut self, bar: u32, name: String) -> Option<usize> {
        if self.markers.len() >= MAX_MARKERS {
            return None;
        }
        let bar = bar.min(MAX_SONG_BARS - 1);
        let i = self.markers.partition_point(|m| m.bar <= bar);
        self.markers.insert(i, Marker { bar, name });
        Some(i)
    }

    /// Moves marker `i` to `bar` (clamped to the song's last bar) and returns its new index, or `None`
    /// when there is no such marker. A moved marker goes after the others at its new bar.
    pub fn move_marker(&mut self, i: usize, bar: u32) -> Option<usize> {
        if i >= self.markers.len() {
            return None;
        }
        let m = self.markers.remove(i);
        let bar = bar.min(MAX_SONG_BARS - 1);
        let j = self.markers.partition_point(|o| o.bar <= bar);
        self.markers.insert(j, Marker { bar, ..m });
        Some(j)
    }

    /// The loop range, in ticks, from marker `i` to the next marker at a later bar, or to the song's
    /// end when there is none. `None` when there is no such marker or nothing after it.
    pub fn marker_loop(&self, i: usize) -> Option<(u32, u32)> {
        let from = self.markers.get(i)?.bar;
        let next = self.markers[i..].iter().map(|m| m.bar).find(|&b| b > from);
        let to = match next {
            Some(b) => b * BAR_TICKS,
            None => self.song_length_ticks().min(MAX_TICKS),
        };
        let from = from * BAR_TICKS;
        (to > from).then_some((from, to))
    }

    /// The name a new marker gets: "Marker N", N one more than the number of markers.
    pub fn next_marker_name(&self) -> String {
        format!("Marker {}", self.markers.len() + 1)
    }

    /// Reads the audio of every sampler channel from its saved path. A file that is missing or
    /// unreadable does not stop the project from opening: that channel stays silent and its slot
    /// says why.
    pub fn load_samples(&mut self) {
        for c in &mut self.channels {
            if let Some(s) = &mut c.sample {
                s.reload();
            }
        }
    }

    pub fn add_channel(&mut self, kind: InstKind) -> usize {
        let insert = (self.channels.len() + 1).min(MIXER_INSERTS);
        let mut ch = Channel::new(kind, insert);
        let same = self.channels.iter().filter(|c| c.kind == kind).count();
        if same > 0 {
            ch.name = format!("{} {}", kind.label(), same + 1);
        }
        if self.mixer[insert].name.starts_with("Insert ") {
            self.mixer[insert].name = ch.name.clone();
        }
        self.channels.push(ch);
        let n = self.channels.len();
        for p in &mut self.patterns {
            p.ensure_channels(n);
        }
        n - 1
    }

    pub fn remove_channel(&mut self, idx: usize) {
        if idx >= self.channels.len() || self.channels.len() <= 1 {
            return;
        }
        self.channels.remove(idx);
        for p in &mut self.patterns {
            if idx < p.data.len() {
                p.data.remove(idx);
            }
        }
        self.remap_channel_lanes(|c| match c.cmp(&idx) {
            std::cmp::Ordering::Less => Some(c),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(c - 1),
        });
    }

    /// Points the channel automation lanes and automation clips at the channels' new indexes after
    /// channels were added, removed or moved. `f` maps an old index to the new one; a lane or clip
    /// whose channel is gone is dropped.
    fn remap_channel_lanes(&mut self, f: impl Fn(usize) -> Option<usize>) {
        self.automations.retain_mut(|lane| match lane.target.remap_channel(&f) {
            Some(t) => {
                lane.target = t;
                true
            }
            None => false,
        });
        self.auto_clips.retain_mut(|clip| match clip.target.remap_channel(&f) {
            Some(t) => {
                clip.target = t;
                true
            }
            None => false,
        });
    }

    /// Clones a channel's instrument, sound settings and mixer track, without its steps or notes.
    /// The copy goes right below the original, is not soloed, and its index is returned.
    pub fn clone_channel(&mut self, idx: usize) -> Option<usize> {
        let mut ch = self.channels.get(idx)?.clone();
        ch.name = format!("{} copy", ch.name);
        ch.solo = false;
        let pos = idx + 1;
        self.channels.insert(pos, ch);
        for p in &mut self.patterns {
            let mut cp = ChannelPattern::default();
            cp.resize_steps(p.steps);
            if pos <= p.data.len() {
                p.data.insert(pos, cp);
            } else {
                p.data.push(cp);
            }
        }
        self.remap_channel_lanes(|c| Some(if c >= pos { c + 1 } else { c }));
        Some(pos)
    }

    /// Moves a channel from `from` to `to`, carrying its steps and notes in every pattern and its
    /// automation lanes with it. Returns false (and changes nothing) when either index is out of range.
    pub fn move_channel(&mut self, from: usize, to: usize) -> bool {
        let n = self.channels.len();
        if from >= n || to >= n {
            return false;
        }
        if from == to {
            return true;
        }
        let ch = self.channels.remove(from);
        self.channels.insert(to, ch);
        for p in &mut self.patterns {
            p.ensure_channels(n);
            let row = p.data.remove(from);
            p.data.insert(to, row);
        }
        self.remap_channel_lanes(|c| Some(moved_index(c, from, to)));
        true
    }

    pub fn add_pattern(&mut self) -> usize {
        // Pattern indexes go up to MAX_PATTERNS.
        if self.patterns.len() >= MAX_PATTERNS {
            return self.patterns.len() - 1;
        }
        let i = self.patterns.len();
        self.patterns.push(Pattern::new(i, self.channels.len()));
        i
    }

    pub fn clone_pattern(&mut self, idx: usize) -> Option<usize> {
        if self.patterns.len() >= MAX_PATTERNS {
            return None;
        }
        let mut p = self.patterns.get(idx)?.clone();
        p.name = format!("{} copy", p.name);
        let hues: [[u8; 3]; 6] = [[96, 150, 200], [120, 186, 106], [200, 128, 96], [176, 112, 196], [200, 170, 80], [90, 180, 180]];
        p.color = hues[self.patterns.len() % hues.len()];
        self.patterns.push(p);
        Some(self.patterns.len() - 1)
    }

    /// Removes pattern `idx` (keeping at least one), dropping its clips and reindexing later patterns.
    pub fn remove_pattern(&mut self, idx: usize) -> bool {
        if idx >= self.patterns.len() || self.patterns.len() <= 1 {
            return false;
        }
        self.patterns.remove(idx);
        self.clips.retain(|c| c.pattern != idx);
        for c in &mut self.clips {
            if c.pattern > idx {
                c.pattern -= 1;
            }
        }
        true
    }

    /// Clones the clip's pattern and points this clip to the new copy.
    pub fn make_clip_unique(&mut self, clip_idx: usize) -> Option<usize> {
        let pat_idx = self.clips.get(clip_idx)?.pattern;
        let new_pat = self.clone_pattern(pat_idx)?;
        self.clips[clip_idx].pattern = new_pat;
        Some(new_pat)
    }

    pub fn song_length_ticks(&self) -> u32 {
        let bar = STEPS_PER_BAR * STEP_TICKS;
        let end = self.clips.iter().map(|c| c.start + c.len).chain(self.auto_clips.iter().map(|c| c.start + c.len)).max().unwrap_or(0);
        end.div_ceil(bar).max(1) * bar
    }

    /// An original demo beat so the app makes sound right away.
    pub fn demo() -> Self {
        let mut p = Self::empty();
        p.name = "Night Drive (demo)".into();
        p.tempo = DEFAULT_TEMPO;
        p.swing = 0.18;
        let bass = p.add_channel(InstKind::Bass);
        let lead = p.add_channel(InstKind::Pluck);
        let pad = p.add_channel(InstKind::Pad);
        let oh = p.add_channel(InstKind::OpenHat);
        p.channels[2].volume = 0.55; // hat
        p.channels[oh].volume = 0.45;
        p.channels[pad].volume = 0.55;
        p.mixer[p.channels[pad].insert].reverb = 0.45;
        p.mixer[p.channels[lead].insert].delay = 0.3;
        p.mixer[p.channels[lead].insert].reverb = 0.2;
        p.mixer[p.channels[lead].insert].slots[0] = Some(FxKind::Delay);
        p.mixer[p.channels[lead].insert].slots[1] = Some(FxKind::Reverb);
        p.mixer[p.channels[pad].insert].slots[0] = Some(FxKind::Reverb);
        p.mixer[p.channels[1].insert].reverb = 0.15;
        p.mixer[p.channels[1].insert].slots[0] = Some(FxKind::Reverb);
        let bass_ins = p.channels[bass].insert;
        p.mixer[bass_ins].slots[0] = Some(FxKind::Eq);
        p.mixer[bass_ins].eq_low = 2.5;
        p.mixer[bass_ins].eq_mid = -1.5;
        p.mixer[bass_ins].eq_high = 0.5;
        p.automations.push(AutomationLane {
            name: "Warm pad reverb".into(),
            target: AutomationTarget::MixerReverb(p.channels[pad].insert),
            color: [170, 120, 230],
            points: vec![
                AutoPoint::new(0, 0.25),
                AutoPoint::new(4 * BAR_TICKS, 0.55),
                AutoPoint::new(10 * BAR_TICKS, 0.65),
                AutoPoint::new(12 * BAR_TICKS, 0.35),
                AutoPoint::new(16 * BAR_TICKS, 0.5),
            ],
            muted: false,
        });

        // Pattern 1: drums + bass groove (two bars)
        {
            let d = &mut p.patterns[0];
            d.name = "Beat".into();
            d.steps = 32;
            d.ensure_channels(p.channels.len());
            for bar in 0..2 {
                let o = bar * 16;
                for s in [0, 7, 10] {
                    d.data[0].steps[o + s] = 1.0;
                }
                for s in [4, 12] {
                    d.data[1].steps[o + s] = 0.9;
                }
                for s in (0..16).step_by(2) {
                    d.data[2].steps[o + s] = if s % 4 == 2 { 0.9 } else { 0.6 };
                }
                d.data[2].steps[o + 15] = 0.5;
                d.data[3].steps[o + 12] = 0.5;
                d.data[oh].steps[o + 14] = 0.7;
            }
            d.data[3].steps[31] = 0.35;
            d.data[0].steps[30] = 0.7;
            let roots = [45u8, 45, 41, 43]; // A, A, F, G (one per half bar)
            for (i, r) in roots.iter().enumerate() {
                let base = i as u32 * 8 * STEP_TICKS;
                for (o, len, oct) in [(0u32, 3u32, 0u8), (3, 1, 0), (4, 2, 12), (6, 2, 0)] {
                    d.data[bass].notes.push(Note { key: *r + oct, start: base + o * STEP_TICKS, len: len * STEP_TICKS, vel: if oct > 0 { 0.7 } else { 0.95 }, muted: false });
                }
            }
        }
        // Pattern 2: pad chords (two bars)
        let pb = p.add_pattern();
        {
            let d = &mut p.patterns[pb];
            d.name = "Chords".into();
            d.steps = 32;
            d.ensure_channels(p.channels.len());
            let chords: [(u32, u32, [u8; 4]); 3] = [(0, 16, [57, 64, 69, 72]), (16, 8, [53, 60, 65, 69]), (24, 8, [55, 62, 67, 71])];
            for (st, len, ch) in chords {
                for k in ch {
                    d.data[pad].notes.push(Note { key: k, start: st * STEP_TICKS, len: len * STEP_TICKS, vel: 0.7, muted: false });
                }
            }
        }
        // Pattern 3: pluck melody (two bars)
        let pm = p.add_pattern();
        {
            let d = &mut p.patterns[pm];
            d.name = "Melody".into();
            d.steps = 32;
            d.ensure_channels(p.channels.len());
            let mel: [(u32, u8, u32); 12] =
                [(0, 76, 2), (3, 79, 1), (4, 76, 2), (6, 74, 2), (8, 72, 3), (11, 74, 1), (12, 76, 4), (16, 72, 2), (19, 74, 1), (20, 72, 2), (22, 71, 2), (24, 69, 6)];
            for (s, k, l) in mel {
                d.data[lead].notes.push(Note { key: k, start: s * STEP_TICKS, len: l * STEP_TICKS, vel: 0.85, muted: false });
            }
        }
        // Arrangement: 16 bars
        let bar = STEPS_PER_BAR * STEP_TICKS;
        p.track_names[0] = "Beat".into();
        p.track_names[1] = "Chords".into();
        p.track_names[2] = "Melody".into();
        for b in (2..16u32).step_by(2) {
            p.clips.push(Clip { track: 0, pattern: 0, start: b * bar, len: 2 * bar, offset: 0, muted: false });
        }
        for b in (0..16u32).step_by(2) {
            p.clips.push(Clip { track: 1, pattern: pb, start: b * bar, len: 2 * bar, offset: 0, muted: false });
        }
        for b in (4..16u32).step_by(2) {
            if b != 10 {
                p.clips.push(Clip { track: 2, pattern: pm, start: b * bar, len: 2 * bar, offset: 0, muted: false });
            }
        }
        p
    }
}

pub fn key_name(key: u8) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[(key % 12) as usize], key / 12)
}

/// Tempo of a piece of audio: `beats` played in `frames` samples at `rate`, rounded to a whole BPM.
/// `None` when there is nothing to measure or the result is outside the supported tempo range.
pub fn measure_tempo(beats: f64, frames: u64, rate: u32) -> Option<f32> {
    if frames == 0 || beats <= 0.0 {
        return None;
    }
    let bpm = (60.0 * beats * rate as f64 / frames as f64).round();
    (TEMPO_MIN as f64..=TEMPO_MAX as f64).contains(&bpm).then_some(bpm as f32)
}

/// Clamp a tempo to the supported range.
pub fn clamp_tempo(t: f32) -> f32 {
    t.clamp(TEMPO_MIN, TEMPO_MAX)
}

/// Samples per tick: rate * 60 / (tempo * PPQ).
pub fn samples_per_tick(rate: f64, tempo: f32) -> f64 {
    rate * 60.0 / (clamp_tempo(tempo) as f64 * PPQ as f64)
}

pub fn ticks_per_second(tempo: f32) -> f64 {
    1.0 / samples_per_tick(1.0, tempo)
}

/// How often the GUI checks whether the project needs an autosave, in seconds.
pub const AUTOSAVE_INTERVAL_SECS: f64 = 60.0;

/// True when a link from insert `from` to `to` would close a loop: `to` already reaches `from` through
/// OUT, SEND or sidechain links. A sidechain from `src` into insert `t` is a link `src -> t`, since `src`
/// must be processed first. The mixer cannot process a loop, so the pickers never offer one.
pub fn link_closes_loop(mixer: &[Insert], from: usize, to: usize) -> bool {
    let mut seen = vec![false; mixer.len()];
    let mut stack = vec![to];
    while let Some(u) = stack.pop() {
        if u == from {
            return true;
        }
        if u == 0 || u >= mixer.len() || seen[u] {
            continue;
        }
        seen[u] = true;
        stack.push(mixer[u].route_to);
        if let Some(s) = mixer[u].send_to {
            stack.push(s);
        }
        // every insert whose compressor is keyed by `u` runs after `u`
        stack.extend(mixer.iter().enumerate().filter(|(_, m)| m.comp_sidechain == Some(u)).map(|(t, _)| t));
    }
    false
}

/// True when insert `target` may key its compressor from insert `src`: both are inserts 1..=MIXER_INSERTS,
/// they differ, and the link closes no loop.
pub fn sidechain_allowed(mixer: &[Insert], target: usize, src: usize) -> bool {
    (1..=MIXER_INSERTS).contains(&target)
        && (1..=MIXER_INSERTS).contains(&src)
        && src != target
        && src < mixer.len()
        && target < mixer.len()
        && !link_closes_loop(mixer, src, target)
}

/// A fingerprint of the project's saved content. Two projects with the same fingerprint serialise
/// to the same JSON, so comparing fingerprints tells whether the project changed since it was
/// last written to disk or to browser storage.
pub fn project_fingerprint(p: &Project) -> u64 {
    use std::hash::{Hash, Hasher};
    let json = serde_json::to_string(p).unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    json.hash(&mut hasher);
    hasher.finish()
}

/// True when the autosave timer has reached its next tick (`now` and `next_tick` are seconds on the same clock).
pub fn autosave_due(now: f64, next_tick: f64) -> bool {
    now >= next_tick
}

/// The autosave to offer at start, as a parsed project. It is offered only when it is strictly newer
/// than the last explicit save (or there is no explicit save), and only when it parses: a damaged
/// autosave is never offered. Times are Unix milliseconds.
pub fn recovery_offer(autosave: Option<(u64, &str)>, last_save_ms: Option<u64>) -> Option<Project> {
    let (saved_ms, text) = autosave?;
    if last_save_ms.is_some_and(|last| saved_ms <= last) {
        return None;
    }
    Project::from_json(text).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    fn broken_json() -> serde_json::Value {
        let mut v = serde_json::to_value(Project::empty()).unwrap();
        v["mixer"] = json!(v["mixer"].as_array().unwrap()[..3].to_vec());
        v["track_names"] = json!([]);
        v["channels"][0]["insert"] = json!(9999);
        v["tempo"] = json!(0);
        v["patterns"][0]["steps"] = json!(7);
        v["patterns"][0]["data"][0]["notes"] = json!([{"key": 200, "start": u32::MAX, "len": u32::MAX, "vel": 5.0}]);
        v["clips"] = json!([
            {"track": 0, "pattern": 99, "start": 0, "len": 96},
            {"track": 0, "pattern": 0, "start": u32::MAX, "len": 96},
            {"track": 0, "pattern": 0, "start": 384, "len": 384},
        ]);
        v
    }

    pub(crate) fn broken_project() -> Project {
        Project::from_json(&broken_json().to_string()).unwrap()
    }

    #[test]
    fn automated_by_names_the_clip_track_and_skips_muted_ones() {
        let mut p = Project::empty();
        assert_eq!(p.automated_by(AutomationTarget::Tempo), None);
        p.auto_clips.push(AutomationClip::flat(2, 0, BAR_TICKS, AutomationTarget::Tempo, 0.5));
        assert_eq!(p.automated_by(AutomationTarget::Tempo).as_deref(), Some("an automation clip on Track 3"));
        assert_eq!(p.automated_by(AutomationTarget::MasterVolume), None);
        p.track_mutes[2] = true;
        assert_eq!(p.automated_by(AutomationTarget::Tempo), None);
        p.track_mutes[2] = false;
        p.auto_clips[0].muted = true;
        assert_eq!(p.automated_by(AutomationTarget::Tempo), None);
    }

    #[test]
    fn drum_cutoff_cannot_get_an_automation_clip() {
        let mut p = Project::empty();
        let bass = p.add_channel(InstKind::Bass);
        assert!(p.channels[0].kind.is_drum());
        assert!(!AutomationTarget::ChannelCutoff(0).can_add(&p));
        assert!(AutomationTarget::ChannelCutoff(bass).can_add(&p));
        assert!(AutomationTarget::ChannelVolume(0).can_add(&p));
        assert!(!AutomationTarget::ChannelVolume(99).can_add(&p));
        // a saved clip on a drum's cutoff is still kept
        assert!(AutomationTarget::ChannelCutoff(0).exists_in(&p));
    }

    #[test]
    fn the_sampler_is_offered_only_with_file_access() {
        assert_eq!(InstKind::offered(true).collect::<Vec<_>>(), InstKind::ALL.to_vec());
        let web: Vec<_> = InstKind::offered(false).collect();
        assert!(!web.contains(&InstKind::Sampler));
        assert_eq!(web.len(), InstKind::ALL.len() - 1);
    }

    #[test]
    fn volume_curve_anchors() {
        assert!(near(channel_gain(1.0), 1.0, 1e-6));
        assert!(near(fader_gain(FADER_UNITY), 1.0, 1e-6));
        assert_eq!(fader_db(0.0), f32::NEG_INFINITY);
        assert!((5.5..6.0).contains(&fader_db(1.0)));
        let g = channel_gain(CHANNEL_DEFAULT_VOLUME);
        assert!(g < 1.0 && g > 0.4);
        let levels: Vec<f32> = (1..=10).map(|i| taper(i as f32 / 10.0)).collect();
        assert!(levels.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn pan_law_is_constant_power() {
        for pan in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            let (l, r) = pan_gains(pan);
            assert!(near(l * l + r * r, 1.0, 1e-5), "pan {pan}");
        }
        let (l, r) = pan_gains(0.0);
        assert!(near(l, std::f32::consts::FRAC_1_SQRT_2, 1e-3) && near(r, std::f32::consts::FRAC_1_SQRT_2, 1e-3));
        let (l, r) = pan_gains(-1.0);
        assert!(near(l, 1.0, 1e-5) && near(r, 0.0, 1e-5));
    }

    #[test]
    fn timing_constants_and_conversions() {
        assert_eq!(STEP_TICKS, 24);
        assert_eq!(STEPS_PER_BAR, 16);
        assert_eq!(BAR_TICKS, 384);
        assert!((samples_per_tick(44100.0, 140.0) - 196.875).abs() < 1e-9);
        assert!((ticks_per_second(120.0) - 192.0).abs() < 1e-9);
        assert_eq!(samples_per_tick(44100.0, 1.0), samples_per_tick(44100.0, TEMPO_MIN));
    }

    #[test]
    fn swing_snaps_to_whole_percent() {
        assert_eq!(snap_swing(0.126), 0.13);
        assert_eq!(snap_swing(2.0), 1.0);
        assert_eq!(snap_swing(-1.0), 0.0);
    }

    #[test]
    fn set_steps_resizes_every_channel() {
        let mut p = Pattern::new(0, 3);
        p.set_steps(32, 3);
        assert!(p.data.iter().all(|d| d.steps.len() == 32));
        p.data[1].steps[31] = 0.9;
        p.set_steps(16, 3);
        assert_eq!(p.steps, 16);
        assert!(p.data.iter().all(|d| d.steps.len() == 16));
        p.set_steps(64, 4);
        assert_eq!(p.data.len(), 4);
        assert!(p.data.iter().all(|d| d.steps.len() == 64));
    }

    #[test]
    fn pattern_length_rounds_to_whole_beats() {
        let mut p = Pattern::new(0, 1);
        assert_eq!(p.length_ticks(), 384);
        p.steps = 32;
        assert_eq!(p.length_ticks(), 768);
        p.steps = 16;
        p.data[0].notes.push(Note { key: 60, start: 380, len: 5, vel: 0.8, muted: false });
        assert_eq!(p.length_ticks(), 480);
    }

    #[test]
    fn add_channel_names_and_routes() {
        let mut p = Project::empty();
        assert_eq!(p.channels.len(), 4);
        for (i, c) in p.channels.iter().enumerate() {
            assert_eq!(c.insert, i + 1);
        }
        let i = p.add_channel(InstKind::Kick);
        assert_eq!(p.channels[i].name, "Kick 2");
        assert_eq!(p.channels[i].insert, 5);
        assert!(p.patterns.iter().all(|pt| pt.data.len() == 5));
    }

    #[test]
    fn remove_channel_keeps_the_last_one_and_pattern_data_aligned() {
        let mut p = Project::empty();
        while p.channels.len() > 1 {
            p.remove_channel(0);
            assert_eq!(p.patterns[0].data.len(), p.channels.len());
        }
        p.remove_channel(0);
        assert_eq!(p.channels.len(), 1);
        assert_eq!(p.patterns[0].data.len(), 1);
    }

    #[test]
    fn add_pattern_stops_at_the_limit() {
        let mut p = Project::empty();
        for _ in 0..MAX_PATTERNS + 5 {
            p.add_pattern();
        }
        assert_eq!(p.patterns.len(), MAX_PATTERNS);
    }

    #[test]
    fn measured_tempo_window() {
        assert_eq!(measure_tempo(8.0, (44100.0 * 60.0 * 8.0 / 140.0) as u64, 44100), Some(140.0));
        assert_eq!(measure_tempo(1.0, 0, 44100), None);
        assert_eq!(measure_tempo(1.0, 44100 / 20, 44100), None);
        assert_eq!(measure_tempo(1.0, 44100 * 10, 44100), None);
    }

    #[test]
    fn key_names() {
        assert_eq!(key_name(60), "C5");
        assert_eq!(key_name(61), "C#5");
    }

    #[test]
    fn sanitize_breaks_send_loops_as_well_as_out_loops() {
        let mut p = Project::empty();
        p.mixer[1].route_to = 2;
        p.mixer[2].send_to = Some(1); // route 1 -> 2 and send 2 -> 1 is a loop through both kinds of link
        p.mixer[3].route_to = 4;
        p.mixer[4].route_to = 3; // a plain OUT loop
        p.sanitize();
        for i in 1..=MIXER_INSERTS {
            for dst in [Some(p.mixer[i].route_to).filter(|&d| d > 0), p.mixer[i].send_to].into_iter().flatten() {
                assert!(!link_closes_loop(&p.mixer, i, dst), "loop left through {i} -> {dst}");
            }
        }
        assert!(p.mixer[3].route_to == 0 || p.mixer[4].route_to == 0, "the OUT loop 3 <-> 4 is broken");
    }

    #[test]
    fn bus_links_that_would_loop_are_refused() {
        let mut p = Project::empty();
        p.mixer[1].route_to = 2;
        assert!(link_closes_loop(&p.mixer, 2, 1), "2 -> 1 closes 1 -> 2");
        assert!(!link_closes_loop(&p.mixer, 3, 1), "3 -> 1 is fine");
        assert!(!link_closes_loop(&p.mixer, 1, 0), "every insert may feed master");
        p.mixer[2].send_to = Some(3);
        assert!(link_closes_loop(&p.mixer, 3, 1), "3 -> 1 closes 1 -> 2 -> (send) 3");
        assert!(!link_closes_loop(&p.mixer, 4, 1), "4 -> 1 closes nothing");
    }

    #[test]
    fn sanitize_leaves_good_projects_alone() {
        for p in [Project::empty(), Project::demo()] {
            let before = serde_json::to_value(&p).unwrap();
            let mut q = p.clone();
            q.sanitize();
            assert_eq!(before, serde_json::to_value(&q).unwrap());
        }
    }

    #[test]
    fn sanitize_is_idempotent() {
        let p = broken_project();
        let once = serde_json::to_value(&p).unwrap();
        let mut q = p.clone();
        q.sanitize();
        assert_eq!(once, serde_json::to_value(&q).unwrap());
    }

    #[test]
    fn sanitize_repairs_a_broken_project() {
        let p = broken_project();
        assert_eq!(p.mixer.len(), MIXER_TRACKS);
        assert!(p.mixer.iter().all(|m| m.slots.len() == FX_SLOTS));
        assert_eq!(p.track_names.len(), PLAYLIST_TRACKS);
        assert_eq!(p.track_names[0], "Track 1");
        assert!(p.channels.iter().all(|c| c.insert <= MIXER_INSERTS));
        assert_eq!(p.channels[0].insert, MIXER_INSERTS);
        assert_eq!(p.tempo, TEMPO_MIN);
        let pat = &p.patterns[0];
        assert_eq!(pat.steps, 16);
        assert!(pat.data.iter().all(|d| d.steps.len() == 16));
        let n = pat.data[0].notes[0];
        assert_eq!(n.key, 127);
        assert!(n.start as u64 + n.len as u64 <= MAX_TICKS as u64);
        assert!(n.len >= 1 && n.vel <= 1.0);
        assert_eq!(p.clips, vec![Clip { track: 0, pattern: 0, start: 384, len: 384, offset: 0, muted: false }]);
    }

    #[test]
    fn sanitize_handles_non_finite_numbers() {
        let mut p = Project::empty();
        p.tempo = f32::NAN;
        p.swing = f32::INFINITY;
        p.master_volume = f32::NAN;
        p.channels[0].volume = f32::NAN;
        p.channels[0].params.cutoff = f32::NAN;
        p.mixer[1].volume = f32::NAN;
        p.mixer[1].pan = f32::INFINITY;
        p.patterns[0].data[0].steps[0] = f32::NAN;
        p.sanitize();
        assert_eq!(p.tempo, DEFAULT_TEMPO);
        assert_eq!(p.swing, 0.0);
        assert_eq!(p.master_volume, FADER_UNITY);
        assert_eq!(p.channels[0].volume, CHANNEL_DEFAULT_VOLUME);
        assert!(p.channels[0].params.cutoff.is_finite());
        assert_eq!(p.mixer[1].volume, FADER_UNITY);
        assert_eq!(p.mixer[1].pan, 0.0);
        assert_eq!(p.patterns[0].data[0].steps[0], 0.0);
    }

    #[test]
    fn sanitize_adds_missing_channels_and_patterns() {
        let mut v = serde_json::to_value(Project::empty()).unwrap();
        v["channels"] = json!([]);
        v["patterns"] = json!([]);
        let p = Project::from_json(&v.to_string()).unwrap();
        assert_eq!(p.channels.len(), 1);
        assert_eq!(p.patterns.len(), 1);
        assert_eq!(p.patterns[0].data.len(), 1);
    }

    #[test]
    fn from_json_rejects_garbage() {
        let e = Project::from_json("{\"nope\": 1}").unwrap_err();
        assert!(e.starts_with("not a BeatCraft project"), "{e}");
    }

    #[test]
    fn json_round_trip_is_stable() {
        let a = serde_json::to_string(&Project::demo()).unwrap();
        let b = serde_json::to_string(&Project::from_json(&a).unwrap()).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn projects_saved_before_the_lfo_and_sampler_still_load() {
        let mut v = serde_json::to_value(Project::demo()).unwrap();
        for c in v["channels"].as_array_mut().unwrap() {
            let params = c["params"].as_object_mut().unwrap();
            for k in ["lfo_rate", "lfo_amount", "lfo_target"] {
                assert!(params.remove(k).is_some(), "{k} is saved");
            }
            assert!(c.get("sample").is_none(), "a channel without a sample saves no sample field");
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        assert_eq!(p, Project::demo());
        for c in &p.channels {
            assert_eq!((c.params.lfo_rate, c.params.lfo_amount, c.params.lfo_target), (LFO_RATE_DEFAULT, 0.0, LfoTarget::Pitch));
            assert!(c.sample.is_none());
        }
    }

    #[test]
    fn sanitize_clamps_lfo_and_root_key() {
        let mut p = Project::empty();
        p.channels[0].params.lfo_rate = f32::NAN;
        p.channels[0].params.lfo_amount = 7.0;
        p.channels[1].params.lfo_rate = 500.0;
        p.channels[1].sample = Some(SampleSlot { path: "x.wav".into(), root_key: 250, audio: None, error: None });
        p.sanitize();
        assert_eq!((p.channels[0].params.lfo_rate, p.channels[0].params.lfo_amount), (LFO_RATE_DEFAULT, 1.0));
        assert_eq!(p.channels[1].params.lfo_rate, LFO_RATE_MAX);
        assert_eq!(p.channels[1].sample.as_ref().unwrap().root_key, 127);
    }

    #[test]
    fn make_sampler_keeps_the_lfo_and_names_the_channel_after_the_file() {
        let mut c = Channel::new(InstKind::Lead, 1);
        c.params.lfo_amount = 0.4;
        c.make_sampler(SampleSlot { path: "/tmp/drums/break.wav".into(), root_key: 60, audio: None, error: None });
        assert_eq!((c.kind, c.name.as_str(), c.params.lfo_amount, c.params.sustain), (InstKind::Sampler, "break", 0.4, 1.0));
        c.make_sampler(SampleSlot { path: "/tmp/drums/snap.wav".into(), root_key: 60, audio: None, error: None });
        assert_eq!(c.name, "snap", "a name taken from the old file follows the new one");
        c.name = "My loop".into();
        c.make_sampler(SampleSlot { path: "/tmp/other.wav".into(), root_key: 60, audio: None, error: None });
        assert_eq!(c.name, "My loop", "a name the user gave is kept");
    }

    #[test]
    fn projects_saved_before_the_transport_settings_still_load() {
        let mut v = serde_json::to_value(Project::demo()).unwrap();
        v.as_object_mut().unwrap().retain(|k, _| k != "metronome" && k != "count_in_bars");
        let p = Project::from_json(&v.to_string()).unwrap();
        assert_eq!(p.transport(), (false, 0));
    }

    #[test]
    fn projects_saved_before_markers_still_load() {
        let mut v = serde_json::to_value(Project::demo()).unwrap();
        v.as_object_mut().unwrap().remove("markers");
        let p = Project::from_json(&v.to_string()).unwrap();
        assert!(p.markers.is_empty());
    }

    #[test]
    fn markers_stay_sorted_and_round_trip() {
        let mut p = Project::empty();
        assert_eq!(p.add_marker(8, "Chorus".into()), Some(0));
        assert_eq!(p.add_marker(0, "Intro".into()), Some(0));
        assert_eq!(p.add_marker(8, "Drop".into()), Some(2), "after the marker already at that bar");
        assert_eq!(p.add_marker(5000, "End".into()), Some(3));
        assert_eq!(p.markers[3].bar, MAX_SONG_BARS - 1);
        assert_eq!(p.move_marker(0, 9), Some(2));
        assert_eq!(p.markers.iter().map(|m| m.bar).collect::<Vec<_>>(), vec![8, 8, 9, MAX_SONG_BARS - 1]);
        assert_eq!(p.move_marker(9, 1), None);
        let q = Project::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(q.markers, p.markers);
        // a hand-edited file is put back in order, with names cleaned
        let mut v = serde_json::to_value(&p).unwrap();
        v["markers"] = serde_json::json!([{"bar": 7, "name": "  B  "}, {"bar": 2, "name": ""}, {"bar": 99999, "name": "x"}]);
        let r = Project::from_json(&v.to_string()).unwrap();
        let got: Vec<_> = r.markers.iter().map(|m| (m.bar, m.name.as_str())).collect();
        assert_eq!(got, vec![(2, "Marker"), (7, "B"), (MAX_SONG_BARS - 1, "x")]);
        assert_eq!(clean_marker_name(&"y".repeat(100)).map(|n| n.chars().count()), Some(MARKER_NAME_MAX));
        assert_eq!(clean_marker_name("   "), None);
    }

    #[test]
    fn marker_loop_runs_to_the_next_later_marker_or_the_song_end() {
        let mut p = Project::empty();
        p.clips.push(Clip { track: 0, pattern: 0, start: 0, len: 6 * BAR_TICKS, offset: 0, muted: false });
        p.add_marker(1, "A".into());
        p.add_marker(1, "A2".into());
        p.add_marker(4, "B".into());
        p.add_marker(10, "C".into());
        assert_eq!(p.marker_loop(0), Some((BAR_TICKS, 4 * BAR_TICKS)), "skips the marker at the same bar");
        assert_eq!(p.marker_loop(2), Some((4 * BAR_TICKS, 10 * BAR_TICKS)));
        assert_eq!(p.marker_loop(3), None, "the song ends before the last marker");
        assert_eq!(p.marker_loop(9), None);
        p.markers.pop();
        assert_eq!(p.marker_loop(2), Some((4 * BAR_TICKS, p.song_length_ticks())));
    }

    #[test]
    fn step_params_round_trip_through_save_and_load() {
        let mut p = Project::demo();
        let d = &mut p.patterns[0].data[0];
        d.set(StepParam::Pitch, 2, 7.0);
        d.set(StepParam::Pan, 3, -0.5);
        d.set(StepParam::Shift, 5, 0.25);
        let loaded = Project::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
        let d = &loaded.patterns[0].data[0];
        assert_eq!(d.params(2), StepParams { pitch: 7.0, pan: 0.0, shift: 0.0 });
        assert_eq!(d.get(StepParam::Pan, 3), -0.5);
        assert_eq!(d.get(StepParam::Shift, 5), 0.25);
        assert_eq!(loaded, p);
    }

    #[test]
    fn projects_saved_before_step_params_load_neutral() {
        let mut v = serde_json::to_value(Project::demo()).unwrap();
        for pat in v["patterns"].as_array_mut().unwrap() {
            for d in pat["data"].as_array_mut().unwrap() {
                d.as_object_mut().unwrap().retain(|k, _| k == "steps" || k == "notes");
            }
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        assert!(p.patterns.iter().all(|pat| pat.data.iter().all(|d| d.is_sized(pat.steps))));
        assert!(p.patterns.iter().flat_map(|pat| &pat.data).all(|d| (0..d.steps.len()).all(|s| d.params(s) == StepParams::default())));
        assert_eq!(p, Project::demo(), "an older file plays as before");
    }

    #[test]
    fn step_params_are_clamped_on_set_and_on_load() {
        let mut d = ChannelPattern::default();
        d.resize_steps(4);
        d.set(StepParam::Pitch, 0, 30.4);
        d.set(StepParam::Pan, 1, -3.0);
        d.set(StepParam::Shift, 2, 2.0);
        d.set(StepParam::Pitch, 3, 2.6);
        assert_eq!((d.step_pitch[0], d.step_pan[1], d.step_shift[2], d.step_pitch[3]), (12.0, -1.0, STEP_SHIFT_MAX, 3.0));
        d.set(StepParam::Shift, 9, 0.5); // no such step: nothing happens
        assert_eq!(d.step_shift.len(), 4);
        let mut p = Project::empty();
        p.patterns[0].data[0].step_pitch[0] = f32::NAN;
        p.patterns[0].data[0].step_shift[1] = -1.0;
        p.patterns[0].data[0].step_pan.truncate(3);
        p.sanitize();
        let d = &p.patterns[0].data[0];
        assert_eq!((d.step_pitch[0], d.step_shift[1]), (0.0, 0.0));
        assert!(d.is_sized(16));
    }

    #[test]
    fn count_in_snaps_to_the_offered_lengths() {
        let snapped: Vec<u8> = [0, 1, 2, 3, 4, 7, 8, 255].iter().map(|&b| snap_count_in(b)).collect();
        assert_eq!(snapped, vec![0, 1, 2, 2, 4, 4, 4, 4]);
        let mut p = Project::empty();
        p.count_in_bars = 3;
        p.sanitize();
        assert_eq!(p.count_in_bars, 2);
    }

    #[test]
    fn clone_and_move_channel_keep_patterns_aligned() {
        let mut p = Project::empty();
        p.patterns[0].data[0].steps[0] = 0.9;
        let c = p.clone_channel(0).unwrap();
        assert_eq!(c, 1);
        assert_eq!(p.channels[1].name, "Kick copy");
        assert_eq!(p.patterns[0].data.len(), p.channels.len());
        assert_eq!(p.patterns[0].data[1].steps[0], 0.0, "cloned channel starts without steps");
        assert!(p.move_channel(0, 2));
        assert_eq!(p.channels[2].name, "Kick");
        assert_eq!(p.patterns[0].data[2].steps[0], 0.9);
        assert!(!p.move_channel(0, 99), "out of range changes nothing");
        assert_eq!(p.channels[2].name, "Kick");
    }

    #[test]
    fn moved_index_follows_a_list_move() {
        // Moving item 1 to 3 in [a b c d e] gives [a c d b e].
        let after: Vec<usize> = (0..5).map(|i| moved_index(i, 1, 3)).collect();
        assert_eq!(after, [0, 3, 1, 2, 4]);
        let back: Vec<usize> = (0..5).map(|i| moved_index(i, 3, 1)).collect();
        assert_eq!(back, [0, 2, 3, 1, 4]);
        assert_eq!(moved_index(2, 2, 2), 2);
    }

    #[test]
    fn channel_automation_follows_clone_move_and_remove() {
        let mut p = Project::empty();
        let lane = |c| AutomationLane { name: "lvl".into(), target: AutomationTarget::ChannelVolume(c), color: [0; 3], points: Vec::new(), muted: false };
        p.automations = vec![lane(0), lane(2), AutomationLane { target: AutomationTarget::MasterVolume, ..lane(0) }];
        p.clone_channel(0); // Kick, Kick copy, Clap, Hat, Snare
        assert_eq!(p.automations[1].target, AutomationTarget::ChannelVolume(3), "lanes below the copy shift down");
        p.move_channel(0, 4); // Kick copy, Clap, Hat, Snare, Kick
        assert_eq!(p.automations[0].target, AutomationTarget::ChannelVolume(4));
        assert_eq!(p.automations[1].target, AutomationTarget::ChannelVolume(2));
        p.remove_channel(4);
        assert_eq!(p.automations.len(), 2, "the removed channel's lane goes with it");
        assert_eq!(p.automations[0].target, AutomationTarget::ChannelVolume(2));
        assert_eq!(p.automations[1].target, AutomationTarget::MasterVolume);
    }

    #[test]
    fn a_project_without_solo_and_mute_fields_loads() {
        let mut v = serde_json::to_value(Project::demo()).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("track_mutes");
        obj.remove("track_solos");
        for c in v["channels"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("solo");
        }
        for c in v["clips"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("muted");
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        assert!(p.channels.iter().all(|c| !c.solo));
        assert!(p.clips.iter().all(|c| !c.muted));
        assert_eq!((p.track_mutes.len(), p.track_solos.len()), (PLAYLIST_TRACKS, PLAYLIST_TRACKS));
        assert!(p.track_mutes.iter().chain(&p.track_solos).all(|&b| !b));
    }

    #[test]
    fn pattern_clone_remove_and_make_clip_unique() {
        let mut p = Project::empty();
        p.clips.push(Clip { track: 0, pattern: 0, start: 0, len: BAR_TICKS, offset: 0, muted: false });
        let p1 = p.make_clip_unique(0).unwrap();
        assert_eq!(p1, 1);
        assert_eq!(p.clips[0].pattern, 1);
        assert!(p.remove_pattern(0));
        assert_eq!(p.patterns.len(), 1);
        assert_eq!(p.clips[0].pattern, 0, "later clip pattern index shifts down");
        assert!(!p.remove_pattern(0), "keeps the last pattern");
    }

    #[test]
    fn sanitize_breaks_bus_cycles_and_interpolates_automation() {
        let mut p = Project::empty();
        p.mixer[1].route_to = 2;
        p.mixer[2].route_to = 1;
        p.mixer[3].send_to = Some(3); // self-send invalid
        p.automations.push(AutomationLane {
            name: "Fade".into(),
            target: AutomationTarget::MasterVolume,
            color: [200, 150, 80],
            points: vec![AutoPoint::new(BAR_TICKS, 1.0), AutoPoint::new(0, 0.0)],
            muted: false,
        });
        p.sanitize();
        assert!(!(p.mixer[1].route_to == 2 && p.mixer[2].route_to == 1), "cycle must be broken");
        assert_eq!(p.mixer[3].send_to, None);
        let lane = &p.automations[0];
        assert_eq!(lane.points[0].tick, 0);
        assert!((lane.value_at((BAR_TICKS / 2) as f64).unwrap() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn fingerprint_follows_the_saved_content() {
        let a = Project::demo();
        let mut b = a.clone();
        assert_eq!(project_fingerprint(&a), project_fingerprint(&b));
        b.tempo += 1.0;
        assert_ne!(project_fingerprint(&a), project_fingerprint(&b));
        b.tempo = a.tempo;
        assert_eq!(project_fingerprint(&a), project_fingerprint(&b), "back to the same content, same fingerprint");
    }

    #[test]
    fn autosave_is_due_only_at_or_after_the_tick() {
        assert!(!autosave_due(59.9, AUTOSAVE_INTERVAL_SECS));
        assert!(autosave_due(60.0, AUTOSAVE_INTERVAL_SECS));
        assert!(autosave_due(125.0, 120.0));
    }

    #[test]
    fn recovery_is_offered_only_for_a_newer_intact_autosave() {
        let good = serde_json::to_string(&Project::demo()).unwrap();
        // no autosave: nothing to offer
        assert!(recovery_offer(None, None).is_none());
        assert!(recovery_offer(None, Some(5)).is_none());
        // an autosave and no explicit save ever: offer it
        assert!(recovery_offer(Some((10, &good)), None).is_some());
        // newer than the last explicit save: offer it
        assert!(recovery_offer(Some((10, &good)), Some(9)).is_some());
        // the same age or older than the last explicit save: the save already holds it
        assert!(recovery_offer(Some((10, &good)), Some(10)).is_none());
        assert!(recovery_offer(Some((10, &good)), Some(11)).is_none());
        // newer but damaged: never offered
        let torn = &good[..good.len() / 2];
        assert!(recovery_offer(Some((10, torn)), None).is_none());
        assert!(recovery_offer(Some((10, "not json")), None).is_none());
    }

    #[test]
    fn offered_recovery_is_the_saved_project() {
        let mut p = Project::demo();
        p.tempo = 97.0;
        let text = serde_json::to_string(&p).unwrap();
        let got = recovery_offer(Some((2, &text)), None).expect("offered");
        assert_eq!(got, p);
    }

    #[test]
    fn old_projects_load_with_no_sidechain_and_none_is_not_written() {
        // An older file has no `comp_sidechain` key on any insert.
        let mut v = serde_json::to_value(Project::empty()).unwrap();
        for m in v["mixer"].as_array_mut().unwrap() {
            m.as_object_mut().unwrap().remove("comp_sidechain");
        }
        let p = Project::from_json(&v.to_string()).unwrap();
        assert!(p.mixer.iter().all(|m| m.comp_sidechain.is_none()));
        // No sidechain is not written, so files without one look as they did.
        let out = serde_json::to_value(&p).unwrap();
        assert!(out["mixer"][1].get("comp_sidechain").is_none());
        // A sidechain round-trips.
        let mut p = p;
        p.mixer[2].comp_sidechain = Some(1);
        let back = Project::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.mixer[2].comp_sidechain, Some(1));
    }

    #[test]
    fn sidechain_links_count_as_loops_and_sanitize_drops_bad_ones() {
        let mut p = Project::empty();
        // pad (2) keyed by kick (1): kick must run before pad, so pad -> kick routing would loop.
        p.mixer[2].comp_sidechain = Some(1);
        assert!(link_closes_loop(&p.mixer, 2, 1), "OUT 2 -> 1 closes the sidechain 1 -> 2");
        assert!(!sidechain_allowed(&p.mixer, 1, 2), "keying 1 from 2 closes 1 -> 2");
        assert!(sidechain_allowed(&p.mixer, 3, 1), "one source may key many inserts");
        assert!(!sidechain_allowed(&p.mixer, 2, 2), "not from itself");
        assert!(!sidechain_allowed(&p.mixer, 0, 1), "not on Master");
        assert!(!sidechain_allowed(&p.mixer, 2, MIXER_TRACKS - 1), "not from Current");
        // A loop through OUT and a sidechain: 1 -> (OUT) 3, 3 keys 1. The sidechain is dropped, the route kept.
        p.mixer[1].route_to = 3;
        p.mixer[1].comp_sidechain = Some(3);
        // Self, Master and out-of-range sources are dropped.
        p.mixer[4].comp_sidechain = Some(4);
        p.mixer[0].comp_sidechain = Some(1);
        p.mixer[5].comp_sidechain = Some(999);
        p.sanitize();
        assert_eq!(p.mixer[1].route_to, 3);
        assert_eq!(p.mixer[1].comp_sidechain, None);
        assert_eq!(p.mixer[2].comp_sidechain, Some(1));
        assert_eq!((p.mixer[4].comp_sidechain, p.mixer[0].comp_sidechain, p.mixer[5].comp_sidechain), (None, None, None));
    }

    #[test]
    fn old_comp_amount_becomes_compressor_settings_on_load() {
        let mut v = serde_json::to_value(Project::empty()).unwrap();
        v["mixer"][1].as_object_mut().unwrap().remove("compressor");
        v["mixer"][1]["comp"] = json!(0.6);
        v["mixer"][2].as_object_mut().unwrap().remove("compressor");
        v["mixer"][2].as_object_mut().unwrap().remove("comp");
        let mut p: Project = serde_json::from_value(v).unwrap();
        p.sanitize();
        assert_eq!(p.mixer[1].compressor, Some(Compressor::from_legacy_amount(0.6)));
        // No amount in the file: the old default amount, 0.4
        assert_eq!(p.mixer[2].compressor, Some(Compressor::from_legacy_amount(0.4)));
        // Saving writes the settings and never the old amount again.
        let out = serde_json::to_value(&p).unwrap();
        assert!(out["mixer"][1].get("comp").is_none());
        assert!(out["mixer"][1]["compressor"]["ratio"].as_f64().is_some());
        // Settings out of range or not finite are brought back into range.
        p.mixer[3].compressor = Some(Compressor { threshold_db: 5.0, ratio: 0.2, attack_ms: f32::NAN, release_ms: 1e9, makeup_db: -4.0 });
        p.sanitize();
        let c = p.mixer[3].compressor.unwrap();
        assert_eq!(c.threshold_db, 0.0);
        assert_eq!(c.ratio, 1.0);
        assert_eq!(c.attack_ms, Compressor::default().attack_ms);
        assert_eq!(c.release_ms, 1000.0);
        assert_eq!(c.makeup_db, 0.0);
    }

    #[test]
    fn legacy_amount_zero_does_nothing_and_one_is_firm() {
        let off = Compressor::from_legacy_amount(0.0);
        assert_eq!(off.ratio, 1.0);
        assert!(off.makeup_db.abs() < 1e-6);
        let full = Compressor::from_legacy_amount(1.0);
        assert!((full.ratio - 6.0).abs() < 1e-6);
        assert!((full.threshold_db - 20.0 * 0.13f32.log10()).abs() < 1e-4);
    }

    #[test]
    fn automation_clips_round_trip_through_save_and_load() {
        let mut p = Project::demo();
        let mut c = AutomationClip::flat(3, BAR_TICKS, 2 * BAR_TICKS, AutomationTarget::ChannelPan(1), 0.5);
        c.points = vec![AutoPoint::new(0, 0.1), AutoPoint::new(96, 0.9), AutoPoint::new(2 * BAR_TICKS, 0.4)];
        c.muted = true;
        p.auto_clips.push(c);
        p.auto_clips.push(AutomationClip::flat(4, 0, BAR_TICKS, AutomationTarget::Tempo, tempo_to_unit(120.0)));
        let text = serde_json::to_string(&p).unwrap();
        let back = Project::from_json(&text).unwrap();
        assert_eq!(back.auto_clips, p.auto_clips);
        assert_eq!(back, p);
    }

    #[test]
    fn a_project_without_automation_clips_still_opens() {
        let mut v = serde_json::to_value(Project::demo()).unwrap();
        v.as_object_mut().unwrap().remove("auto_clips");
        let p = Project::from_json(&v.to_string()).unwrap();
        assert!(p.auto_clips.is_empty());
        // and a clip saved without its `muted` flag loads unmuted
        let mut v = serde_json::to_value(Project::empty()).unwrap();
        v["auto_clips"] = json!([{"track": 0, "start": 0, "len": 384, "target": "MasterVolume", "points": [{"tick": 0, "value": 0.5}]}]);
        let p = Project::from_json(&v.to_string()).unwrap();
        assert_eq!(p.auto_clips.len(), 1);
        assert!(!p.auto_clips[0].muted);
    }

    #[test]
    fn broken_automation_clips_are_repaired_or_dropped_on_load() {
        let mut v = serde_json::to_value(Project::empty()).unwrap();
        v["auto_clips"] = json!([
            {"track": 0, "start": 0, "len": 384, "target": {"ChannelVolume": 99}, "points": []},
            {"track": 9999, "start": 0, "len": 384, "target": "Tempo", "points": []},
            {"track": 1, "start": 0, "len": 0, "target": {"MixerVolume": 5},
             "points": [{"tick": 900, "value": 7.0}, {"tick": 0, "value": -1.0}]},
        ]);
        let p = Project::from_json(&v.to_string()).unwrap();
        assert_eq!(p.auto_clips.len(), 1, "unknown channel and track are dropped");
        let c = &p.auto_clips[0];
        assert_eq!(c.len, 1);
        assert_eq!(c.points, vec![AutoPoint::new(0, 0.0), AutoPoint::new(1, 1.0)]);
    }

    #[test]
    fn automation_clip_value_is_linear_and_only_inside_the_clip() {
        let mut c = AutomationClip::flat(0, 384, 384, AutomationTarget::MasterVolume, 0.0);
        c.points = vec![AutoPoint::new(0, 0.0), AutoPoint::new(384, 1.0)];
        assert_eq!(c.value_at(383.0), None);
        assert_eq!(c.value_at(384.0), Some(0.0));
        assert!(near(c.value_at(576.0).unwrap(), 0.5, 1e-6));
        assert_eq!(c.value_at(768.0), None, "the clip's end is outside it");
        let mut p = Project::empty();
        p.auto_clips.push(c);
        assert!(near(p.auto_value(AutomationTarget::MasterVolume, 480.0).unwrap(), 0.25, 1e-6));
        assert_eq!(p.auto_value(AutomationTarget::MasterVolume, 0.0), None);
        assert_eq!(p.song_length_ticks(), 2 * BAR_TICKS, "the song lasts to the end of the automation clip");
    }

    #[test]
    fn automation_follows_channels_when_the_rack_changes() {
        let mut p = Project::empty(); // four channels
        p.auto_clips.push(AutomationClip::flat(0, 0, 384, AutomationTarget::ChannelVolume(1), 0.5));
        p.auto_clips.push(AutomationClip::flat(0, 0, 384, AutomationTarget::ChannelPan(3), 0.5));
        p.auto_clips.push(AutomationClip::flat(0, 0, 384, AutomationTarget::Tempo, 0.5));
        p.remove_channel(1);
        assert_eq!(p.auto_clips.iter().map(|c| c.target).collect::<Vec<_>>(), vec![AutomationTarget::ChannelPan(2), AutomationTarget::Tempo]);
        p.clone_channel(0);
        assert_eq!(p.auto_clips[0].target, AutomationTarget::ChannelPan(3));
        p.move_channel(3, 0);
        assert_eq!(p.auto_clips[0].target, AutomationTarget::ChannelPan(0));
    }

    #[test]
    fn curve_shapes_travel_between_points() {
        let seg = |shape| [AutoPoint { tick: 0, value: 0.0, shape }, AutoPoint::new(100, 1.0)];
        let at = |shape, t: f64| curve_value(&seg(shape), t).unwrap();
        assert!((at(CurveShape::Linear, 25.0) - 0.25).abs() < 1e-6);
        for t in [0.0, 50.0, 99.0] {
            assert_eq!(at(CurveShape::Hold, t), 0.0, "hold at {t}");
        }
        assert_eq!(at(CurveShape::Hold, 100.0), 1.0);
        assert!((at(CurveShape::Smooth, 50.0) - 0.5).abs() < 1e-6);
        assert!((at(CurveShape::Smooth, 25.0) - 0.15625).abs() < 1e-6);
    }

    #[test]
    fn a_hold_jumps_at_the_next_point_inside_a_longer_curve() {
        let pts = [AutoPoint { tick: 0, value: 0.2, shape: CurveShape::Hold }, AutoPoint::new(100, 0.8), AutoPoint::new(200, 0.4)];
        assert_eq!(curve_value(&pts, 99.0), Some(0.2));
        assert_eq!(curve_value(&pts, 100.0), Some(0.8));
        assert!((curve_value(&pts, 150.0).unwrap() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn point_shapes_save_only_when_not_linear_and_old_files_load_as_linear() {
        let old: AutoPoint = serde_json::from_str(r#"{"tick":5,"value":0.5}"#).unwrap();
        assert_eq!(old.shape, CurveShape::Linear);
        assert!(!serde_json::to_string(&AutoPoint::new(5, 0.5)).unwrap().contains("shape"));
        let hold = serde_json::to_string(&AutoPoint { tick: 5, value: 0.5, shape: CurveShape::Hold }).unwrap();
        assert!(hold.contains(r#""shape":"Hold""#), "{hold}");
        assert_eq!(serde_json::from_str::<AutoPoint>(&hold).unwrap().shape, CurveShape::Hold);
    }

    #[test]
    fn shapes_cycle_line_hold_smooth() {
        assert_eq!(CurveShape::Linear.next(), CurveShape::Hold);
        assert_eq!(CurveShape::Hold.next(), CurveShape::Smooth);
        assert_eq!(CurveShape::Smooth.next(), CurveShape::Linear);
    }

    #[test]
    fn new_insert_effect_values_have_defaults_and_old_projects_load() {
        let mut v = serde_json::to_value(Insert::new(1)).unwrap();
        for k in ["phaser", "flanger", "gate_threshold_db", "invert"] {
            v.as_object_mut().unwrap().remove(k);
        }
        let ins: Insert = serde_json::from_value(v).unwrap();
        assert_eq!((ins.phaser, ins.flanger, ins.gate_threshold_db, ins.invert), (0.5, 0.5, -40.0, false));
    }

    #[test]
    fn sanitize_clamps_the_new_insert_effect_values() {
        let mut p = Project::empty();
        p.mixer[1].phaser = 7.0;
        p.mixer[1].flanger = f32::NAN;
        p.mixer[1].gate_threshold_db = -500.0;
        p.mixer[2].gate_threshold_db = f32::INFINITY;
        p.sanitize();
        assert_eq!((p.mixer[1].phaser, p.mixer[1].flanger, p.mixer[1].gate_threshold_db, p.mixer[2].gate_threshold_db), (1.0, 0.5, -80.0, -40.0));
    }
}
