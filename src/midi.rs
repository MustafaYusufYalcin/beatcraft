//! Standard MIDI File export and import.
//!
//! Export writes a type 1 file at the app's own timebase (`PPQ` = 96 ticks per quarter note): a
//! first track with the project name and the tempo, then one track per channel holding its notes
//! and lit steps. Import reads a type 0 or type 1 file into one new pattern, with one new channel
//! for every track and MIDI channel that holds notes, converting the file's division to 96 PPQ.
//! Everything works on bytes; reading and writing files is left to the callers.

use crate::model::*;
use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

/// The General MIDI percussion channel (channel 10, counted from 0).
const DRUM_CHANNEL: u8 = 9;
/// Refuse files larger than this before parsing them; a song in MIDI is far smaller.
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
/// At most this many channels are made by one import.
pub const MAX_IMPORT_CHANNELS: usize = 64;

/// One note to write, in project ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Out {
    key: u8,
    start: u32,
    len: u32,
    vel: f32,
}

/// What an import made.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub pattern: usize,
    /// The indexes of the new channels.
    pub channels: Vec<usize>,
    pub notes: usize,
    /// The file's ticks per quarter note.
    pub division: u16,
    /// The first tempo in the file, in BPM, whether or not it was applied.
    pub file_tempo: Option<f32>,
    pub tempo_set: bool,
}

/// MIDI velocity (1..127) from a note velocity (0..1).
fn midi_vel(v: f32) -> u8 {
    let v = if v.is_finite() { v } else { 0.8 };
    (v * 127.0).round().clamp(1.0, 127.0) as u8
}

/// The notes a channel plays in one pass of a pattern, from pattern tick 0: lit steps one step long,
/// then the unmuted piano-roll notes. A lit step is written as the sequencer plays it: on the root key
/// plus its own pitch (drum channels keep the root key, since on the percussion channel the key picks
/// the drum), and delayed by its own shift, never past the pattern's last tick.
/// Swing is a playback setting and is not written.
fn pattern_notes(pat: &Pattern, ci: usize, drum: bool) -> Vec<Out> {
    let Some(d) = pat.data.get(ci) else { return Vec::new() };
    let last_tick = pat.length_ticks().max(1) - 1;
    let steps = d.steps.iter().enumerate().filter(|(_, v)| **v > 0.0).map(|(s, v)| {
        let sp = d.params(s);
        let key = if drum { ROOT_KEY } else { (f32::from(ROOT_KEY) + sp.pitch).round().clamp(0.0, 127.0) as u8 };
        let shift = if sp.shift > 0.0 { (sp.shift * STEP_TICKS as f32).round() as u32 } else { 0 };
        Out { key, start: (s as u32 * STEP_TICKS + shift).min(last_tick), len: STEP_TICKS, vel: *v }
    });
    let notes = d.notes.iter().filter(|n| !n.muted).map(|n| Out { key: n.key.min(127), start: n.start, len: n.len.max(1), vel: n.vel });
    steps.chain(notes).collect()
}

/// The notes a channel plays over the whole song: every unmuted clip on a track that is heard (not
/// muted, and soloed while any track is soloed), looping its pattern from the clip's offset the way
/// the sequencer does.
fn song_notes(p: &Project, ci: usize) -> Vec<Out> {
    let mut out = Vec::new();
    let drum = p.channels.get(ci).is_some_and(|c| c.kind.is_drum());
    let any_track_solo = p.track_solos.iter().any(|&s| s);
    for c in &p.clips {
        let t_muted = p.track_mutes.get(c.track).copied().unwrap_or(false);
        let t_solo = p.track_solos.get(c.track).copied().unwrap_or(false);
        if c.muted || t_muted || (any_track_solo && !t_solo) {
            continue;
        }
        let Some(pat) = p.patterns.get(c.pattern) else { continue };
        let notes = pattern_notes(pat, ci, drum);
        if notes.is_empty() {
            continue;
        }
        let plen = pat.length_ticks().max(1);
        let mut clip_pos = 0u32;
        let mut pat_start = c.offset % plen;
        while clip_pos < c.len {
            let slice = (plen - pat_start).min(c.len - clip_pos);
            for n in &notes {
                if n.start >= pat_start && n.start < pat_start + slice {
                    let start = c.start + clip_pos + (n.start - pat_start);
                    out.push(Out { start, ..*n });
                }
            }
            clip_pos += slice;
            pat_start = 0;
        }
    }
    out
}

fn track_name(name: &str) -> TrackEvent<'_> {
    TrackEvent { delta: u28::new(0), kind: TrackEventKind::Meta(MetaMessage::TrackName(name.as_bytes())) }
}

/// The MIDI channel each project channel is written on: drums on the percussion channel, the
/// others in turn on the remaining fifteen.
fn midi_channels(p: &Project) -> Vec<u8> {
    let mut next = 0u8;
    p.channels
        .iter()
        .map(|c| {
            if c.kind.is_drum() {
                return DRUM_CHANNEL;
            }
            let ch = next;
            next = (next + 1) % 15;
            if ch >= DRUM_CHANNEL {
                ch + 1
            } else {
                ch
            }
        })
        .collect()
}

/// How often a song export samples tempo automation, in ticks (a 32nd note at 96 PPQ).
const TEMPO_SAMPLE_TICKS: u32 = PPQ / 8;

/// The tempo events to write, as (tick, microseconds per quarter note): the project tempo at tick 0,
/// and for a song with tempo automation a new event each time the automated tempo changes, sampled
/// every [`TEMPO_SAMPLE_TICKS`]. Automation plays only in song mode, so a pattern export keeps the
/// project tempo, as pattern playback does.
fn tempo_map(p: &Project, song: bool) -> Vec<(u32, u32)> {
    let us = |bpm: f32| (60_000_000.0 / f64::from(clamp_tempo(bpm))).round() as u32;
    let at = |tick: u32| p.auto_value(AutomationTarget::Tempo, f64::from(tick)).map_or(p.tempo, unit_to_tempo);
    if !song || !p.has_tempo_automation() {
        return vec![(0, us(p.tempo))];
    }
    let mut out = vec![(0, us(at(0)))];
    let end = p.song_length_ticks();
    let mut tick = TEMPO_SAMPLE_TICKS;
    while tick < end {
        let v = us(at(tick));
        if out.last().is_some_and(|&(_, prev)| prev != v) {
            out.push((tick, v));
        }
        tick += TEMPO_SAMPLE_TICKS;
    }
    out
}

/// Writes the song (`pattern` = None) or one pattern as a type 1 Standard MIDI File at 96 PPQ.
pub fn export_bytes(p: &Project, pattern: Option<usize>) -> Result<Vec<u8>, String> {
    if let Some(i) = pattern {
        if i >= p.patterns.len() {
            return Err(format!("pattern {i} doesn't exist (there are {})", p.patterns.len()));
        }
    } else if p.clips.is_empty() {
        return Err("the playlist is empty: add clips first, or export one pattern".into());
    }
    let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical(u15::new(PPQ as u16))));
    let mut conductor = vec![track_name(&p.name), TrackEvent { delta: u28::new(0), kind: TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)) }];
    let mut last = 0u32;
    for (tick, us) in tempo_map(p, pattern.is_none()) {
        conductor.push(TrackEvent { delta: u28::new(tick - last), kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us))) });
        last = tick;
    }
    conductor.push(TrackEvent { delta: u28::new(0), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) });
    smf.tracks.push(conductor);
    let chans = midi_channels(p);
    let any_ch_solo = p.channels.iter().any(|c| c.solo);
    for (ci, c) in p.channels.iter().enumerate() {
        // a channel that is not heard (muted, or not soloed while another is) is written as an empty track
        let notes = if c.mute || (any_ch_solo && !c.solo) {
            Vec::new()
        } else {
            match pattern {
                Some(i) => pattern_notes(&p.patterns[i], ci, c.kind.is_drum()),
                None => song_notes(p, ci),
            }
        };
        let channel = u4::new(chans[ci]);
        // (tick, order, key, vel): note-offs (order 0) come before note-ons at the same tick
        let mut ev: Vec<(u64, u8, u8, u8)> = Vec::with_capacity(notes.len() * 2);
        for n in &notes {
            ev.push((u64::from(n.start), 1, n.key, midi_vel(n.vel)));
            ev.push((u64::from(n.start) + u64::from(n.len), 0, n.key, 0));
        }
        ev.sort_by_key(|e| (e.0, e.1, e.2));
        let mut track = vec![track_name(&c.name)];
        let mut last = 0u64;
        for (tick, on, key, vel) in ev {
            let delta = u32::try_from(tick - last).map_err(|_| "a note is too far into the song for a MIDI file".to_string())?;
            if delta > u28::max_value().as_int() {
                return Err("a note is too far into the song for a MIDI file".into());
            }
            last = tick;
            let message = if on == 1 { MidiMessage::NoteOn { key: u7::new(key), vel: u7::new(vel) } } else { MidiMessage::NoteOff { key: u7::new(key), vel: u7::new(0) } };
            track.push(TrackEvent { delta: u28::new(delta), kind: TrackEventKind::Midi { channel, message } });
        }
        track.push(TrackEvent { delta: u28::new(0), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) });
        smf.tracks.push(track);
    }
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes).map_err(|e| format!("could not write the MIDI data: {e}"))?;
    Ok(bytes)
}

/// The instrument for an imported part: on the percussion channel the drum named by its most
/// common key in the General MIDI percussion map; elsewhere Bass for low parts and Keys otherwise.
fn kind_for(drums: bool, notes: &[Note]) -> InstKind {
    if drums {
        let mut counts = [0usize; 128];
        for n in notes {
            counts[usize::from(n.key.min(127))] += 1;
        }
        let key = (0..128).max_by_key(|&k| (counts[k], std::cmp::Reverse(k))).unwrap_or(36);
        return match key {
            35 | 36 => InstKind::Kick,
            38 | 40 => InstKind::Snare,
            39 => InstKind::Clap,
            42 | 44 => InstKind::HiHat,
            46 => InstKind::OpenHat,
            41 | 43 | 45 | 47 | 48 | 50 => InstKind::Tom,
            _ => InstKind::Kick,
        };
    }
    let mut keys: Vec<u8> = notes.iter().map(|n| n.key).collect();
    keys.sort_unstable();
    match keys.get(keys.len() / 2) {
        Some(&k) if k < 48 => InstKind::Bass,
        _ => InstKind::Keys,
    }
}

/// One part of the file: the notes of one MIDI channel in one track.
struct Part {
    track: usize,
    channel: u8,
    name: Option<String>,
    notes: Vec<Note>,
}

/// Reads a type 0 or type 1 Standard MIDI File into a new pattern of `p`, adding one channel for
/// each track and MIDI channel that holds notes. Positions are converted from the file's division
/// to 96 PPQ, rounding to the nearest tick and snapping nothing else. Only notes are read, and the
/// first tempo when `set_tempo` is true. On an error the project is left as it was.
pub fn import_bytes(p: &mut Project, bytes: &[u8], set_tempo: bool) -> Result<Imported, String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(format!("the file is larger than {} MB", MAX_FILE_BYTES / (1024 * 1024)));
    }
    let smf = Smf::parse(bytes).map_err(|e| format!("not a MIDI file: {e}"))?;
    if smf.header.format == Format::Sequential {
        return Err("type 2 MIDI files (separate songs in one file) are not supported".into());
    }
    let division = match smf.header.timing {
        Timing::Metrical(t) if t.as_int() > 0 => t.as_int(),
        Timing::Metrical(_) => return Err("the file's division is 0 ticks per quarter note".into()),
        Timing::Timecode(..) => return Err("files timed in SMPTE frames are not supported; save it with ticks per quarter note".into()),
    };
    if p.patterns.len() >= MAX_PATTERNS {
        return Err(format!("a project holds at most {MAX_PATTERNS} patterns"));
    }
    // file ticks to project ticks, to the nearest tick
    let conv = |t: u64| -> u64 { (t * u64::from(PPQ) + u64::from(division) / 2) / u64::from(division) };
    let mut file_tempo = None;
    let mut parts: Vec<Part> = Vec::new();
    for (ti, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        let mut name = None;
        // (channel, key) -> note-on ticks and velocities still sounding, oldest first
        let mut open: Vec<(u8, u8, u64, u8)> = Vec::new();
        let mut done: Vec<(u8, u8, u64, u64, u8)> = Vec::new();
        for ev in track {
            tick += u64::from(ev.delta.as_int());
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(n)) if name.is_none() => {
                    let s = String::from_utf8_lossy(n).trim().to_string();
                    if !s.is_empty() {
                        name = Some(s);
                    }
                }
                TrackEventKind::Meta(MetaMessage::Tempo(us)) if file_tempo.is_none() && us.as_int() > 0 => {
                    // to 0.01 BPM: the file stores whole microseconds per beat, so 140 BPM reads back as 140.00014
                    file_tempo = Some(((60_000_000.0 / us.as_int() as f64) * 100.0).round() as f32 / 100.0);
                }
                TrackEventKind::Midi { channel, message } => {
                    let ch = channel.as_int();
                    let (key, on_vel) = match message {
                        MidiMessage::NoteOn { key, vel } => (key.as_int(), vel.as_int()),
                        MidiMessage::NoteOff { key, .. } => (key.as_int(), 0),
                        _ => continue,
                    };
                    if on_vel > 0 {
                        open.push((ch, key, tick, on_vel));
                    } else if let Some(i) = open.iter().position(|o| o.0 == ch && o.1 == key) {
                        let (_, _, start, vel) = open.remove(i);
                        done.push((ch, key, start, tick, vel));
                    }
                }
                _ => {}
            }
        }
        // notes never released end where the track ends
        for (ch, key, start, vel) in open {
            done.push((ch, key, start, tick, vel));
        }
        done.sort_by_key(|d| (d.2, d.1));
        for (ch, key, start, end, vel) in done {
            let s = conv(start);
            if s >= u64::from(MAX_TICKS) {
                continue;
            }
            let e = conv(end).clamp(s + 1, u64::from(MAX_TICKS));
            let note = Note { key, start: s as u32, len: (e - s) as u32, vel: (f32::from(vel) / 127.0).clamp(0.05, 1.0), muted: false };
            match parts.iter_mut().find(|pt| pt.track == ti && pt.channel == ch) {
                Some(pt) => pt.notes.push(note),
                None => parts.push(Part { track: ti, channel: ch, name: name.clone(), notes: vec![note] }),
            }
        }
    }
    if parts.is_empty() {
        return Err("the file has no notes".into());
    }
    if parts.len() > MAX_IMPORT_CHANNELS {
        return Err(format!("the file has {} parts; at most {MAX_IMPORT_CHANNELS} can be imported at once", parts.len()));
    }
    parts.sort_by_key(|pt| (pt.track, pt.channel));

    let pi = p.add_pattern();
    p.patterns[pi].name = format!("MIDI {}", pi + 1);
    let mut channels = Vec::with_capacity(parts.len());
    let mut notes = 0;
    for part in parts {
        let ci = p.add_channel(kind_for(part.channel == DRUM_CHANNEL, &part.notes));
        if let Some(n) = part.name {
            let ins = p.channels[ci].insert;
            if p.mixer[ins].name == p.channels[ci].name {
                p.mixer[ins].name = n.clone();
            }
            p.channels[ci].name = n;
        }
        notes += part.notes.len();
        p.patterns[pi].data[ci].notes = part.notes;
        channels.push(ci);
    }
    let tempo_set = set_tempo && file_tempo.is_some();
    if let (true, Some(bpm)) = (set_tempo, file_tempo) {
        p.tempo = clamp_tempo(bpm);
    }
    Ok(Imported { pattern: pi, channels, notes, division, file_tempo, tempo_set })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes_of(p: &Project, pi: usize, ci: usize) -> Vec<(u8, u32, u32, f32)> {
        let mut v: Vec<_> = p.patterns[pi].data[ci].notes.iter().map(|n| (n.key, n.start, n.len, n.vel)).collect();
        v.sort_by_key(|n| (n.1, n.0));
        v
    }

    #[test]
    fn velocity_maps_to_1_through_127() {
        assert_eq!(midi_vel(1.0), 127);
        assert_eq!(midi_vel(0.0), 1);
        assert_eq!(midi_vel(f32::NAN), 102);
    }

    #[test]
    fn drum_and_melodic_parts_get_fitting_instruments() {
        let n = |key| Note { key, start: 0, len: 24, vel: 0.8, muted: false };
        assert_eq!(kind_for(true, &[n(38), n(38), n(36)]), InstKind::Snare);
        assert_eq!(kind_for(true, &[n(42)]), InstKind::HiHat);
        assert_eq!(kind_for(false, &[n(36), n(40)]), InstKind::Bass);
        assert_eq!(kind_for(false, &[n(60), n(64), n(67)]), InstKind::Keys);
    }

    #[test]
    fn melodic_channels_skip_the_percussion_channel() {
        let mut p = Project::empty();
        for _ in 0..11 {
            p.add_channel(InstKind::Keys);
        }
        let chans = midi_channels(&p);
        assert!(chans[..4].iter().all(|&c| c == DRUM_CHANNEL), "the four drum channels");
        assert_eq!(&chans[4..], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11]);
    }

    #[test]
    fn song_export_loops_clips_like_the_sequencer() {
        let mut p = Project::empty();
        p.patterns[0].data[0].steps[0] = 1.0;
        // a two-bar clip of a one-bar pattern plays the kick twice
        p.clips.push(Clip { track: 0, pattern: 0, start: BAR_TICKS, len: 2 * BAR_TICKS, offset: 0, muted: false });
        let starts: Vec<u32> = song_notes(&p, 0).iter().map(|n| n.start).collect();
        assert_eq!(starts, [BAR_TICKS, 2 * BAR_TICKS]);
        p.clips[0].muted = true;
        assert!(song_notes(&p, 0).is_empty());
    }

    #[test]
    fn steps_export_as_root_key_notes_and_import_back() {
        let mut p = Project::empty();
        p.patterns[0].data[0].steps[4] = 0.5;
        let bytes = export_bytes(&p, Some(0)).unwrap();
        let mut q = Project::empty();
        let r = import_bytes(&mut q, &bytes, false).unwrap();
        assert_eq!(r.channels.len(), 1);
        let got = notes_of(&q, r.pattern, r.channels[0]);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].0, got[0].1, got[0].2), (ROOT_KEY, 4 * STEP_TICKS, STEP_TICKS));
        assert_eq!(q.channels[r.channels[0]].kind, InstKind::Kick);
        assert_eq!(q.channels[r.channels[0]].name, "Kick");
    }

    /// The note-ons of each channel's track in exported bytes, as (absolute tick, key).
    fn note_ons(bytes: &[u8]) -> Vec<Vec<(u32, u8)>> {
        let smf = Smf::parse(bytes).unwrap();
        smf.tracks[1..]
            .iter()
            .map(|t| {
                let mut tick = 0u32;
                let mut out = Vec::new();
                for e in t {
                    tick += e.delta.as_int();
                    if let TrackEventKind::Midi { message: MidiMessage::NoteOn { key, .. }, .. } = e.kind {
                        out.push((tick, key.as_int()));
                    }
                }
                out
            })
            .collect()
    }

    /// The tempo events of the first track, as (absolute tick, microseconds per quarter note).
    fn tempos(bytes: &[u8]) -> Vec<(u32, u32)> {
        let smf = Smf::parse(bytes).unwrap();
        let mut tick = 0u32;
        let mut out = Vec::new();
        for e in &smf.tracks[0] {
            tick += e.delta.as_int();
            if let TrackEventKind::Meta(MetaMessage::Tempo(us)) = e.kind {
                out.push((tick, us.as_int()));
            }
        }
        out
    }

    #[test]
    fn steps_export_with_their_own_pitch_and_shift() {
        let mut p = Project::empty();
        let bass = p.add_channel(InstKind::Bass);
        let d = &mut p.patterns[0].data[bass];
        d.steps[3] = 1.0;
        d.step_pitch[3] = 7.0;
        d.step_shift[3] = 0.5;
        // a drum step keeps the root key (its key picks the drum) but takes its shift
        let k = &mut p.patterns[0].data[0];
        k.steps[0] = 1.0;
        k.step_pitch[0] = 5.0;
        k.step_shift[0] = 0.25;
        let ons = note_ons(&export_bytes(&p, Some(0)).unwrap());
        assert_eq!(ons[bass], [(3 * STEP_TICKS + STEP_TICKS / 2, ROOT_KEY + 7)]);
        assert_eq!(ons[0], [(STEP_TICKS / 4, ROOT_KEY)]);
        // a shift on the last step never moves it past the pattern's end
        let last = p.patterns[0].data[bass].steps.len() - 1;
        let d = &mut p.patterns[0].data[bass];
        d.steps[last] = 1.0;
        d.step_shift[last] = STEP_SHIFT_MAX;
        let len = p.patterns[0].length_ticks();
        assert!(note_ons(&export_bytes(&p, Some(0)).unwrap())[bass].iter().all(|&(t, _)| t < len));
    }

    #[test]
    fn soloed_tracks_and_channels_are_the_only_ones_written() {
        let mut p = Project::empty();
        p.patterns[0].data[0].steps[0] = 1.0;
        p.patterns[0].data[1].steps[0] = 1.0;
        p.clips.push(Clip { track: 0, pattern: 0, start: 0, len: BAR_TICKS, offset: 0, muted: false });
        p.clips.push(Clip { track: 1, pattern: 0, start: BAR_TICKS, len: BAR_TICKS, offset: 0, muted: false });
        assert_eq!(note_ons(&export_bytes(&p, None).unwrap())[0].len(), 2);
        p.track_solos[1] = true;
        let ons = note_ons(&export_bytes(&p, None).unwrap());
        assert_eq!(ons[0], [(BAR_TICKS, ROOT_KEY)], "only the soloed track's clip");
        p.channels[1].solo = true;
        let ons = note_ons(&export_bytes(&p, None).unwrap());
        assert!(ons[0].is_empty(), "channel 0 is not soloed");
        assert_eq!(ons[1].len(), 1);
        // the same channel rule holds for a pattern export
        let ons = note_ons(&export_bytes(&p, Some(0)).unwrap());
        assert!(ons[0].is_empty());
        assert_eq!(ons[1].len(), 1);
    }

    #[test]
    fn tempo_automation_is_written_as_tempo_changes() {
        let mut p = Project::empty();
        p.tempo = 120.0;
        p.patterns[0].data[0].steps[0] = 1.0;
        p.clips.push(Clip { track: 0, pattern: 0, start: 0, len: 4 * BAR_TICKS, offset: 0, muted: false });
        let us = |bpm: f32| (60_000_000.0 / f64::from(bpm)).round() as u32;
        assert_eq!(tempos(&export_bytes(&p, None).unwrap()), [(0, us(120.0))]);
        // bars 2 and 3 at 160 BPM
        p.auto_clips.push(AutomationClip::flat(1, 2 * BAR_TICKS, 2 * BAR_TICKS, AutomationTarget::Tempo, tempo_to_unit(160.0)));
        let t = tempos(&export_bytes(&p, None).unwrap());
        assert_eq!(t.first(), Some(&(0, us(120.0))));
        assert!(t.contains(&(2 * BAR_TICKS, us(160.0))), "{t:?}");
        // a pattern export plays no automation, as pattern playback doesn't
        assert_eq!(tempos(&export_bytes(&p, Some(0)).unwrap()), [(0, us(120.0))]);
        // a ramp writes many changes that end near the target
        p.auto_clips[0].points = vec![AutoPoint { tick: 0, value: tempo_to_unit(120.0) }, AutoPoint { tick: 2 * BAR_TICKS, value: tempo_to_unit(160.0) }];
        let t = tempos(&export_bytes(&p, None).unwrap());
        assert!(t.len() > 10, "{t:?}");
        assert!(t.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 > w[1].1), "a rising tempo: {t:?}");
    }

    #[test]
    fn unclosed_notes_end_with_their_track() {
        let mut smf = Smf::new(Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))));
        let on = TrackEventKind::Midi { channel: u4::new(0), message: MidiMessage::NoteOn { key: u7::new(60), vel: u7::new(100) } };
        smf.tracks.push(vec![TrackEvent { delta: u28::new(10), kind: on }, TrackEvent { delta: u28::new(50), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) }]);
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let mut p = Project::empty();
        let r = import_bytes(&mut p, &bytes, false).unwrap();
        let n = notes_of(&p, r.pattern, r.channels[0])[0];
        assert_eq!((n.1, n.2), (10, 50));
    }
}
