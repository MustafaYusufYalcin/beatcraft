//! Sequencer + mixer render engine and the audio output thread.

use crate::model::*;
use crate::synth::{InsertFx, LiveKnobs, Voice};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

pub enum Cmd {
    NoteOn {
        ch: usize,
        key: u8,
        vel: f32,
    },
    NoteOff {
        ch: usize,
        key: u8,
    },
    Preview {
        ch: usize,
        key: u8,
    },
    /// Play these notes of one channel once, from the start of the list (see `audition_notes`).
    Audition {
        ch: usize,
        notes: Vec<AuditionNote>,
    },
    Panic,
}

/// A note to audition: `start` is in ticks from the first note of the audition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuditionNote {
    pub start: u32,
    pub key: u8,
    pub vel: f32,
    pub len: u32,
}

/// The selected notes as an audition. Starts are measured from the earliest selected note, so the
/// audition begins at once; muted notes stay silent, as they do in playback. Empty when nothing
/// selected can sound.
pub fn audition_notes(notes: &[Note], indexes: &[usize]) -> Vec<AuditionNote> {
    let picked: Vec<&Note> = indexes.iter().filter_map(|&i| notes.get(i)).filter(|n| !n.muted).collect();
    let Some(origin) = picked.iter().map(|n| n.start).min() else { return Vec::new() };
    let mut out: Vec<AuditionNote> = picked.iter().map(|n| AuditionNote { start: n.start - origin, key: n.key, vel: n.vel, len: n.len.max(1) }).collect();
    out.sort_by_key(|n| n.start);
    out
}

pub struct Shared {
    pub project: Project,
    pub playing: bool,
    pub song_mode: bool,
    pub current_pattern: usize,
    pub pos_ticks: f64,
    /// True while the count-in before playback runs (the playhead is held then).
    pub counting_in: bool,
    pub cmds: Vec<Cmd>,
    pub meters: Vec<[f32; 2]>,
    pub peak_hold: Vec<[f32; 2]>,
    pub scope: Vec<f32>,
    pub scope_pos: usize,
    pub load: f32,
    pub sample_rate: f32,
    pub voices: usize,
    pub loop_playback: bool,
}

impl Shared {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            playing: false,
            song_mode: false,
            current_pattern: 0,
            pos_ticks: 0.0,
            counting_in: false,
            cmds: Vec::new(),
            meters: vec![[0.0; 2]; MIXER_TRACKS],
            peak_hold: vec![[0.0; 2]; MIXER_TRACKS],
            scope: vec![0.0; 1024],
            scope_pos: 0,
            load: 0.0,
            sample_rate: SAMPLE_RATE as f32,
            voices: 0,
            loop_playback: true,
        }
    }

    pub fn loop_len(&self) -> u32 {
        if self.song_mode {
            self.project.song_length_ticks()
        } else {
            self.project.patterns.get(self.current_pattern).map(|p| p.length_ticks()).unwrap_or(STEPS_PER_BAR * STEP_TICKS)
        }
    }
}

const CHUNK: usize = 64;

/// The beat that falls in `[lo, hi)` in ticks, if any: `Some(true)` for a bar's first beat.
fn metronome_beat(lo: f64, hi: f64) -> Option<bool> {
    let k = (lo / PPQ as f64).ceil() as u64;
    let t = k as f64 * PPQ as f64;
    if t >= lo && t < hi {
        Some(k.is_multiple_of(BEATS_PER_BAR as u64))
    } else {
        None
    }
}

struct Metronome {
    t: f32,
    phase: f32,
    accent: bool,
    active: bool,
}

impl Metronome {
    fn new() -> Self {
        Self { t: 0.0, phase: 0.0, accent: false, active: false }
    }
    fn trigger(&mut self, accent: bool) {
        self.t = 0.0;
        self.phase = 0.0;
        self.accent = accent;
        self.active = true;
    }
    #[inline]
    fn sample(&mut self, sr: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        let dt = 1.0 / sr;
        let hz = if self.accent { 1320.0 } else { 880.0 };
        self.phase = (self.phase + hz * dt) % 1.0;
        let env = (-self.t * 140.0).exp();
        self.t += dt;
        if self.t > 0.04 {
            self.active = false;
        }
        let wave = (self.phase * std::f32::consts::TAU).sin() + 0.35 * (self.phase * 2.0 * std::f32::consts::TAU).sin();
        wave * env * if self.accent { 0.36 } else { 0.24 }
    }
}

pub struct Engine {
    sr: f32,
    voices: Vec<Voice>,
    fx: Vec<Option<InsertFx>>,
    bufs: Vec<[Vec<f32>; 2]>,
    /// Sidechain keys: for each insert that keys another insert's compressor, the per-sample stereo
    /// peak of its output in the current chunk. Allocated once, written only for sidechain sources.
    sc_key: Vec<[f32; CHUNK]>,
    peak_timer: Vec<[u16; 2]>,
    seed: u32,
    metro: Metronome,
    /// Whether the last render ran with the transport playing, to spot a start.
    was_playing: bool,
    /// The count-in of the current start: its length and how many ticks have run.
    /// Nothing is in count-in once `pre_roll_elapsed` reaches `pre_roll_total`.
    pre_roll_total: f64,
    pre_roll_elapsed: f64,
    /// The audition in progress: its channel, the notes not yet started (by start), and how many
    /// ticks it has run.
    aud_ch: usize,
    aud_notes: VecDeque<AuditionNote>,
    aud_pos: f64,
    /// The automation values in force for the current chunk, later entries winning. Its capacity is
    /// reserved up front and never grown, so the audio thread does not allocate for automation.
    auto_now: Vec<(AutomationTarget, f32)>,
    /// The tempo for the current chunk: the project's, or the tempo automation's.
    tempo_now: f32,
}

/// How many automation values can be in force at once (lanes and clips together); more are ignored.
const AUTO_ACTIVE_MAX: usize = 256;

/// The value in force for `target` in a chunk's automation list, the latest entry winning.
fn auto_lookup(list: &[(AutomationTarget, f32)], target: AutomationTarget) -> Option<f32> {
    list.iter().rev().find(|(t, _)| *t == target).map(|(_, v)| *v)
}

struct Trig {
    ch: usize,
    key: u8,
    vel: f32,
    gate_ticks: u32,
    /// Per-step pitch and pan (neutral for piano-roll notes).
    step: StepParams,
}

impl Engine {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            voices: Vec::with_capacity(256),
            fx: (0..MIXER_TRACKS).map(|_| None).collect(),
            bufs: (0..MIXER_TRACKS).map(|_| [vec![0.0; CHUNK], vec![0.0; CHUNK]]).collect(),
            sc_key: vec![[0.0; CHUNK]; MIXER_TRACKS],
            peak_timer: vec![[0; 2]; MIXER_TRACKS],
            seed: 12345,
            metro: Metronome::new(),
            was_playing: false,
            pre_roll_total: 0.0,
            pre_roll_elapsed: 0.0,
            aud_ch: 0,
            aud_notes: VecDeque::new(),
            aud_pos: 0.0,
            auto_now: Vec::with_capacity(AUTO_ACTIVE_MAX),
            tempo_now: DEFAULT_TEMPO,
        }
    }

    /// Collects the automation in force at the playhead (song mode only): lanes first, then the
    /// automation clips that cover it, on tracks that aren't muted, so a clip wins over a lane. The
    /// same rule as [`Project::auto_value`], without allocating.
    fn gather_automation(&mut self, s: &Shared) {
        self.auto_now.clear();
        if s.song_mode {
            let p = &s.project;
            let pos = s.pos_ticks;
            let lanes = p.automations.iter().filter_map(|l| l.value_at(pos).map(|v| (l.target, v)));
            let clips = p.auto_clips.iter().filter(|c| !p.track_mutes.get(c.track).copied().unwrap_or(false)).filter_map(|c| c.value_at(pos).map(|v| (c.target, v)));
            for entry in lanes.chain(clips) {
                if self.auto_now.len() < AUTO_ACTIVE_MAX {
                    self.auto_now.push(entry);
                }
            }
        }
        self.tempo_now = auto_lookup(&self.auto_now, AutomationTarget::Tempo).map_or(s.project.tempo, unit_to_tempo);
    }

    /// Starts the notes of the audition that fall inside this chunk of `n` frames. Each note sounds
    /// for its own length; the audition ends once every note has started.
    fn audition_chunk(&mut self, s: &Shared, n: usize) {
        if self.aud_notes.is_empty() {
            return;
        }
        let tempo = s.project.tempo;
        let tps = ticks_per_second(tempo);
        let end = self.aud_pos + n as f64 / samples_per_tick(self.sr as f64, tempo);
        while let Some(&note) = self.aud_notes.front() {
            if note.start as f64 >= end {
                break;
            }
            self.aud_notes.pop_front();
            let gate = note.len as f64 / tps;
            self.spawn(s, self.aud_ch, note.key, note.vel, gate as f32, false, StepParams::default());
        }
        self.aud_pos = end;
    }

    /// Starts a voice. `step` adds a step's own pitch (semitones) and pan; its shift is applied
    /// earlier, when the step is scheduled.
    #[allow(clippy::too_many_arguments)]
    fn spawn(&mut self, s: &Shared, ch: usize, key: u8, vel: f32, gate_sec: f32, live: bool, step: StepParams) {
        let Some(c) = s.project.channels.get(ch) else { return };
        if c.kind.is_drum() {
            // one voice per drum channel: choke the previous hit (like a mono sampler)
            if c.kind == InstKind::HiHat {
                // closed hat chokes the open hat
                for v in self.voices.iter_mut() {
                    let open = s.project.channels.get(v.channel).map(|oc| oc.kind == InstKind::OpenHat).unwrap_or(false);
                    if v.channel == ch || open {
                        v.done = true;
                    }
                }
            } else {
                for v in self.voices.iter_mut().filter(|v| v.channel == ch) {
                    v.done = true;
                }
            }
        }
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let key_for = if c.kind.is_drum() { ROOT_KEY } else { key };
        let mut v = Voice::new(ch, c.kind, c.params, key_for, c.pitch + s.project.master_pitch + step.pitch, vel, gate_sec, live, self.seed);
        v.pan = step.pan;
        if step.pitch != 0.0 {
            v.set_drum_pitch(step.pitch);
        }
        if let Some(slot) = &c.sample {
            v = v.with_root_key(slot.root_key);
        }
        if self.voices.len() > 160 {
            self.voices.remove(0);
        }
        self.voices.push(v);
    }

    /// One chunk of count-in: the clicks of the beats it covers. The playhead does not move, and
    /// the clicks sound even when the metronome is off.
    fn count_in(&mut self, n: usize) {
        let a = self.pre_roll_elapsed;
        let b = a + n as f64 / samples_per_tick(self.sr as f64, self.tempo_now);
        if let Some(accent) = metronome_beat(a, b) {
            self.metro.trigger(accent);
        }
        self.pre_roll_elapsed = b;
    }

    fn collect(s: &Shared, a: f64, b: f64, out: &mut Vec<Trig>) {
        let p = &s.project;
        let swing_ticks = snap_swing(s.project.swing) * SWING_MAX_DELAY * STEP_TICKS as f32;
        let any_ch_solo = p.channels.iter().any(|c| c.solo);
        let pat_events = |pat: &Pattern, lo: f64, hi: f64, limit: f64, out: &mut Vec<Trig>| {
            // a shifted step still starts inside its pattern
            let last_tick = (pat.length_ticks().max(1) - 1) as f64;
            for (ci, d) in pat.data.iter().enumerate() {
                let Some(ch) = p.channels.get(ci) else { continue };
                if ch.mute || (any_ch_solo && !ch.solo) {
                    continue;
                }
                for (si, vel) in d.steps.iter().enumerate() {
                    if *vel <= 0.0 {
                        continue;
                    }
                    let step = d.params(si);
                    let mut t = (si as u32 * STEP_TICKS) as f64;
                    if si % 2 == 1 {
                        t += swing_ticks as f64;
                    }
                    if step.shift > 0.0 {
                        t = (t + f64::from(step.shift) * f64::from(STEP_TICKS)).min(last_tick);
                    }
                    if t >= lo && t < hi && t < limit {
                        out.push(Trig { ch: ci, key: ROOT_KEY, vel: *vel, gate_ticks: STEP_TICKS, step });
                    }
                }
                for n in &d.notes {
                    if n.muted {
                        continue;
                    }
                    let mut t = n.start as f64;
                    if n.start % STEP_TICKS == 0 && (n.start / STEP_TICKS) % 2 == 1 {
                        t += swing_ticks as f64;
                    }
                    if t >= lo && t < hi && t < limit {
                        out.push(Trig { ch: ci, key: n.key, vel: n.vel, gate_ticks: n.len, step: StepParams::default() });
                    }
                }
            }
        };
        if s.song_mode {
            let any_track_solo = p.track_solos.iter().any(|&solo| solo);
            for c in &p.clips {
                if c.muted {
                    continue;
                }
                let t_muted = p.track_mutes.get(c.track).copied().unwrap_or(false);
                let t_solo = p.track_solos.get(c.track).copied().unwrap_or(false);
                if t_muted || (any_track_solo && !t_solo) {
                    continue;
                }
                let (cs, ce) = (c.start as f64, (c.start + c.len) as f64);
                if ce <= a || cs >= b {
                    continue;
                }
                if let Some(pat) = p.patterns.get(c.pattern) {
                    // clip loops its pattern if longer than the pattern, starting at c.offset
                    let plen = pat.length_ticks().max(1) as f64;
                    let mut clip_pos = 0.0;
                    let mut pat_start = (c.offset as f64) % plen;
                    while clip_pos < c.len as f64 {
                        let slice_len = (plen - pat_start).min(c.len as f64 - clip_pos);
                        let win_lo = (a - cs - clip_pos).max(0.0);
                        let win_hi = (b - cs - clip_pos).min(slice_len);
                        if win_hi > win_lo {
                            pat_events(pat, pat_start + win_lo, pat_start + win_hi, pat_start + slice_len, out);
                        }
                        clip_pos += slice_len;
                        pat_start = 0.0;
                    }
                }
            }
        } else if let Some(pat) = p.patterns.get(s.current_pattern) {
            pat_events(pat, a, b, f64::MAX, out);
        }
    }

    /// Render interleaved stereo (or n-channel) output.
    pub fn render(&mut self, s: &mut Shared, out: &mut [f32], out_ch: usize) {
        let t_start = web_time::Instant::now();
        let frames = out.len() / out_ch;
        // commands
        // taken out and put back so the queue keeps its capacity (the audio side relies on it)
        let mut cmds = std::mem::take(&mut s.cmds);
        for cmd in cmds.drain(..) {
            match cmd {
                Cmd::NoteOn { ch, key, vel } => self.spawn(s, ch, key, vel, f32::MAX, true, StepParams::default()),
                Cmd::NoteOff { ch, key } => {
                    for v in self.voices.iter_mut().filter(|v| v.live && v.channel == ch && v.key == key) {
                        v.release();
                    }
                }
                Cmd::Preview { ch, key } => self.spawn(s, ch, key, 0.8, 0.25, false, StepParams::default()),
                Cmd::Audition { ch, notes } => {
                    self.aud_ch = ch;
                    self.aud_notes = notes.into_iter().collect();
                    self.aud_pos = 0.0;
                }
                Cmd::Panic => {
                    self.voices.clear();
                    self.aud_notes.clear();
                }
            }
        }
        s.cmds = cmds;
        // A start (play after a stop or a pause) begins the count-in; a stop cancels it.
        let starting = s.playing && !self.was_playing;
        self.was_playing = s.playing;
        if starting {
            self.pre_roll_total = f64::from(s.project.count_in_bars) * f64::from(BEATS_PER_BAR * PPQ);
            self.pre_roll_elapsed = 0.0;
        } else if !s.playing {
            self.pre_roll_total = 0.0;
        }
        let mut trigs = Vec::new();
        let mut done = 0;
        while done < frames {
            let n = CHUNK.min(frames - done);
            self.gather_automation(s);
            let tempo = self.tempo_now;
            // sequencer
            let in_count_in = s.playing && self.pre_roll_elapsed < self.pre_roll_total;
            s.counting_in = in_count_in;
            if in_count_in {
                self.count_in(n);
            } else if s.playing {
                let tps = ticks_per_second(tempo);
                let adv = n as f64 / samples_per_tick(self.sr as f64, tempo);
                let (loop_start, loop_end) = if s.song_mode && s.loop_playback {
                    if let Some((ls, le)) = s.project.loop_range {
                        if ls < le {
                            (ls as f64, le as f64)
                        } else {
                            (0.0, s.loop_len() as f64)
                        }
                    } else {
                        (0.0, s.loop_len() as f64)
                    }
                } else {
                    (0.0, s.loop_len() as f64)
                };
                let span = (loop_end - loop_start).max(1.0);
                if s.pos_ticks < loop_start || s.pos_ticks >= loop_end {
                    s.pos_ticks = loop_start + (s.pos_ticks - loop_start).rem_euclid(span);
                }
                let a = s.pos_ticks;
                let b = a + adv;
                if s.project.metronome {
                    if b <= loop_end {
                        if let Some(acc) = metronome_beat(a, b) {
                            self.metro.trigger(acc);
                        }
                    } else if let Some(acc) = metronome_beat(a, loop_end).or_else(|| if s.loop_playback { metronome_beat(loop_start, loop_start + (b - loop_end)) } else { None }) {
                        self.metro.trigger(acc);
                    }
                }
                trigs.clear();
                if b <= loop_end {
                    Self::collect(s, a, b, &mut trigs);
                } else {
                    Self::collect(s, a, loop_end, &mut trigs);
                    if s.loop_playback {
                        Self::collect(s, loop_start, loop_start + (b - loop_end), &mut trigs);
                    }
                }
                for t in trigs.drain(..) {
                    let gate = t.gate_ticks as f64 / tps;
                    self.spawn(s, t.ch, t.key, t.vel, gate as f32, false, t.step);
                }
                if b >= loop_end && !s.loop_playback {
                    s.playing = false;
                    s.pos_ticks = 0.0;
                } else {
                    s.pos_ticks = if b >= loop_end { loop_start + (b - loop_end) % span } else { b };
                }
            }
            self.audition_chunk(s, n);
            // clear buffers
            for b in self.bufs.iter_mut() {
                b[0][..n].fill(0.0);
                b[1][..n].fill(0.0);
            }
            let mut active = [false; MIXER_TRACKS];
            let auto = &self.auto_now;
            let auto_val = |target: AutomationTarget| auto_lookup(auto, target);
            // voices
            for v in self.voices.iter_mut() {
                let Some(c) = s.project.channels.get(v.channel) else {
                    v.done = true;
                    continue;
                };
                let cvol = auto_val(AutomationTarget::ChannelVolume(v.channel)).unwrap_or(c.volume);
                let g = channel_gain(cvol) * 0.8; // headroom so a few channels at default don't clip
                let cpan = auto_val(AutomationTarget::ChannelPan(v.channel)).map_or(c.pan, |u| u * 2.0 - 1.0);
                let (pl, pr) = pan_gains((cpan + v.pan).clamp(-1.0, 1.0));
                // outside a cutoff automation clip the voice goes back to the channel's own cutoff
                v.set_cutoff(auto_val(AutomationTarget::ChannelCutoff(v.channel)).unwrap_or(c.params.cutoff));
                let ins = c.insert.min(MIXER_TRACKS - 1);
                active[ins] = true;
                let [bl, br] = &mut self.bufs[ins];
                // a sampler reads the channel's shared audio in place: no copy, no allocation
                let audio = c.sample.as_ref().and_then(|slot| slot.audio.as_ref());
                for i in 0..n {
                    let (xl, xr) = v.sample_lr(self.sr, audio);
                    bl[i] += xl * g * pl;
                    br[i] += xr * g * pr;
                    if v.done {
                        break;
                    }
                }
            }
            self.voices.retain(|v| !v.done);
            // inserts (topological order so bus routing & parallel aux sends feed downstream inserts cleanly)
            let any_solo = s.project.mixer.iter().skip(1).any(|m| m.solo);
            let beat_samples = 60.0 / clamp_tempo(tempo) * self.sr;
            let order = mixer_process_order(&s.project.mixer);
            // inserts whose output keys another insert's compressor (each is processed before its targets)
            let mut sc_source = [false; MIXER_TRACKS];
            for (t, m) in s.project.mixer.iter().enumerate().take(MIXER_INSERTS + 1).skip(1) {
                if let Some(src) = valid_sidechain(t, m.comp_sidechain) {
                    sc_source[src] = true;
                }
            }
            let mut tmp_l = [0.0f32; CHUNK];
            let mut tmp_r = [0.0f32; CHUNK];
            for idx in order {
                let ins = &s.project.mixer[idx];
                // automation moves these values for this chunk; the insert itself is never copied
                let vol = auto_val(AutomationTarget::MixerVolume(idx)).unwrap_or(ins.volume);
                let base = LiveKnobs::of(ins);
                let live = LiveKnobs {
                    lowpass: auto_val(AutomationTarget::MixerCutoff(idx)).unwrap_or(base.lowpass),
                    delay: auto_val(AutomationTarget::MixerDelay(idx)).unwrap_or(base.delay),
                    reverb: auto_val(AutomationTarget::MixerReverb(idx)).unwrap_or(base.reverb),
                };
                let wants_fx = has_active_fx(ins) || ins.invert;
                if !active[idx] && !(wants_fx && self.fx[idx].is_some()) {
                    if sc_source[idx] {
                        self.sc_key[idx][..n].fill(0.0);
                    }
                    s.meters[idx][0] *= 0.9;
                    s.meters[idx][1] *= 0.9;
                    update_peak_hold(&mut s.peak_hold[idx], &mut self.peak_timer[idx], [0.0; 2]);
                    continue;
                }
                {
                    let [bl, br] = &mut self.bufs[idx];
                    if wants_fx {
                        let key = valid_sidechain(idx, ins.comp_sidechain).filter(|&src| sc_source[src]).map(|src| &self.sc_key[src][..n]);
                        let fx = self.fx[idx].get_or_insert_with(|| InsertFx::new(self.sr));
                        fx.process_insert(&mut bl[..n], &mut br[..n], ins, live, key, beat_samples, self.sr);
                    }
                }
                let g = fader_gain(vol);
                let (pl, pr) = pan_gains(ins.pan);
                let (pl, pr) = (pl * std::f32::consts::SQRT_2, pr * std::f32::consts::SQRT_2);
                let width = 1.0 + ins.stereo_sep.clamp(-1.0, 1.0);
                let dst = if ins.route_to <= MIXER_INSERTS && ins.route_to != idx { ins.route_to } else { 0 };
                let dst_solo = dst > 0 && s.project.mixer[dst].solo;
                let silenced = ins.mute || (any_solo && !ins.solo && !dst_solo);
                let mut pk = [0.0f32; 2];
                {
                    let [bl, br] = &self.bufs[idx];
                    for i in 0..n {
                        let (sl, sr_v) = if (width - 1.0).abs() > 0.001 {
                            let mid = (bl[i] + br[i]) * 0.5;
                            let side = (bl[i] - br[i]) * 0.5 * width;
                            (mid + side, mid - side)
                        } else {
                            (bl[i], br[i])
                        };
                        let l = sl * g * pl;
                        let r = sr_v * g * pr;
                        pk[0] = pk[0].max(l.abs());
                        pk[1] = pk[1].max(r.abs());
                        tmp_l[i] = l;
                        tmp_r[i] = r;
                    }
                }
                // The key is the track's output after its fader and pan, taken even while the track is
                // muted or silenced by a solo, so a muted trigger track can still duck others.
                if sc_source[idx] {
                    for (k, (l, r)) in self.sc_key[idx][..n].iter_mut().zip(tmp_l[..n].iter().zip(&tmp_r[..n])) {
                        *k = l.abs().max(r.abs());
                    }
                }
                if !silenced {
                    let [dl, dr] = &mut self.bufs[dst];
                    for i in 0..n {
                        dl[i] += tmp_l[i];
                        dr[i] += tmp_r[i];
                    }
                    active[dst] = true;
                    if let Some(sdst) = ins.send_to {
                        if sdst > 0 && sdst <= MIXER_INSERTS && sdst != idx && ins.send_amount > 0.001 {
                            let sg = ins.send_amount.clamp(0.0, 1.0);
                            let [sl, sr_b] = &mut self.bufs[sdst];
                            for i in 0..n {
                                sl[i] += tmp_l[i] * sg;
                                sr_b[i] += tmp_r[i] * sg;
                            }
                            active[sdst] = true;
                        }
                    }
                }
                let shown_pk = if silenced { [0.0; 2] } else { pk };
                let m = &mut s.meters[idx];
                m[0] = (m[0] * 0.92).max(shown_pk[0]);
                m[1] = (m[1] * 0.92).max(shown_pk[1]);
                update_peak_hold(&mut s.peak_hold[idx], &mut self.peak_timer[idx], shown_pk);
            }
            // master
            let mi = &s.project.mixer[0];
            let mi_vol = auto_val(AutomationTarget::MixerVolume(0)).unwrap_or(mi.volume);
            let mi_base = LiveKnobs::of(mi);
            let mi_live = LiveKnobs {
                lowpass: auto_val(AutomationTarget::MixerCutoff(0)).unwrap_or(mi_base.lowpass),
                delay: auto_val(AutomationTarget::MixerDelay(0)).unwrap_or(mi_base.delay),
                reverb: auto_val(AutomationTarget::MixerReverb(0)).unwrap_or(mi_base.reverb),
            };
            {
                let [ml, mr] = &mut self.bufs[0];
                let fx = self.fx[0].get_or_insert_with(|| InsertFx::new(self.sr));
                fx.process_insert(&mut ml[..n], &mut mr[..n], mi, mi_live, None, beat_samples, self.sr);
            }
            let master_vol = auto_val(AutomationTarget::MasterVolume).unwrap_or(s.project.master_volume);
            let g = fader_gain(mi_vol) * fader_gain(master_vol);
            let (pl, pr) = pan_gains(mi.pan);
            let (pl, pr) = (pl * std::f32::consts::SQRT_2, pr * std::f32::consts::SQRT_2);
            let m_width = 1.0 + mi.stereo_sep.clamp(-1.0, 1.0);
            let mut pk = [0.0f32; 2];
            for i in 0..n {
                let (ml_i, mr_i) = (self.bufs[0][0][i], self.bufs[0][1][i]);
                let (sl, sr_v) = if (m_width - 1.0).abs() > 0.001 {
                    let mid = (ml_i + mr_i) * 0.5;
                    let side = (ml_i - mr_i) * 0.5 * m_width;
                    (mid + side, mid - side)
                } else {
                    (ml_i, mr_i)
                };
                let mut l = sl * g * pl;
                let mut r = sr_v * g * pr;
                if mi.mute {
                    l = 0.0;
                    r = 0.0;
                }
                let mc = self.metro.sample(self.sr);
                l = (l + mc).clamp(-1.0, 1.0);
                r = (r + mc).clamp(-1.0, 1.0);
                pk[0] = pk[0].max(l.abs());
                pk[1] = pk[1].max(r.abs());
                let o = (done + i) * out_ch;
                out[o] = l;
                if out_ch > 1 {
                    out[o + 1] = r;
                    for c in 2..out_ch {
                        out[o + c] = 0.0;
                    }
                }
                let sp = s.scope_pos;
                s.scope[sp] = (l + r) * 0.5;
                s.scope_pos = (sp + 1) % s.scope.len();
            }
            let m = &mut s.meters[0];
            m[0] = (m[0] * 0.92).max(pk[0]);
            m[1] = (m[1] * 0.92).max(pk[1]);
            update_peak_hold(&mut s.peak_hold[0], &mut self.peak_timer[0], pk);
            done += n;
        }
        s.voices = self.voices.len();
        let budget = frames as f32 / self.sr;
        let used = t_start.elapsed().as_secs_f32();
        s.load = s.load * 0.9 + 0.1 * (used / budget).min(1.0);
    }
}

/// Peak-hold ballistics: hold fresh peaks for ~0.55 s then fall smoothly.
fn update_peak_hold(hold: &mut [f32; 2], timer: &mut [u16; 2], pk: [f32; 2]) {
    for ch in 0..2 {
        if pk[ch] >= hold[ch] {
            hold[ch] = pk[ch];
            timer[ch] = 380; // ~0.55 s at 44.1 kHz / 64-sample chunks
        } else if timer[ch] > 0 {
            timer[ch] -= 1;
        } else {
            hold[ch] *= 0.992;
            if hold[ch] < 1e-4 {
                hold[ch] = 0.0;
            }
        }
    }
}

/// The sidechain source of insert `target`, if it is one the mixer can use: another insert 1..=MIXER_INSERTS.
fn valid_sidechain(target: usize, src: Option<usize>) -> Option<usize> {
    src.filter(|&s| (1..=MIXER_INSERTS).contains(&target) && (1..=MIXER_INSERTS).contains(&s) && s != target)
}

/// Topological order of inserts 1..=MIXER_INSERTS so buses, aux sends and sidechain targets run after
/// their sources.
fn mixer_process_order(mixer: &[Insert]) -> [usize; MIXER_INSERTS] {
    let mut indeg = [0u16; MIXER_INSERTS + 1];
    // sidechain links as linked lists on the stack: the first target keyed by each source, then the next
    let mut sc_head = [0usize; MIXER_INSERTS + 1];
    let mut sc_next = [0usize; MIXER_INSERTS + 1];
    for (t, ins) in mixer.iter().enumerate().take(MIXER_INSERTS + 1).skip(1) {
        if let Some(src) = valid_sidechain(t, ins.comp_sidechain) {
            indeg[t] += 1;
            sc_next[t] = sc_head[src];
            sc_head[src] = t;
        }
    }
    for (idx, ins) in mixer.iter().enumerate().take(MIXER_INSERTS + 1).skip(1) {
        if ins.route_to > 0 && ins.route_to <= MIXER_INSERTS && ins.route_to != idx {
            indeg[ins.route_to] += 1;
        }
        if let Some(s) = ins.send_to {
            if s > 0 && s <= MIXER_INSERTS && s != idx && s != ins.route_to {
                indeg[s] += 1;
            }
        }
    }
    let mut order = [0usize; MIXER_INSERTS];
    let mut queued = [false; MIXER_INSERTS + 1];
    let mut head = 0usize;
    let mut tail = 0usize;
    for i in 1..=MIXER_INSERTS {
        if indeg[i] == 0 {
            order[tail] = i;
            tail += 1;
            queued[i] = true;
        }
    }
    while head < tail {
        let u = order[head];
        head += 1;
        let ins = &mixer[u];
        // a send to the route's own target is one edge, as counted above
        let send = ins.send_to.filter(|&s| s != ins.route_to);
        for dst in [Some(ins.route_to), send].into_iter().flatten() {
            if dst > 0 && dst <= MIXER_INSERTS && dst != u && !queued[dst] {
                indeg[dst] = indeg[dst].saturating_sub(1);
                if indeg[dst] == 0 {
                    order[tail] = dst;
                    tail += 1;
                    queued[dst] = true;
                }
            }
        }
        let mut t = sc_head[u];
        while t != 0 {
            if !queued[t] {
                indeg[t] = indeg[t].saturating_sub(1);
                if indeg[t] == 0 {
                    order[tail] = t;
                    tail += 1;
                    queued[t] = true;
                }
            }
            t = sc_next[t];
        }
    }
    // Any remaining nodes (in case of a send cycle) are appended deterministically.
    for (i, &q) in queued.iter().enumerate().take(MIXER_INSERTS + 1).skip(1) {
        if !q && tail < MIXER_INSERTS {
            order[tail] = i;
            tail += 1;
        }
    }
    order
}

/// True when the insert has at least one enabled effect slot with non-zero mix.
pub fn has_active_fx(ins: &Insert) -> bool {
    ins.slots.iter().enumerate().any(|(i, s)| s.is_some() && ins.slot_enabled.get(i).copied().unwrap_or(true) && ins.slot_mix.get(i).copied().unwrap_or(1.0) > 0.0001)
}

/// An effect only works while its slot is loaded and enabled on the insert.
#[cfg(test)]
pub fn effective_fx(ins: &Insert) -> (f32, f32, f32) {
    let has = |k: FxKind| ins.fx_mix(k).is_some();
    (if has(FxKind::Filter) { ins.lowpass } else { 1.0 }, if has(FxKind::Delay) { ins.delay } else { 0.0 }, if has(FxKind::Reverb) { ins.reverb } else { 0.0 })
}

/// What the UI thread sends to the audio side, applied in order.
pub enum ToAudio {
    /// The edited project. The audio side swaps it in and hands the old one back.
    Project(Box<Project>),
    Transport {
        playing: bool,
        song_mode: bool,
        current_pattern: usize,
    },
    /// Move the playhead. `seq` is echoed in the status once applied.
    Seek {
        ticks: f64,
        seq: u64,
    },
    Cmd(Cmd),
}

/// Messages the UI can have queued for the audio side.
pub const LINK_CAPACITY: usize = 256;
/// Old projects the audio side can have handed back and not yet freed.
pub const RETIRED_CAPACITY: usize = 64;
/// With this many messages waiting, new note starts are dropped (the audio side is not running).
const BACKLOG_NOTE_LIMIT: usize = 1024;

/// What the audio side publishes after every callback. Plain atomics: no lock, no failure mode.
pub struct Status {
    pos_ticks: AtomicU64,
    counting_in: AtomicBool,
    load: AtomicU32,
    voices: AtomicUsize,
    meters: Vec<[AtomicU32; 2]>,
    peak_hold: Vec<[AtomicU32; 2]>,
    scope: Vec<AtomicU32>,
    scope_pos: AtomicUsize,
    seek_seq: AtomicU64,
    late_frees: AtomicU32,
    dropped_cmds: AtomicU32,
}

fn atomic_pairs(n: usize) -> Vec<[AtomicU32; 2]> {
    (0..n).map(|_| [AtomicU32::new(0), AtomicU32::new(0)]).collect()
}

impl Status {
    fn new(s: &Shared) -> Self {
        Self {
            pos_ticks: AtomicU64::new(0),
            counting_in: AtomicBool::new(false),
            load: AtomicU32::new(0),
            voices: AtomicUsize::new(0),
            meters: atomic_pairs(s.meters.len()),
            peak_hold: atomic_pairs(s.peak_hold.len()),
            scope: (0..s.scope.len()).map(|_| AtomicU32::new(0)).collect(),
            scope_pos: AtomicUsize::new(0),
            seek_seq: AtomicU64::new(0),
            late_frees: AtomicU32::new(0),
            dropped_cmds: AtomicU32::new(0),
        }
    }

    /// Copies what the UI shows out of the engine state. Called by the audio side after every
    /// callback: relaxed stores only.
    fn publish(&self, s: &Shared, seek_seq: u64) {
        let r = Ordering::Relaxed;
        self.pos_ticks.store(s.pos_ticks.to_bits(), r);
        self.counting_in.store(s.counting_in, r);
        self.load.store(s.load.to_bits(), r);
        self.voices.store(s.voices, r);
        for (dst, src) in self.meters.iter().zip(&s.meters) {
            dst[0].store(src[0].to_bits(), r);
            dst[1].store(src[1].to_bits(), r);
        }
        for (dst, src) in self.peak_hold.iter().zip(&s.peak_hold) {
            dst[0].store(src[0].to_bits(), r);
            dst[1].store(src[1].to_bits(), r);
        }
        for (dst, src) in self.scope.iter().zip(&s.scope) {
            dst.store(src.to_bits(), r);
        }
        self.scope_pos.store(s.scope_pos, r);
        // last, and with Release: whoever reads this echo then reads the playhead stored above
        self.seek_seq.store(seek_seq, Ordering::Release);
    }

    pub fn pos_ticks(&self) -> f64 {
        f64::from_bits(self.pos_ticks.load(Ordering::Relaxed))
    }

    pub fn counting_in(&self) -> bool {
        self.counting_in.load(Ordering::Relaxed)
    }

    pub fn load(&self) -> f32 {
        f32::from_bits(self.load.load(Ordering::Relaxed))
    }

    pub fn voices(&self) -> usize {
        self.voices.load(Ordering::Relaxed)
    }

    pub fn read_meters(&self, out: &mut Vec<[f32; 2]>) {
        out.clear();
        out.extend(self.meters.iter().map(|m| [f32::from_bits(m[0].load(Ordering::Relaxed)), f32::from_bits(m[1].load(Ordering::Relaxed))]));
    }

    pub fn read_peak_hold(&self, out: &mut Vec<[f32; 2]>) {
        out.clear();
        out.extend(self.peak_hold.iter().map(|m| [f32::from_bits(m[0].load(Ordering::Relaxed)), f32::from_bits(m[1].load(Ordering::Relaxed))]));
    }

    /// The scope samples with the newest last. `out` must be as long as the scope.
    pub fn read_scope(&self, out: &mut [f32]) {
        let n = self.scope.len();
        let pos = self.scope_pos.load(Ordering::Relaxed);
        for (i, o) in out.iter_mut().enumerate().take(n) {
            *o = f32::from_bits(self.scope[(pos + i) % n].load(Ordering::Relaxed));
        }
    }

    /// Projects the audio side had to free itself because the hand-back queue was full.
    #[allow(dead_code)] // read by the tests
    pub fn late_frees(&self) -> u32 {
        self.late_frees.load(Ordering::Relaxed)
    }

    /// Commands the audio side dropped because its queue was full.
    #[allow(dead_code)] // read by the tests
    pub fn dropped_cmds(&self) -> u32 {
        self.dropped_cmds.load(Ordering::Relaxed)
    }

    fn seek_seq(&self) -> u64 {
        self.seek_seq.load(Ordering::Acquire)
    }
}

/// The UI thread's end of the link to the audio callback.
pub struct AudioLink {
    tx: Producer<ToAudio>,
    backlog: VecDeque<ToAudio>,
    retired: Consumer<Box<Project>>,
    status: Arc<Status>,
    seek_seq: u64,
}

/// The audio thread's end. Owns the engine's `Shared` outright: nobody else can reach it.
pub struct AudioSide {
    rx: Consumer<ToAudio>,
    retired: Producer<Box<Project>>,
    status: Arc<Status>,
    shared: Shared,
    seek_seq: u64,
}

/// A connected pair: the UI's link and the audio side that starts with `project`.
pub fn audio_link(project: Project) -> (AudioLink, AudioSide) {
    let (tx, rx) = RingBuffer::new(LINK_CAPACITY);
    let (retired_tx, retired_rx) = RingBuffer::new(RETIRED_CAPACITY);
    let mut shared = Shared::new(project);
    // reserved here so that queueing a command on the audio side never allocates
    shared.cmds.reserve_exact(LINK_CAPACITY);
    let status = Arc::new(Status::new(&shared));
    (AudioLink { tx, backlog: VecDeque::new(), retired: retired_rx, status: status.clone(), seek_seq: 0 }, AudioSide { rx, retired: retired_tx, status, shared, seek_seq: 0 })
}

impl AudioSide {
    /// Applies what the UI sent, at most `LINK_CAPACITY` messages per call. No lock, no allocation,
    /// and no freeing: an old project goes back to the UI.
    pub fn take_messages(&mut self) {
        for _ in 0..LINK_CAPACITY {
            let Ok(m) = self.rx.pop() else { break };
            match m {
                ToAudio::Project(mut b) => {
                    std::mem::swap(&mut self.shared.project, &mut *b);
                    if let Err(PushError::Full(b)) = self.retired.push(b) {
                        self.status.late_frees.fetch_add(1, Ordering::Relaxed);
                        drop(b);
                    }
                }
                ToAudio::Transport { playing, song_mode, current_pattern } => {
                    self.shared.playing = playing;
                    self.shared.song_mode = song_mode;
                    self.shared.current_pattern = current_pattern;
                }
                ToAudio::Seek { ticks, seq } => {
                    self.shared.pos_ticks = ticks.max(0.0);
                    self.seek_seq = seq;
                }
                ToAudio::Cmd(c) => {
                    if self.shared.cmds.len() < self.shared.cmds.capacity() {
                        self.shared.cmds.push(c);
                    } else {
                        self.status.dropped_cmds.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    /// One audio callback: take the messages, render, publish the status.
    pub fn process(&mut self, engine: &mut Engine, out: &mut [f32], ch: usize) {
        self.take_messages();
        engine.render(&mut self.shared, out, ch);
        self.status.publish(&self.shared, self.seek_seq);
    }
}

impl AudioLink {
    /// Queues a message for the audio side. While the queue is full (or older messages wait), it goes
    /// to a backlog that stays small: a newer project, transport or seek replaces an older one, and
    /// past `BACKLOG_NOTE_LIMIT` messages new notes are dropped (note-offs and panics never are).
    pub fn send(&mut self, m: ToAudio) {
        if !self.backlog.is_empty() {
            self.park(m);
        } else if let Err(PushError::Full(m)) = self.tx.push(m) {
            self.park(m);
        }
    }

    fn park(&mut self, m: ToAudio) {
        match &m {
            ToAudio::Project(_) => self.backlog.retain(|b| !matches!(b, ToAudio::Project(_))),
            ToAudio::Transport { .. } => self.backlog.retain(|b| !matches!(b, ToAudio::Transport { .. })),
            ToAudio::Seek { .. } => self.backlog.retain(|b| !matches!(b, ToAudio::Seek { .. })),
            ToAudio::Cmd(Cmd::NoteOn { .. } | Cmd::Preview { .. } | Cmd::Audition { .. }) if self.backlog.len() >= BACKLOG_NOTE_LIMIT => return,
            ToAudio::Cmd(_) => {}
        }
        self.backlog.push_back(m);
    }

    /// Moves waiting messages to the queue, oldest first, until it is full.
    pub fn flush(&mut self) {
        while let Some(m) = self.backlog.pop_front() {
            if let Err(PushError::Full(m)) = self.tx.push(m) {
                self.backlog.push_front(m);
                break;
            }
        }
    }

    /// Moves the playhead; `seek_pending` is true until the audio side has applied it.
    pub fn seek(&mut self, ticks: f64) {
        self.seek_seq += 1;
        let seq = self.seek_seq;
        self.send(ToAudio::Seek { ticks, seq });
    }

    pub fn seek_pending(&self) -> bool {
        self.status.seek_seq() != self.seek_seq
    }

    /// Frees the projects the audio side handed back. Returns how many.
    pub fn collect(&mut self) -> usize {
        let mut n = 0;
        while let Ok(old) = self.retired.pop() {
            drop(old);
            n += 1;
        }
        n
    }

    pub fn status(&self) -> &Status {
        &self.status
    }
}

/// Keeps the audio stream alive, and what the app shows about the device.
pub struct AudioOut {
    _stream: Option<cpal::Stream>,
    /// An output device is playing.
    pub ok: bool,
    pub device_name: String,
}

impl AudioOut {
    /// Start (or restart) the output. Browsers keep audio suspended until the page is clicked,
    /// so the app calls this again when playback starts.
    pub fn resume(&self) {
        use cpal::traits::StreamTrait;
        if let Some(s) = &self._stream {
            let _ = s.play();
        }
    }
}

/// Starts the audio output (a device, or a silent real-time thread when there is none) with
/// `project`, and returns it with the UI's end of the link to it.
pub fn start_audio(project: &Project, want_device: bool) -> (AudioOut, AudioLink) {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    if want_device {
        let host = cpal::default_host();
        if let Some(dev) = host.default_output_device() {
            if let Ok(cfg) = dev.default_output_config() {
                let sr = cfg.sample_rate().0 as f32;
                let ch = cfg.channels() as usize;
                let name = dev.name().unwrap_or_else(|_| "Output".into());
                if cfg.sample_format() == cpal::SampleFormat::F32 {
                    let mut engine = Engine::new(sr);
                    let (link, mut side) = audio_link(project.clone());
                    side.shared.sample_rate = sr;
                    let config: cpal::StreamConfig = cfg.into();
                    let stream = dev.build_output_stream(&config, move |data: &mut [f32], _| side.process(&mut engine, data, ch), |e| eprintln!("audio error: {e}"), None);
                    if let Ok(stream) = stream {
                        if stream.play().is_ok() {
                            return (AudioOut { _stream: Some(stream), ok: true, device_name: name }, link);
                        }
                    }
                }
            }
        }
    }
    // No device: keep the engine running in real time so the app still works (silently).
    let (link, side) = audio_link(project.clone());
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let mut side = side;
        let sr = SAMPLE_RATE as f32;
        side.shared.sample_rate = sr;
        let mut engine = Engine::new(sr);
        let mut buf = vec![0.0f32; 441 * 2];
        loop {
            side.process(&mut engine, &mut buf, 2);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    });
    #[cfg(target_arch = "wasm32")]
    drop(side);
    (AudioOut { _stream: None, ok: false, device_name: String::new() }, link)
}

/// Render the whole song (song mode, from the start) to a 16-bit stereo WAV.
#[derive(Debug)]
pub struct ExportInfo {
    pub seconds: f32,
    /// The song's tempo measured back from the rendered audio (clip-tempo rule).
    pub measured_bpm: Option<f32>,
}

pub struct RenderedSong {
    /// Interleaved stereo samples in -1..1.
    pub pcm: Vec<f32>,
    pub play_frames: usize,
    /// With tempo automation: (frame, playhead tick) at the start of every rendered block while the
    /// song plays, ending with the song's end. Empty when the tempo is fixed.
    marks: Vec<(usize, f64)>,
    /// Ticks per second of the fixed tempo.
    tps: f64,
    rate: u32,
}

impl RenderedSong {
    /// The frame at which song position `ticks` sounds.
    pub fn frame_at(&self, ticks: u32) -> usize {
        let t = f64::from(ticks);
        if self.marks.is_empty() {
            return (t / self.tps * f64::from(self.rate)).round() as usize;
        }
        let i = self.marks.partition_point(|m| m.1 < t);
        match (i.checked_sub(1).and_then(|j| self.marks.get(j)), self.marks.get(i)) {
            (Some(&(f0, t0)), Some(&(f1, t1))) => f0 + ((t - t0) / (t1 - t0).max(1e-9) * (f1 - f0) as f64).round() as usize,
            (None, Some(&(f, _))) => f,
            _ => self.play_frames,
        }
    }
}

/// Sample rates a WAV export can use.
pub const EXPORT_RATES: [u32; 2] = [44100, 48000];
/// Bit depths a WAV export can use.
pub const EXPORT_BITS: [u16; 2] = [16, 24];

/// What an export renders and how the file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportOptions {
    /// The ticks to render, from (inclusive) to (exclusive). `None` renders the whole song.
    /// An end past the song's last bar is cut at the song's end.
    pub range: Option<(u32, u32)>,
    /// One of [`EXPORT_RATES`].
    pub sample_rate: u32,
    /// One of [`EXPORT_BITS`].
    pub bits: u16,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { range: None, sample_rate: SAMPLE_RATE, bits: 16 }
    }
}

/// Render the song once from tick 0, plus a 2-second tail, at the export's default rate.
#[cfg(test)]
pub fn render_song(project: &Project) -> RenderedSong {
    render_song_at(project, SAMPLE_RATE)
}

/// Render the song once from tick 0, plus a 2-second tail, at `rate` Hz.
fn render_song_at(project: &Project, rate: u32) -> RenderedSong {
    let sr = rate as f32;
    // the export is the song alone: no click and no count-in
    let mut live_free = project.clone();
    live_free.set_transport((false, 0));
    let mut s = Shared::new(live_free);
    s.sample_rate = sr;
    s.song_mode = true;
    s.playing = true;
    s.loop_playback = false;
    let song_ticks = s.loop_len() as f64;
    let tps = ticks_per_second(project.tempo);
    let mut engine = Engine::new(sr);
    if project.has_tempo_automation() {
        // The tempo moves, so the song's length is found by playing it: render in chunk-sized
        // blocks, note where the playhead is at each, and stop 2 seconds after the song ends.
        let block = CHUNK;
        let mut buf = vec![0.0f32; block * 2];
        let longest = (song_ticks / ticks_per_second(TEMPO_MIN) * sr as f64) as usize + block;
        let mut pcm: Vec<f32> = Vec::new();
        let mut marks = Vec::new();
        let mut rendered = 0;
        while s.playing && rendered < longest {
            marks.push((rendered, s.pos_ticks));
            engine.render(&mut s, &mut buf, 2);
            pcm.extend_from_slice(&buf);
            rendered += block;
        }
        let play_frames = rendered;
        marks.push((play_frames, song_ticks));
        let total = play_frames + 2 * rate as usize;
        while rendered < total {
            engine.render(&mut s, &mut buf, 2);
            pcm.extend_from_slice(&buf);
            rendered += block;
        }
        pcm.truncate(total * 2);
        return RenderedSong { pcm, play_frames, marks, tps, rate };
    }
    let secs = song_ticks / tps + 2.0;
    let total = (secs * sr as f64) as usize;
    let play_frames = (song_ticks / tps * sr as f64) as usize;
    let mut pcm: Vec<f32> = Vec::with_capacity(total * 2 + 1024);
    let mut buf = vec![0.0f32; 512 * 2];
    let mut rendered = 0;
    while rendered < total {
        engine.render(&mut s, &mut buf, 2);
        pcm.extend_from_slice(&buf);
        rendered += 512;
    }
    pcm.truncate(total * 2);
    RenderedSong { pcm, play_frames, marks: Vec::new(), tps, rate }
}

/// Render the song, or the range in `opts`, to a stereo WAV file. A range keeps everything the
/// song sounds inside it (notes that started earlier and their tails included), and adds the same
/// 2-second tail as a whole-song export.
pub fn export_wav_with(project: &Project, path: &std::path::Path, opts: &ExportOptions) -> std::io::Result<ExportInfo> {
    let invalid = |msg: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, msg.to_string());
    if !EXPORT_RATES.contains(&opts.sample_rate) {
        return Err(invalid("the sample rate must be 44100 or 48000"));
    }
    if !EXPORT_BITS.contains(&opts.bits) {
        return Err(invalid("the bit depth must be 16 or 24"));
    }
    let song_end = project.song_length_ticks();
    let (from, to) = match opts.range {
        None => (0, song_end),
        Some((a, b)) => (a, b.min(song_end)),
    };
    if from >= to {
        return Err(invalid("the range is empty or starts after the song ends"));
    }
    let tps = ticks_per_second(project.tempo);
    let rate = opts.sample_rate;
    // The render is the whole song from tick 0, so a range is a slice of it: the sound that
    // already runs when the range starts is in the file too.
    let rendered = render_song_at(project, rate);
    let frame_at = |ticks: u32| rendered.frame_at(ticks);
    let (start, end) = match opts.range {
        None => (0, rendered.pcm.len() / 2),
        // the range ends where the song stops playing, then the tail
        Some(_) => (frame_at(from), (frame_at(to).min(rendered.play_frames) + 2 * rate as usize).min(rendered.pcm.len() / 2)),
    };
    write_wav(path, &rendered.pcm[start * 2..end * 2], rate, opts.bits)?;
    let play_frames = frame_at(to) - frame_at(from);
    let beats = (to - from) as f64 / PPQ as f64;
    let measured_bpm = measure_tempo(beats, play_frames as u64, rate);
    let seconds = if project.has_tempo_automation() { play_frames as f64 / f64::from(rate) + 2.0 } else { (to - from) as f64 / tps + 2.0 };
    Ok(ExportInfo { seconds: seconds as f32, measured_bpm })
}

/// Write interleaved stereo samples (in -1..1) as a PCM WAV file: 16-bit or 24-bit, little-endian,
/// with the 16-byte `fmt ` chunk of the RIFF/WAVE format (format tag 1 = PCM).
fn write_wav(path: &std::path::Path, samples: &[f32], sample_rate: u32, bits: u16) -> std::io::Result<()> {
    use std::io::Write;
    let bytes_per_sample = u32::from(bits / 8);
    let block_align = 2 * bytes_per_sample; // one stereo frame
    let data_len = u32::try_from(samples.len() as u64 * u64::from(bytes_per_sample))
        .ok()
        .filter(|n| *n <= u32::MAX - 36)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "the song is too long for a WAV file"))?;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&(sample_rate * block_align).to_le_bytes())?;
    f.write_all(&(block_align as u16).to_le_bytes())?;
    f.write_all(&bits.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for x in samples {
        let x = x.clamp(-1.0, 1.0);
        if bits == 24 {
            // the low three bytes of the two's-complement value
            let v = (x * 8_388_607.0) as i32;
            f.write_all(&v.to_le_bytes()[..3])?;
        } else {
            f.write_all(&((x * 32767.0) as i16).to_le_bytes())?;
        }
    }
    f.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAT: usize = 2;
    const BAR_FRAMES: usize = 75600;

    fn project_with_clip(bars: f64) -> Project {
        let mut p = Project::empty();
        p.clips.push(Clip { track: 0, pattern: 0, start: 0, len: (bars * BAR_TICKS as f64) as u32, offset: 0, muted: false });
        p
    }

    fn hat_project(step: usize) -> Project {
        let mut p = project_with_clip(1.0);
        p.patterns[0].data[HAT].steps[step] = 1.0;
        p
    }

    fn onset(song: &RenderedSong, from: usize) -> Option<usize> {
        (from..song.pcm.len() / 2).find(|i| song.pcm[i * 2] != 0.0)
    }

    fn is_silent(song: &RenderedSong) -> bool {
        song.pcm.iter().all(|v| *v == 0.0)
    }

    fn assert_near(actual: Option<usize>, expected: usize) {
        let a = actual.expect("no onset");
        assert!(a.abs_diff(expected) <= 64, "onset {a}, expected {expected}");
    }

    #[test]
    fn empty_arrangement_is_digital_silence() {
        assert!(is_silent(&render_song(&project_with_clip(1.0))));
    }

    #[test]
    fn step_lands_on_the_grid() {
        let song = render_song(&hat_project(8));
        assert_near(onset(&song, 0), BAR_FRAMES / 2);
    }

    #[test]
    fn swing_delays_odd_steps() {
        let mut p = hat_project(1);
        assert_near(onset(&render_song(&p), 0), 4725);
        p.swing = 1.0;
        assert_near(onset(&render_song(&p), 0), 7087);
    }

    #[test]
    fn step_shift_delays_only_that_step() {
        let p = hat_project(4);
        let plain = onset(&render_song(&p), 0).expect("the unshifted hat plays");
        assert_near(Some(plain), 4 * 4725);
        let mut shifted = hat_project(4);
        shifted.patterns[0].data[HAT].set(StepParam::Shift, 4, 0.5);
        let late = onset(&render_song(&shifted), 0).expect("the shifted hat plays");
        assert!(late > plain + 2000, "shifted onset {late} should be about half a step after {plain}");
        assert_near(Some(late), 4 * 4725 + 2362);
    }

    #[test]
    fn a_shifted_last_step_still_plays_inside_its_pattern() {
        let mut p = hat_project(15);
        p.swing = 1.0;
        p.patterns[0].data[HAT].set(StepParam::Shift, 15, STEP_SHIFT_MAX);
        let hit = onset(&render_song(&p), 0).expect("the last step plays");
        assert!(hit < BAR_FRAMES, "onset {hit} past the end of the one-bar clip");
    }

    #[test]
    fn step_pan_and_pitch_change_the_sound() {
        let mut left = hat_project(0);
        left.patterns[0].data[HAT].set(StepParam::Pan, 0, -1.0);
        let song = render_song(&left);
        let (l, r) = song.pcm.chunks(2).fold((0.0f32, 0.0f32), |(l, r), f| (l.max(f[0].abs()), r.max(f[1].abs())));
        assert!(l > 0.01 && r < l * 0.01, "a step panned hard left: left peak {l}, right peak {r}");
        let mut kick = project_with_clip(1.0);
        kick.patterns[0].data[0].steps[0] = 1.0;
        let mut up = kick.clone();
        up.patterns[0].data[0].set(StepParam::Pitch, 0, 12.0);
        assert_ne!(render_song(&up).pcm, render_song(&kick).pcm, "a kick an octave up sounds different");
    }

    #[test]
    fn mutes_and_solo_silence_the_right_things() {
        let mut p = hat_project(0);
        p.channels[HAT].mute = true;
        assert!(is_silent(&render_song(&p)));
        let mut p = hat_project(0);
        p.mixer[p.channels[HAT].insert].mute = true;
        assert!(is_silent(&render_song(&p)));
        let mut p = hat_project(0);
        p.mixer[1].solo = true;
        assert!(is_silent(&render_song(&p)));
        let mut p = hat_project(0);
        p.mixer[0].mute = true;
        assert!(is_silent(&render_song(&p)));
        assert!(!is_silent(&render_song(&hat_project(0))));
    }

    #[test]
    fn b4_nothing_retriggers_after_the_song_ends() {
        let mut p = project_with_clip(1.0);
        p.patterns[0].data[0].steps[0] = 1.0;
        let song = render_song(&p);
        assert_eq!(song.play_frames, BAR_FRAMES);
        let tail = &song.pcm[song.play_frames * 2..(song.play_frames + 22050) * 2];
        let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 1e-3, "tail peak {peak}");
    }

    #[test]
    fn b4_exported_wav_has_no_ghost_hit_in_the_tail() {
        let mut p = project_with_clip(1.0);
        p.patterns[0].data[0].steps[0] = 1.0;
        let path = std::env::temp_dir().join(format!("beatcraft-test-{}-ghost.wav", std::process::id()));
        export_wav_with(&p, &path, &ExportOptions::default()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let pcm: Vec<i16> = bytes[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let tail_peak = pcm[BAR_FRAMES * 2..(BAR_FRAMES + 22050) * 2].iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!(tail_peak < 33, "tail peak {tail_peak}");
    }

    fn temp_wav(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("beatcraft-test-{}-{name}", std::process::id()))
    }

    /// Writes `p` with `opts` and returns the file's bytes (the file is removed).
    fn export_bytes(p: &Project, opts: &ExportOptions, name: &str) -> Vec<u8> {
        let path = temp_wav(name);
        export_wav_with(p, &path, opts).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        bytes
    }

    #[test]
    fn wav_24bit_48k_header_fields() {
        let mut p = project_with_clip(2.0);
        p.patterns[0].data[0].steps[0] = 1.0;
        let opts = ExportOptions { range: None, sample_rate: 48000, bits: 24 };
        let b = export_bytes(&p, &opts, "24bit.wav");
        let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
        let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(u32_at(4) as usize, b.len() - 8, "RIFF size");
        assert_eq!(&b[8..16], b"WAVEfmt ");
        assert_eq!(u32_at(16), 16, "fmt chunk size");
        // format tag 1 (PCM), 2 channels, 48000 Hz, byte rate 48000 * 6, block align 6, 24 bits
        assert_eq!((u16_at(20), u16_at(22), u32_at(24), u32_at(28), u16_at(32), u16_at(34)), (1, 2, 48000, 288_000, 6, 24));
        assert_eq!(&b[36..40], b"data");
        let data = u32_at(40) as usize;
        assert_eq!(data, b.len() - 44, "data size");
        assert_eq!(data % 6, 0, "whole stereo 24-bit frames");
        // two bars at 140 BPM is 3.4286 s, plus the 2 s tail, at 48000 frames per second
        assert!((data / 6).abs_diff(260_571) <= 2, "frames {}", data / 6);
    }

    #[test]
    fn wav_24bit_matches_16bit_render_to_the_coarser_step() {
        let mut p = project_with_clip(1.0);
        p.patterns[0].data[0].steps[0] = 1.0;
        let b16 = export_bytes(&p, &ExportOptions::default(), "24bit-cmp16.wav");
        let b24 = export_bytes(&p, &ExportOptions { range: None, sample_rate: 44100, bits: 24 }, "24bit-cmp24.wav");
        assert_eq!(b24.len() - 44, (b16.len() - 44) / 2 * 3, "3 bytes per sample instead of 2");
        let s16 = b16[44..].chunks(2).map(|c| i32::from(i16::from_le_bytes([c[0], c[1]])));
        let s24 = b24[44..].chunks(3).map(|c| i32::from_le_bytes([c[0], c[1], c[2], if c[2] & 0x80 != 0 { 0xff } else { 0 }]));
        let mut peak = 0;
        for (a, b) in s16.zip(s24) {
            // the 24-bit value is the 16-bit one with 8 more bits, up to the rounding of each step
            assert!(((b >> 8) - a).abs() <= 2, "16-bit {a}, 24-bit {b}");
            peak = peak.max(b.abs());
        }
        assert!(peak > 1_000_000, "the render is not silent: peak {peak}");
    }

    #[test]
    fn range_export_has_the_range_length_plus_the_tail() {
        let p = project_with_clip(4.0);
        let whole = export_bytes(&p, &ExportOptions::default(), "range-whole.wav");
        let opts = ExportOptions { range: Some((BAR_TICKS, 3 * BAR_TICKS)), sample_rate: 44100, bits: 16 };
        let range = export_bytes(&p, &opts, "range-bars-1-3.wav");
        let data = u32::from_le_bytes([range[40], range[41], range[42], range[43]]) as usize;
        // two bars (151200 frames) and the 2-second tail (88200 frames), 4 bytes per 16-bit stereo frame
        assert_eq!(data, (2 * BAR_FRAMES + 88_200) * 4);
        assert_eq!(range.len() - 44, data);
        // the range is the same sound as the whole song from bar 1 on
        assert_eq!(&range[44..], &whole[44 + BAR_FRAMES * 4..44 + (3 * BAR_FRAMES) * 4 + 88_200 * 4]);
    }

    #[test]
    fn range_past_the_song_end_is_cut_at_the_end() {
        let p = project_with_clip(2.0);
        let opts = ExportOptions { range: Some((BAR_TICKS, 10 * BAR_TICKS)), sample_rate: 44100, bits: 16 };
        let b = export_bytes(&p, &opts, "range-past-end.wav");
        assert_eq!(b.len() - 44, (BAR_FRAMES + 88_200) * 4);
    }

    #[test]
    fn export_refuses_bad_options() {
        let p = project_with_clip(1.0);
        let path = temp_wav("refused.wav");
        let bad_rate = ExportOptions { sample_rate: 22050, ..ExportOptions::default() };
        let bad_bits = ExportOptions { bits: 32, ..ExportOptions::default() };
        let after_end = ExportOptions { range: Some((2 * BAR_TICKS, 3 * BAR_TICKS)), ..ExportOptions::default() };
        for opts in [bad_rate, bad_bits, after_end] {
            let e = export_wav_with(&p, &path, &opts).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{opts:?}");
        }
        assert!(!path.exists(), "a refused export writes no file");
    }

    #[test]
    fn clips_loop_their_pattern_and_cut_at_their_end() {
        let mut p = project_with_clip(2.0);
        p.patterns[0].data[HAT].steps[0] = 1.0;
        let song = render_song(&p);
        assert_near(onset(&song, 0), 0);
        assert_near(onset(&song, 70000), BAR_FRAMES);

        let mut p = project_with_clip(0.25);
        p.patterns[0].data[HAT].steps[8] = 1.0;
        assert!(is_silent(&render_song(&p)));
    }

    #[test]
    fn demo_renders_deterministically_within_range() {
        let a = render_song(&Project::demo());
        let b = render_song(&Project::demo());
        assert!(a.pcm == b.pcm);
        assert!(a.pcm.iter().all(|v| (-1.0..=1.0).contains(v)));
        assert!(a.pcm.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.05);
    }

    #[test]
    fn effects_only_work_when_their_slot_is_loaded() {
        let mut ins = Insert::new(1);
        ins.lowpass = 0.3;
        ins.delay = 0.5;
        ins.reverb = 0.4;
        assert_eq!(effective_fx(&ins), (1.0, 0.0, 0.0));
        ins.slots[0] = Some(FxKind::Filter);
        assert_eq!(effective_fx(&ins), (0.3, 0.0, 0.0));
        ins.slots[1] = Some(FxKind::Delay);
        ins.slots[2] = Some(FxKind::Reverb);
        assert_eq!(effective_fx(&ins), (0.3, 0.5, 0.4));
    }

    #[test]
    fn pattern_mode_loops() {
        let mut p = Project::empty();
        p.patterns[0].data[HAT].steps[0] = 1.0;
        let mut s = Shared::new(p);
        s.playing = true;
        let mut engine = Engine::new(SAMPLE_RATE as f32);
        let mut out = vec![0.0f32; BAR_FRAMES * 2 * 2];
        engine.render(&mut s, &mut out, 2);
        assert!(out[0..200].iter().any(|v| *v != 0.0));
        let second = (70000..BAR_FRAMES * 2).find(|i| out[i * 2] != 0.0);
        assert_near(second, BAR_FRAMES);
    }

    #[test]
    fn a_repaired_broken_project_renders() {
        let song = render_song(&crate::model::tests::broken_project());
        assert!(song.pcm.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn channel_solo_muted_notes_and_track_mute_solo() {
        // Channel solo silences other channels
        let mut p = hat_project(0);
        p.channels[0].solo = true;
        assert!(is_silent(&render_song(&p)));
        p.channels[HAT].solo = true;
        assert!(!is_silent(&render_song(&p)));

        // Muted note does not sound
        let mut p = project_with_clip(1.0);
        p.patterns[0].data[HAT].notes.push(Note { key: 60, start: 0, len: STEP_TICKS, vel: 1.0, muted: true });
        assert!(is_silent(&render_song(&p)));

        // Playlist track mute and clip mute silence the clip
        let mut p = hat_project(0);
        p.track_mutes[0] = true;
        assert!(is_silent(&render_song(&p)));
        p.track_mutes[0] = false;
        p.clips[0].muted = true;
        assert!(is_silent(&render_song(&p)));
    }

    #[test]
    fn clip_offset_starts_partway_through_pattern() {
        // Hat on step 8 (half a bar in); clip offset by half a bar -> hat triggers right at start!
        let mut p = hat_project(8);
        p.clips[0].offset = BAR_TICKS / 2;
        p.clips[0].len = BAR_TICKS / 2;
        let song = render_song(&p);
        assert_near(onset(&song, 0), 0);
    }

    #[test]
    fn metronome_clicks_when_enabled_and_stays_out_of_export() {
        let mut p = project_with_clip(1.0);
        p.metronome = true;
        assert!(is_silent(&render_song(&p)), "export must stay silent with no notes, metronome or not");
        let mut s = Shared::new(p);
        s.playing = true;
        let mut engine = Engine::new(SAMPLE_RATE as f32);
        let mut out = vec![0.0f32; 2048 * 2];
        engine.render(&mut s, &mut out, 2);
        assert!(out.iter().any(|v| v.abs() > 0.05), "metronome should click on beat 1");
    }

    #[test]
    fn count_in_holds_the_playhead_for_its_bars_then_the_song_starts() {
        // A two-bar count-in in front of a hat on the first step. The metronome is off: the
        // count-in clicks on its own.
        let mut p = hat_project(0);
        p.count_in_bars = 2;
        let mut s = Shared::new(p);
        s.playing = true;
        s.song_mode = true;
        let mut engine = Engine::new(SAMPLE_RATE as f32);
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; CHUNK * 2];
        // render one chunk at a time, as the audio callback does, until the count-in has run out
        let mut chunks = 0;
        loop {
            engine.render(&mut s, &mut buf, 2);
            out.extend_from_slice(&buf);
            chunks += 1;
            assert_eq!(s.pos_ticks, 0.0, "the playhead is held during the count-in");
            assert!(s.counting_in, "the GUI is told the count-in runs");
            if engine.pre_roll_elapsed >= engine.pre_roll_total {
                break;
            }
        }
        let pre_roll = chunks * CHUNK;
        assert!(pre_roll.abs_diff(2 * BAR_FRAMES) <= CHUNK, "count-in of {pre_roll} frames, expected two bars");
        assert!(out.iter().any(|v| v.abs() > 0.05), "the count-in clicks although the metronome is off");
        // the song starts right after it: the hat sounds on the first frame of the song
        for _ in 0..4 {
            engine.render(&mut s, &mut buf, 2);
            out.extend_from_slice(&buf);
        }
        assert!(s.pos_ticks > 0.0, "the song is playing");
        assert!(!s.counting_in, "the count-in is over once the song runs");
        let hat = (pre_roll..out.len() / 2).find(|i| out[i * 2] != 0.0).expect("the hat plays");
        assert!(hat - pre_roll <= CHUNK, "hat at frame {}, song starts at {pre_roll}", hat);
    }

    #[test]
    fn count_in_is_live_only_and_stays_out_of_export() {
        let mut p = hat_project(0);
        p.count_in_bars = 4;
        p.metronome = true;
        let song = render_song(&p);
        assert_near(onset(&song, 0), 0);
        assert_eq!(song.play_frames, render_song(&hat_project(0)).play_frames);
    }

    /// Root-mean-square of the left channel over frames `from..to`.
    fn rms(song: &RenderedSong, from: usize, to: usize) -> f32 {
        let sum: f32 = (from..to).map(|i| song.pcm[i * 2] * song.pcm[i * 2]).sum();
        (sum / (to - from) as f32).sqrt()
    }

    /// A held pad on insert 2 with a compressor, and a kick on insert 1 at the half bar. The kick's
    /// insert is muted, so the output is the pad alone; the kick can still key the compressor.
    fn pad_and_kick(sidechain: Option<usize>) -> Project {
        let mut p = project_with_clip(1.0);
        let pad = p.add_channel(InstKind::Pad);
        p.patterns[0].ensure_channels(p.channels.len());
        p.channels[pad].insert = 2;
        p.patterns[0].data[pad].notes.push(Note { key: 60, start: 0, len: BAR_TICKS, vel: 1.0, muted: false });
        p.patterns[0].data[0].steps[8] = 1.0; // the kick, channel 0 on insert 1
        p.mixer[1].mute = true;
        p.mixer[2].slots[0] = Some(FxKind::Compressor);
        p.mixer[2].compressor = Some(Compressor { threshold_db: -40.0, ratio: 20.0, attack_ms: 0.5, release_ms: 150.0, makeup_db: 0.0 });
        p.mixer[2].comp_sidechain = sidechain;
        p.sanitize();
        p
    }

    #[test]
    fn sidechain_kick_ducks_the_pad_when_it_hits() {
        let hit = BAR_FRAMES / 2;
        let (before, after) = ((hit - 8000, hit - 500), (hit + 300, hit + 4000));
        let keyed = render_song(&pad_and_kick(Some(1)));
        let (b, a) = (rms(&keyed, before.0, before.1), rms(&keyed, after.0, after.1));
        assert!(b > 0.001, "the pad sounds before the kick: rms {b}");
        assert!(a < b * 0.5, "the kick ducks the pad: rms {a} after vs {b} before");
        // Without a sidechain the compressor follows the steady pad, and the kick changes nothing.
        let plain = render_song(&pad_and_kick(None));
        let (b, a) = (rms(&plain, before.0, before.1), rms(&plain, after.0, after.1));
        assert!(a > b * 0.75, "no sidechain, no ducking: rms {a} after vs {b} before");
    }

    #[test]
    fn sidechain_source_is_processed_before_its_target() {
        let mut p = Project::empty();
        // insert 3 keys insert 9: 9 must come first although its number is higher; 9 routes to 2 as well
        p.mixer[3].comp_sidechain = Some(9);
        p.mixer[9].route_to = 2;
        let order = mixer_process_order(&p.mixer);
        let at = |i: usize| order.iter().position(|&x| x == i).unwrap();
        assert!(at(9) < at(3), "the source runs before its target");
        assert!(at(9) < at(2), "routing still orders as before");
        let mut seen = order.to_vec();
        seen.sort_unstable();
        assert_eq!(seen, (1..=MIXER_INSERTS).collect::<Vec<_>>(), "every insert once");
    }

    #[test]
    fn send_to_the_route_target_counts_once_in_the_order() {
        let mut p = Project::empty();
        // insert 2 routes and sends to 3, so 3 waits for 2 once; 3 is keyed by 4, which waits for 5
        p.mixer[2].route_to = 3;
        p.mixer[2].send_to = Some(3);
        p.mixer[3].comp_sidechain = Some(4);
        p.mixer[5].route_to = 4;
        let order = mixer_process_order(&p.mixer);
        let at = |i: usize| order.iter().position(|&x| x == i).unwrap();
        assert!(at(5) < at(4) && at(4) < at(3), "the key source runs before its target: {order:?}");
        assert!(at(2) < at(3));
    }

    #[test]
    fn bus_routing_and_parallel_send_route_audio_through_destination() {
        // Route Hat (insert 3) -> Bus insert 10 -> mute insert 10 -> silence!
        let mut p = hat_project(0);
        let hat_ins = p.channels[HAT].insert;
        p.mixer[hat_ins].route_to = 10;
        p.mixer[10].mute = true;
        assert!(is_silent(&render_song(&p)), "muting destination bus must silence routed track");

        // Unmute bus 10 -> audible again; and parallel send to insert 11 with reverb adds tail
        p.mixer[10].mute = false;
        assert!(!is_silent(&render_song(&p)));
        p.mixer[hat_ins].send_to = Some(11);
        p.mixer[hat_ins].send_amount = 1.0;
        p.mixer[11].slots[0] = Some(FxKind::Reverb);
        p.mixer[11].reverb = 0.9;
        let wet = render_song(&p);
        assert!(wet.pcm.iter().all(|v| v.is_finite()));
        assert!(wet.pcm[10000..40000].iter().any(|v| v.abs() > 1e-4), "aux send reverb should create a tail");
    }

    #[test]
    fn automation_modulates_rendered_output() {
        let mut p = hat_project(0);
        // Automate MasterVolume to 0.0 -> rendered output must be completely silent!
        p.automations.push(AutomationLane {
            name: "Mute via auto".into(),
            target: AutomationTarget::MasterVolume,
            color: [255, 160, 60],
            points: vec![AutoPoint::new(0, 0.0), AutoPoint::new(BAR_TICKS, 0.0)],
            muted: false,
        });
        assert!(is_silent(&render_song(&p)));
        // Mute the automation lane -> base volume returns and audio is heard again
        p.automations[0].muted = true;
        assert!(!is_silent(&render_song(&p)));
    }

    #[test]
    fn automation_of_an_insert_fader_moves_that_insert() {
        // the hat plays into insert 1; automating that insert's fader to 0 silences it, and muting the lane gives it back
        let mut p = hat_project(0);
        p.channels[HAT].insert = 1;
        p.automations.push(AutomationLane {
            name: "Insert 1 off".into(),
            target: AutomationTarget::MixerVolume(1),
            color: [255, 160, 60],
            points: vec![AutoPoint::new(0, 0.0), AutoPoint::new(BAR_TICKS, 0.0)],
            muted: false,
        });
        assert!(is_silent(&render_song(&p)), "insert 1 fades to silence");
        p.automations[0].muted = true;
        assert!(!is_silent(&render_song(&p)), "the base fader is back when the lane is muted");
    }

    fn audition_note(start: u32, key: u8, len: u32) -> AuditionNote {
        AuditionNote { start, key, vel: 0.8, len }
    }

    #[test]
    fn audition_starts_from_the_earliest_selected_note_and_skips_muted_ones() {
        let mut notes = vec![
            Note { key: 64, start: BAR_TICKS, len: STEP_TICKS, vel: 0.5, muted: false },
            Note { key: 60, start: STEP_TICKS * 4, len: 0, vel: 0.9, muted: false },
            Note { key: 67, start: STEP_TICKS * 8, len: STEP_TICKS, vel: 0.7, muted: true },
            Note { key: 62, start: STEP_TICKS * 2, len: STEP_TICKS, vel: 0.6, muted: false },
        ];
        let got = audition_notes(&notes, &[0, 1, 2, 3]);
        let expected = vec![
            AuditionNote { start: 0, key: 62, vel: 0.6, len: STEP_TICKS },
            AuditionNote { start: STEP_TICKS * 2, key: 60, vel: 0.9, len: 1 },
            AuditionNote { start: BAR_TICKS - STEP_TICKS * 2, key: 64, vel: 0.5, len: STEP_TICKS },
        ];
        assert_eq!(got, expected);
        assert!(audition_notes(&notes, &[]).is_empty());
        assert!(audition_notes(&notes, &[2]).is_empty(), "a muted note alone has nothing to play");
        notes.clear();
        assert!(audition_notes(&notes, &[0]).is_empty(), "stale indexes are ignored");
    }

    #[test]
    fn audition_plays_once_without_playback_and_panic_stops_it() {
        let mut e = Engine::new(44100.0);
        let mut s = Shared::new(Project::empty());
        assert!(!s.playing, "the transport is stopped: the audition must not depend on it");
        s.cmds.push(Cmd::Audition { ch: HAT, notes: vec![audition_note(0, 60, STEP_TICKS), audition_note(BAR_TICKS, 60, STEP_TICKS)] });
        let mut buf = vec![0.0f32; 512 * 2];
        e.render(&mut s, &mut buf, 2);
        assert_eq!(e.aud_notes.len(), 1, "the first note starts in the first chunk, the bar-later note waits");
        assert!(!is_silent(&RenderedSong { pcm: buf.clone(), play_frames: 0, marks: Vec::new(), tps: 1.0, rate: SAMPLE_RATE }), "the first note sounds at once");
        let mut frames = 512;
        while !e.aud_notes.is_empty() && frames < 44100 * 10 {
            e.render(&mut s, &mut buf, 2);
            frames += 512;
        }
        assert!(e.aud_notes.is_empty(), "the second note starts after one bar");
        assert!(!s.playing, "the audition never starts the transport");
        let mut e = Engine::new(44100.0);
        let mut s = Shared::new(Project::empty());
        s.cmds.push(Cmd::Audition { ch: HAT, notes: vec![audition_note(0, 60, STEP_TICKS), audition_note(BAR_TICKS, 60, STEP_TICKS)] });
        s.cmds.push(Cmd::Panic);
        e.render(&mut s, &mut buf, 2);
        assert!(e.aud_notes.is_empty(), "panic stops an audition");
    }

    /// Every hat step lit for one bar, so the level can be compared across the bar.
    fn busy_hat_project() -> Project {
        let mut p = project_with_clip(1.0);
        p.patterns[0].data[HAT].steps.iter_mut().for_each(|v| *v = 1.0);
        p
    }

    fn energy(song: &RenderedSong, from: usize, to: usize, ch: usize) -> f64 {
        (from..to).map(|i| f64::from(song.pcm[i * 2 + ch]).powi(2)).sum()
    }

    #[test]
    fn automation_clip_ramp_moves_master_volume() {
        let mut p = busy_hat_project();
        let mut clip = AutomationClip::flat(1, 0, BAR_TICKS, AutomationTarget::MasterVolume, 0.0);
        clip.points = vec![AutoPoint::new(0, 0.0), AutoPoint::new(BAR_TICKS, 1.0)];
        p.auto_clips.push(clip);
        let song = render_song(&p);
        let q = BAR_FRAMES / 4;
        let (early, late) = (energy(&song, 0, q, 0), energy(&song, 3 * q, 4 * q, 0));
        assert!(late > 0.0 && late > early * 4.0, "the later part must be louder: early {early}, late {late}");
        // the same project without the clip is level across the bar
        let flat = render_song(&busy_hat_project());
        let (e2, l2) = (energy(&flat, 0, q, 0), energy(&flat, 3 * q, 4 * q, 0));
        assert!(l2 < e2 * 2.0 && e2 < l2 * 2.0, "without automation: early {e2}, late {l2}");
    }

    #[test]
    fn outside_an_automation_clip_the_parameter_keeps_its_value() {
        let mut p = project_with_clip(2.0);
        p.patterns[0].data[HAT].steps.iter_mut().for_each(|v| *v = 1.0);
        // silence the second bar only
        p.auto_clips.push(AutomationClip::flat(1, BAR_TICKS, BAR_TICKS, AutomationTarget::MasterVolume, 0.0));
        let song = render_song(&p);
        assert!(energy(&song, 0, BAR_FRAMES - 2000, 0) > 0.0, "bar 1 plays at the project's own volume");
        assert_eq!(energy(&song, BAR_FRAMES + 200, 2 * BAR_FRAMES, 0), 0.0, "bar 2 is held at 0 by the clip");
        // a muted clip, or a muted track, gives the value back
        p.auto_clips[0].muted = true;
        assert!(energy(&render_song(&p), BAR_FRAMES + 200, 2 * BAR_FRAMES, 0) > 0.0);
        p.auto_clips[0].muted = false;
        p.track_mutes[1] = true;
        assert!(energy(&render_song(&p), BAR_FRAMES + 200, 2 * BAR_FRAMES, 0) > 0.0);
    }

    #[test]
    fn automation_clip_wins_over_a_lane() {
        let mut p = busy_hat_project();
        p.automations.push(AutomationLane { name: "lane".into(), target: AutomationTarget::MasterVolume, color: [1, 2, 3], points: vec![AutoPoint::new(0, 0.0)], muted: false });
        assert!(is_silent(&render_song(&p)));
        p.auto_clips.push(AutomationClip::flat(0, 0, BAR_TICKS, AutomationTarget::MasterVolume, FADER_UNITY));
        assert!(!is_silent(&render_song(&p)));
    }

    #[test]
    fn tempo_automation_changes_the_song_length() {
        let mut p = busy_hat_project();
        p.auto_clips.push(AutomationClip::flat(1, 0, BAR_TICKS, AutomationTarget::Tempo, tempo_to_unit(2.0 * DEFAULT_TEMPO)));
        let song = render_song(&p);
        assert!(song.play_frames.abs_diff(BAR_FRAMES / 2) <= 2 * CHUNK, "a bar at double tempo took {} frames", song.play_frames);
        assert_eq!(song.pcm.len() / 2, song.play_frames + 2 * SAMPLE_RATE as usize);
        assert!(song.frame_at(BAR_TICKS / 2).abs_diff(BAR_FRAMES / 4) <= 2 * CHUNK);
    }

    #[test]
    fn channel_pan_and_cutoff_automation_reach_the_voices() {
        let mut p = busy_hat_project();
        p.auto_clips.push(AutomationClip::flat(1, 0, BAR_TICKS, AutomationTarget::ChannelPan(HAT), 0.0));
        let song = render_song(&p);
        let (l, r) = (energy(&song, 0, BAR_FRAMES, 0), energy(&song, 0, BAR_FRAMES, 1));
        assert!(l > 0.0 && r < l * 1e-3, "hard left: left {l}, right {r}");

        let mut p = project_with_clip(1.0);
        let bass = p.add_channel(InstKind::Bass);
        p.patterns[0].ensure_channels(p.channels.len());
        p.patterns[0].data[bass].notes.push(Note { key: 48, start: 0, len: BAR_TICKS, vel: 1.0, muted: false });
        p.channels[bass].params.cutoff = 1.0;
        let open = render_song(&p);
        p.auto_clips.push(AutomationClip::flat(1, 0, BAR_TICKS, AutomationTarget::ChannelCutoff(bass), 0.0));
        let closed = render_song(&p);
        assert_ne!(open.pcm, closed.pcm, "the automated cutoff changes the sound");
        // it sounds the same as the cutoff set to that value on the channel
        p.auto_clips.clear();
        p.channels[bass].params.cutoff = 0.0;
        assert_eq!(render_song(&p).pcm, closed.pcm);
    }

    thread_local! {
        static ALLOCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        static FREES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// Counts allocations and frees per thread, so a test can see what one stretch of code does.
    struct Counting;

    // SAFETY: every call goes straight to the system allocator; the counters are plain thread-local cells.
    unsafe impl std::alloc::GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
            unsafe { std::alloc::System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
            let _ = FREES.try_with(|c| c.set(c.get() + 1));
            unsafe { std::alloc::System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, n: usize) -> *mut u8 {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
            unsafe { std::alloc::System.realloc(p, l, n) }
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    fn counts() -> (usize, usize) {
        (ALLOCS.with(|c| c.get()), FREES.with(|c| c.get()))
    }

    #[test]
    fn link_applies_messages_in_order() {
        let (mut link, mut side) = audio_link(Project::empty());
        let mut p1 = Project::empty();
        p1.name = "first".into();
        link.send(ToAudio::Project(Box::new(p1.clone())));
        link.send(ToAudio::Transport { playing: true, song_mode: true, current_pattern: 0 });
        link.send(ToAudio::Seek { ticks: 480.0, seq: 1 });
        link.send(ToAudio::Cmd(Cmd::Panic));
        side.take_messages();
        assert_eq!(side.shared.project, p1);
        assert!(side.shared.playing && side.shared.song_mode);
        assert_eq!(side.shared.pos_ticks, 480.0);
        assert_eq!(side.shared.cmds.len(), 1);
        assert_eq!(link.collect(), 1);
    }

    #[test]
    fn project_swap_neither_allocates_nor_frees_on_the_audio_side() {
        let (mut link, mut side) = audio_link(Project::empty());
        link.send(ToAudio::Project(Box::new(Project::demo())));
        link.send(ToAudio::Transport { playing: true, song_mode: true, current_pattern: 0 });
        link.send(ToAudio::Seek { ticks: 96.0, seq: 1 });
        let before = counts();
        side.take_messages();
        assert_eq!(counts(), before, "the audio side allocated or freed");
        let before = counts();
        assert_eq!(link.collect(), 1);
        assert!(counts().1 > before.1, "the UI side frees the old project");
    }

    #[test]
    fn a_full_queue_keeps_order_and_only_the_newest_project() {
        let (mut link, mut side) = audio_link(Project::empty());
        let total = LINK_CAPACITY + 50;
        for i in 0..total {
            link.send(ToAudio::Cmd(Cmd::Preview { ch: i, key: 60 }));
        }
        let mut projects = Vec::new();
        for n in 1..=3 {
            let mut p = Project::empty();
            p.name = format!("project {n}");
            projects.push(p.clone());
            link.send(ToAudio::Project(Box::new(p)));
        }
        link.send(ToAudio::Seek { ticks: 1.0, seq: 1 });
        link.send(ToAudio::Seek { ticks: 2.0, seq: 2 });
        assert_eq!(link.backlog.iter().filter(|m| matches!(m, ToAudio::Project(_))).count(), 1);
        assert_eq!(link.backlog.iter().filter(|m| matches!(m, ToAudio::Seek { .. })).count(), 1);
        let mut seen = Vec::new();
        for _ in 0..10 {
            side.take_messages();
            for c in side.shared.cmds.drain(..) {
                if let Cmd::Preview { ch, .. } = c {
                    seen.push(ch);
                }
            }
            link.flush();
            link.collect();
        }
        side.take_messages();
        assert_eq!(seen, (0..total).collect::<Vec<_>>(), "every note start arrives, in order");
        assert_eq!(side.shared.project, projects[2]);
        assert_eq!(side.shared.pos_ticks, 2.0);
        assert_eq!(side.status.late_frees(), 0);
        assert!(link.backlog.is_empty());
    }

    #[test]
    fn a_seek_is_pending_until_the_audio_side_publishes_it() {
        let (mut link, mut side) = audio_link(Project::empty());
        let mut engine = Engine::new(SAMPLE_RATE as f32);
        link.seek(960.0);
        assert!(link.seek_pending());
        let mut buf = vec![0.0f32; 128];
        side.process(&mut engine, &mut buf, 2);
        assert!(!link.seek_pending());
        assert_eq!(link.status().pos_ticks(), 960.0);
    }

    #[test]
    fn render_keeps_the_command_queue_capacity() {
        let (_link, mut side) = audio_link(Project::empty());
        let mut engine = Engine::new(SAMPLE_RATE as f32);
        side.shared.cmds.push(Cmd::Preview { ch: 0, key: 60 });
        side.shared.cmds.push(Cmd::Panic);
        let cap = side.shared.cmds.capacity();
        let mut buf = vec![0.0f32; 128];
        engine.render(&mut side.shared, &mut buf, 2);
        assert!(side.shared.cmds.is_empty());
        assert_eq!(side.shared.cmds.capacity(), cap);
    }
}
