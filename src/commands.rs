//! The command layer: every project change as a named command with JSON parameters.
//! The CLI and the MCP server run these; each returns a small JSON result.

use crate::engine::{ExportOptions, EXPORT_BITS, EXPORT_RATES};
use crate::model::*;
use serde_json::{json, Value};

pub struct CommandSpec {
    pub id: &'static str,
    pub params: &'static str,
    pub help: &'static str,
}

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { id: "project.new", params: "{template?: \"empty\"|\"demo\"}", help: "Start a new project (empty = four drum channels)." },
    CommandSpec { id: "project.info", params: "{}", help: "Summary: tempo, swing, channels, patterns, clips, song length." },
    CommandSpec { id: "project.rename", params: "{name}", help: "Rename the project." },
    CommandSpec { id: "project.set_tempo", params: "{bpm}", help: "Set the tempo (clamped to 20..400 BPM)." },
    CommandSpec { id: "project.set_swing", params: "{amount: 0..1}", help: "Set the main swing (snapped to whole percent)." },
    CommandSpec { id: "channel.add", params: "{kind: Kick|Snare|Clap|HiHat|OpenHat|Tom|Bass|Sub808|Lead|Pad|Pluck|Keys|Bell}", help: "Add an instrument channel; returns its index." },
    CommandSpec { id: "channel.remove", params: "{channel}", help: "Remove a channel." },
    CommandSpec { id: "channel.set", params: "{channel, name?, volume?: 0..1, pan?: -1..1, pitch?: semitones, mute?, insert?: 0..125}", help: "Change a channel's settings." },
    CommandSpec { id: "pattern.add", params: "{name?}", help: "Add a pattern; returns its index." },
    CommandSpec { id: "pattern.set_steps", params: "{pattern, count: 16|32|64}", help: "Set how many steps a pattern shows." },
    CommandSpec { id: "pattern.clone", params: "{index}", help: "Copy a pattern to the end as \"<name> copy\"; returns its index." },
    CommandSpec { id: "pattern.rename", params: "{index, name}", help: "Rename a pattern." },
    CommandSpec { id: "pattern.remove", params: "{index}", help: "Remove a pattern and the playlist clips that use it." },
    CommandSpec { id: "step.set", params: "{pattern, channel, step, velocity?: 0..1}", help: "Light a step (velocity 0 clears it; default 0.8)." },
    CommandSpec { id: "step.fill", params: "{pattern, channel, every, offset?, velocity?}", help: "Light every Nth step, clearing the others." },
    CommandSpec { id: "note.add", params: "{pattern, channel, key: 0..127, start_step, length_steps?, velocity?}", help: "Add a piano-roll note (60 = C5)." },
    CommandSpec { id: "note.clear", params: "{pattern, channel}", help: "Remove all notes and steps of a channel in a pattern." },
    CommandSpec { id: "clip.add", params: "{pattern, track, bar, bars?}", help: "Place a pattern on the playlist (bars counted from 0)." },
    CommandSpec { id: "clip.remove", params: "{index}", help: "Remove a playlist clip." },
    CommandSpec { id: "clip.move", params: "{index, start?: bar, track?}", help: "Move a playlist clip to another bar and/or track." },
    CommandSpec { id: "clip.resize", params: "{index, len?: bars, offset?: bars}", help: "Change a clip's length and/or its start inside the pattern." },
    CommandSpec { id: "clip.duplicate", params: "{index, start?: bar}", help: "Copy a playlist clip (same pattern and track) to start right after it, or at bar start." },
    CommandSpec { id: "mixer.set", params: "{insert, volume?: 0..1, pan?, mute?, solo?, lowpass?, delay?, reverb?, eq_low?, eq_mid?, eq_high?, drive?, chorus?, comp?, comp_threshold?, comp_ratio?, comp_attack?, comp_release?, comp_makeup?, stereo_sep?, route_to?, send_to?, send_amount?}", help: "Change a mixer track (0 = Master)." },
    CommandSpec { id: "mixer.load_fx", params: "{insert, slot: 0..9, fx: eq|filter|drive|chorus|delay|reverb|compressor|limiter|none}", help: "Load an effect into a mixer slot." },
    CommandSpec { id: "transport.metronome", params: "{on: true|false}", help: "Turn the metronome click on or off for live playback (saved with the project)." },
    CommandSpec { id: "transport.count_in", params: "{bars: 0|1|2|4}", help: "Set the count-in before live playback: clicks for that many bars (0 = off). Not used in exports." },
    CommandSpec { id: "transport.set_loop", params: "{from_bar?, to_bar?}", help: "Set the loop range in bars (to_bar is exclusive); both absent or null clears it. The same range as the playlist ruler." },
    CommandSpec { id: "song.export_wav", params: "{path, from_bar?, to_bar?, use_loop?: true|false, sample_rate?: 44100|48000, bits?: 16|24}", help: "Render the song to a stereo WAV file: the whole song (default), a range of bars or the loop range. Default 44.1 kHz, 16-bit." },
];

pub fn list_json() -> Value {
    Value::Array(COMMANDS.iter().map(|c| json!({"id": c.id, "params": c.params, "help": c.help})).collect())
}

fn num(p: &Value, k: &str) -> Result<f64, String> {
    p.get(k).and_then(Value::as_f64).ok_or_else(|| format!("missing number `{k}`"))
}
fn opt_num(p: &Value, k: &str) -> Option<f64> {
    p.get(k).and_then(Value::as_f64)
}
/// An optional compressor setting. A number outside `range` is an error; a non-number is ignored like the other optional numbers.
fn comp_param(p: &Value, key: &str, (lo, hi): (f32, f32)) -> Result<Option<f32>, String> {
    match opt_num(p, key) {
        None => Ok(None),
        // Compare as f32, the type the bounds are stored in, so 0.1 is in range for a bound of 0.1.
        Some(v) if (v as f32) >= lo && (v as f32) <= hi => Ok(Some(v as f32)),
        Some(_) => Err(format!("{key} must be from {lo} to {hi}")),
    }
}

fn idx(p: &Value, k: &str, len: usize, what: &str) -> Result<usize, String> {
    let i = num(p, k)? as i64;
    if i < 0 || i as usize >= len {
        return Err(format!("{what} {i} doesn't exist (there are {len})"));
    }
    Ok(i as usize)
}
/// A bar count from a parameter, in ticks: negative clamps to 0 and fractions round down, as in `clip.add`.
fn bar_ticks(bars: f64) -> f64 {
    bars.max(0.0).floor() * BAR_TICKS as f64
}
/// Fails when a clip starting at `start` ticks with `len` ticks would end past the song's last bar.
fn check_fits(start: f64, len: f64) -> Result<(), String> {
    if start + len > MAX_TICKS as f64 {
        return Err(format!("the playlist ends at bar {MAX_SONG_BARS}"));
    }
    Ok(())
}
/// A bar number from a parameter: a whole number from 0 to `MAX_SONG_BARS`. Fractions and negative
/// numbers are refused, so nothing is rounded without saying so.
fn bar_param(v: &Value, what: &str) -> Result<u32, String> {
    v.as_u64().filter(|b| *b <= u64::from(MAX_SONG_BARS)).map(|b| b as u32).ok_or_else(|| format!("`{what}` must be a whole number of bars from 0 to {MAX_SONG_BARS}"))
}

/// The options of `song.export_wav`. `use_loop` renders the loop range, `from_bar`/`to_bar` a range
/// of bars (either end defaults to the song's start or end); neither renders the whole song.
fn export_options(p: &Project, a: &Value) -> Result<ExportOptions, String> {
    let given = |k: &str| a.get(k).filter(|v| !v.is_null());
    let use_loop = match given("use_loop") {
        None => false,
        Some(v) => v.as_bool().ok_or("`use_loop` must be true or false")?,
    };
    let bars_given = given("from_bar").is_some() || given("to_bar").is_some();
    if use_loop && bars_given {
        return Err("use either `use_loop` or `from_bar`/`to_bar`, not both".into());
    }
    let range = if use_loop {
        Some(p.loop_range.ok_or("there is no loop range: set one with transport.set_loop first")?)
    } else if bars_given {
        let from = given("from_bar").map_or(Ok(0), |v| bar_param(v, "from_bar"))?;
        let to = given("to_bar").map_or(Ok(p.song_length_ticks() / BAR_TICKS), |v| bar_param(v, "to_bar"))?;
        if from >= to {
            return Err("from_bar must be before to_bar".into());
        }
        Some((from * BAR_TICKS, to * BAR_TICKS))
    } else {
        None
    };
    let sample_rate = match given("sample_rate") {
        None => crate::model::SAMPLE_RATE,
        Some(v) => v.as_u64().and_then(|r| u32::try_from(r).ok()).filter(|r| EXPORT_RATES.contains(r)).ok_or("`sample_rate` must be 44100 or 48000")?,
    };
    let bits = match given("bits") {
        None => 16,
        Some(v) => v.as_u64().and_then(|b| u16::try_from(b).ok()).filter(|b| EXPORT_BITS.contains(b)).ok_or("`bits` must be 16 or 24")?,
    };
    Ok(ExportOptions { range, sample_rate, bits })
}

fn kind_of(s: &str) -> Result<InstKind, String> {
    let s = s.to_lowercase().replace([' ', '-', '_'], "");
    InstKind::ALL
        .iter()
        .copied()
        .find(|k| format!("{k:?}").to_lowercase() == s || k.label().to_lowercase().replace([' ', '-', '_'], "") == s)
        .ok_or_else(|| format!("unknown instrument `{s}`"))
}

pub fn info(p: &Project) -> Value {
    let bar = STEPS_PER_BAR * STEP_TICKS;
    json!({
        "name": p.name, "tempo": p.tempo, "swing": p.swing,
        "metronome": p.metronome, "count_in_bars": p.count_in_bars,
        "channels": p.channels.iter().enumerate().map(|(i, c)| json!({"index": i, "name": c.name, "kind": format!("{:?}", c.kind), "volume": c.volume, "pan": c.pan, "mute": c.mute, "insert": c.insert})).collect::<Vec<_>>(),
        "patterns": p.patterns.iter().enumerate().map(|(i, pt)| json!({
            "index": i, "name": pt.name, "steps": pt.steps, "bars": pt.length_ticks() as f32 / bar as f32,
            "lit_steps": pt.data.iter().map(|d| d.steps.iter().filter(|v| **v > 0.0).count()).sum::<usize>(),
            "notes": pt.data.iter().map(|d| d.notes.len()).sum::<usize>(),
        })).collect::<Vec<_>>(),
        "clips": p.clips.iter().enumerate().map(|(i, c)| json!({"index": i, "pattern": c.pattern, "track": c.track, "bar": c.start / bar, "bars": c.len as f32 / bar as f32})).collect::<Vec<_>>(),
        "song_bars": p.song_length_ticks() / bar,
    })
}

/// Run one command against a project.
pub fn run(p: &mut Project, id: &str, params: &Value) -> Result<Value, String> {
    let empty = json!({});
    let a = if params.is_null() { &empty } else { params };
    let bar = STEPS_PER_BAR * STEP_TICKS;
    match id {
        "project.new" => {
            *p = match a.get("template").and_then(Value::as_str).unwrap_or("empty") {
                "demo" => Project::demo(),
                "empty" => Project::empty(),
                t => return Err(format!("unknown template `{t}`")),
            };
            Ok(info(p))
        }
        "project.info" => Ok(info(p)),
        "project.rename" => {
            p.name = a.get("name").and_then(Value::as_str).ok_or("missing `name`")?.to_string();
            Ok(json!({"name": p.name}))
        }
        "project.set_tempo" => {
            p.tempo = clamp_tempo(num(a, "bpm")? as f32);
            Ok(json!({"tempo": p.tempo}))
        }
        "project.set_swing" => {
            p.swing = snap_swing(num(a, "amount")? as f32);
            Ok(json!({"swing": p.swing}))
        }
        "channel.add" => {
            let k = kind_of(a.get("kind").and_then(Value::as_str).ok_or("missing `kind`")?)?;
            let i = p.add_channel(k);
            Ok(json!({"channel": i, "name": p.channels[i].name, "insert": p.channels[i].insert}))
        }
        "channel.remove" => {
            let i = idx(a, "channel", p.channels.len(), "channel")?;
            if p.channels.len() == 1 {
                return Err("a project keeps at least one channel".into());
            }
            p.remove_channel(i);
            Ok(json!({"channels": p.channels.len()}))
        }
        "channel.set" => {
            let i = idx(a, "channel", p.channels.len(), "channel")?;
            let c = &mut p.channels[i];
            if let Some(n) = a.get("name").and_then(Value::as_str) {
                c.name = n.to_string();
            }
            if let Some(v) = opt_num(a, "volume") {
                c.volume = (v as f32).clamp(0.0, 1.0);
            }
            if let Some(v) = opt_num(a, "pan") {
                c.pan = (v as f32).clamp(-1.0, 1.0);
            }
            if let Some(v) = opt_num(a, "pitch") {
                c.pitch = (v as f32).clamp(-24.0, 24.0);
            }
            if let Some(v) = a.get("mute").and_then(Value::as_bool) {
                c.mute = v;
            }
            if let Some(v) = opt_num(a, "insert") {
                c.insert = (v as usize).min(MIXER_INSERTS);
            }
            Ok(json!({"channel": i, "name": c.name, "volume": c.volume, "pan": c.pan, "pitch": c.pitch, "mute": c.mute, "insert": c.insert}))
        }
        "pattern.add" => {
            if p.patterns.len() >= MAX_PATTERNS {
                return Err(format!("a project holds at most {MAX_PATTERNS} patterns"));
            }
            let i = p.add_pattern();
            if let Some(n) = a.get("name").and_then(Value::as_str) {
                p.patterns[i].name = n.to_string();
            }
            Ok(json!({"pattern": i, "name": p.patterns[i].name}))
        }
        "pattern.clone" => {
            let i = idx(a, "index", p.patterns.len(), "pattern")?;
            let n = p.clone_pattern(i).ok_or_else(|| format!("a project holds at most {MAX_PATTERNS} patterns"))?;
            Ok(json!({"pattern": n, "name": p.patterns[n].name}))
        }
        "pattern.rename" => {
            let i = idx(a, "index", p.patterns.len(), "pattern")?;
            let name = a.get("name").and_then(Value::as_str).ok_or("missing `name`")?.trim();
            if name.is_empty() {
                return Err("the pattern name can't be empty".into());
            }
            p.patterns[i].name = name.to_string();
            Ok(json!({"pattern": i, "name": name}))
        }
        "pattern.remove" => {
            let i = idx(a, "index", p.patterns.len(), "pattern")?;
            if p.patterns.len() <= 1 {
                return Err("a project keeps at least one pattern".into());
            }
            let clips_before = p.clips.len();
            if !p.remove_pattern(i) {
                return Err(format!("pattern {i} can't be removed"));
            }
            Ok(json!({"patterns": p.patterns.len(), "clips_removed": clips_before - p.clips.len()}))
        }
        "pattern.set_steps" => {
            let i = idx(a, "pattern", p.patterns.len(), "pattern")?;
            let n = num(a, "count")? as usize;
            if !matches!(n, 16 | 32 | 64) {
                return Err("count must be 16, 32 or 64".into());
            }
            let nch = p.channels.len();
            p.patterns[i].set_steps(n, nch);
            Ok(json!({"pattern": i, "steps": n}))
        }
        "step.set" | "step.fill" => {
            let pi = idx(a, "pattern", p.patterns.len(), "pattern")?;
            let ci = idx(a, "channel", p.channels.len(), "channel")?;
            let nch = p.channels.len();
            let pat = &mut p.patterns[pi];
            pat.ensure_channels(nch);
            let vel = opt_num(a, "velocity").unwrap_or(0.8).clamp(0.0, 1.0) as f32;
            let steps = &mut pat.data[ci].steps;
            if id == "step.set" {
                let s = idx(a, "step", steps.len(), "step")?;
                steps[s] = vel;
            } else {
                let every = (num(a, "every")? as usize).max(1);
                let off = opt_num(a, "offset").unwrap_or(0.0) as usize;
                for (s, v) in steps.iter_mut().enumerate() {
                    *v = if s >= off && (s - off).is_multiple_of(every) { vel } else { 0.0 };
                }
            }
            let lit: Vec<usize> = steps.iter().enumerate().filter(|(_, v)| **v > 0.0).map(|(s, _)| s).collect();
            Ok(json!({"pattern": pi, "channel": ci, "lit_steps": lit}))
        }
        "note.add" => {
            let pi = idx(a, "pattern", p.patterns.len(), "pattern")?;
            let ci = idx(a, "channel", p.channels.len(), "channel")?;
            let key = num(a, "key")?;
            if !(0.0..=127.0).contains(&key) {
                return Err("key must be 0..127".into());
            }
            let start = (num(a, "start_step")?.max(0.0) * STEP_TICKS as f64).floor();
            let len = ((opt_num(a, "length_steps").unwrap_or(1.0).max(0.5)) * STEP_TICKS as f64).floor();
            if start + len > MAX_TICKS as f64 {
                return Err(format!("the note must end before bar {MAX_SONG_BARS}"));
            }
            let (start, len) = (start as u32, len as u32);
            let vel = opt_num(a, "velocity").unwrap_or(0.8).clamp(0.05, 1.0) as f32;
            let nch = p.channels.len();
            let pat = &mut p.patterns[pi];
            pat.ensure_channels(nch);
            pat.data[ci].notes.push(Note { key: key as u8, start, len, vel, muted: false });
            Ok(json!({"pattern": pi, "channel": ci, "notes": pat.data[ci].notes.len(), "pattern_bars": pat.length_ticks() as f32 / bar as f32}))
        }
        "note.clear" => {
            let pi = idx(a, "pattern", p.patterns.len(), "pattern")?;
            let ci = idx(a, "channel", p.channels.len(), "channel")?;
            let nch = p.channels.len();
            p.patterns[pi].ensure_channels(nch);
            let d = &mut p.patterns[pi].data[ci];
            d.notes.clear();
            d.steps.iter_mut().for_each(|s| *s = 0.0);
            Ok(json!({"pattern": pi, "channel": ci}))
        }
        "clip.add" => {
            let pi = idx(a, "pattern", p.patterns.len(), "pattern")?;
            let track = idx(a, "track", PLAYLIST_TRACKS, "track")?;
            let start = num(a, "bar")?.max(0.0).floor() * bar as f64;
            let len = match opt_num(a, "bars") {
                Some(b) => ((b.max(0.25)) * bar as f64).floor(),
                None => p.patterns[pi].length_ticks() as f64,
            };
            if start + len > MAX_TICKS as f64 {
                return Err(format!("the playlist ends at bar {MAX_SONG_BARS}"));
            }
            let (start, len) = (start as u32, len as u32);
            p.clips.push(Clip { track, pattern: pi, start, len, offset: 0, muted: false });
            Ok(json!({"clip": p.clips.len() - 1, "song_bars": p.song_length_ticks() / bar}))
        }
        "clip.remove" => {
            let i = idx(a, "index", p.clips.len(), "clip")?;
            p.clips.remove(i);
            Ok(json!({"clips": p.clips.len()}))
        }
        "clip.move" => {
            let i = idx(a, "index", p.clips.len(), "clip")?;
            let (new_start, new_track) = (opt_num(a, "start"), a.get("track").map(|_| idx(a, "track", PLAYLIST_TRACKS, "track")).transpose()?);
            if new_start.is_none() && new_track.is_none() {
                return Err("clip.move needs `start` (bar) or `track`".into());
            }
            let c = p.clips[i];
            let start = new_start.map_or(c.start as f64, bar_ticks);
            check_fits(start, c.len as f64)?;
            let clip = &mut p.clips[i];
            clip.start = start as u32;
            clip.track = new_track.unwrap_or(c.track);
            Ok(json!({"clip": i, "track": clip.track, "bar": clip.start / bar, "song_bars": p.song_length_ticks() / bar}))
        }
        "clip.resize" => {
            let i = idx(a, "index", p.clips.len(), "clip")?;
            if a.get("len").is_none() && a.get("offset").is_none() {
                return Err("clip.resize needs `len` (bars) or `offset` (bars)".into());
            }
            let c = p.clips[i];
            let len = opt_num(a, "len").map_or(c.len as f64, |b| (b.max(0.25) * bar as f64).floor());
            let offset = opt_num(a, "offset").map_or(c.offset as f64, |b| (b.max(0.0) * bar as f64).floor());
            if offset >= MAX_TICKS as f64 {
                return Err(format!("offset must be before bar {MAX_SONG_BARS}"));
            }
            check_fits(c.start as f64, len)?;
            let clip = &mut p.clips[i];
            clip.len = len as u32;
            clip.offset = offset as u32;
            Ok(json!({"clip": i, "bars": clip.len as f32 / bar as f32, "offset_bars": clip.offset as f32 / bar as f32, "song_bars": p.song_length_ticks() / bar}))
        }
        "clip.duplicate" => {
            let i = idx(a, "index", p.clips.len(), "clip")?;
            let c = p.clips[i];
            let start = opt_num(a, "start").map_or((c.start + c.len) as f64, bar_ticks);
            check_fits(start, c.len as f64)?;
            let copy = Clip { start: start as u32, ..c };
            p.clips.push(copy);
            Ok(json!({"clip": p.clips.len() - 1, "track": copy.track, "bar": copy.start / bar, "song_bars": p.song_length_ticks() / bar}))
        }
        "mixer.set" => {
            let i = idx(a, "insert", MIXER_TRACKS, "mixer track")?;
            // Range-check the compressor settings before anything changes, so a bad value leaves the track as it was.
            let comp_new = [
                comp_param(a, "comp_threshold", Compressor::THRESHOLD_DB)?,
                comp_param(a, "comp_ratio", Compressor::RATIO)?,
                comp_param(a, "comp_attack", Compressor::ATTACK_MS)?,
                comp_param(a, "comp_release", Compressor::RELEASE_MS)?,
                comp_param(a, "comp_makeup", Compressor::MAKEUP_DB)?,
            ];
            // A route or send that would close a loop is refused before anything changes, as the mixer window refuses it.
            let mut targets = Vec::new();
            if let Some(v) = opt_num(a, "route_to") {
                targets.push((v as i64).clamp(0, MIXER_INSERTS as i64) as usize);
            }
            if let Some(d) = a.get("send_to").and_then(Value::as_f64) {
                targets.push(d.max(0.0) as usize);
            }
            if i > 0 && i <= MIXER_INSERTS {
                for dst in targets.into_iter().filter(|&dst| dst > 0 && dst <= MIXER_INSERTS && dst != i) {
                    if link_closes_loop(&p.mixer, i, dst) {
                        return Err(format!("routing track {i} to track {dst} would make a loop"));
                    }
                }
            }
            let m = &mut p.mixer[i];
            if let Some(v) = opt_num(a, "comp") {
                m.compressor = Some(Compressor::from_legacy_amount((v as f32).clamp(0.0, 1.0)));
            }
            if comp_new.iter().any(Option::is_some) {
                let c = m.compressor.get_or_insert_with(Compressor::default);
                let [threshold, ratio, attack, release, makeup] = comp_new;
                for (slot, v) in [(&mut c.threshold_db, threshold), (&mut c.ratio, ratio), (&mut c.attack_ms, attack), (&mut c.release_ms, release), (&mut c.makeup_db, makeup)] {
                    if let Some(v) = v {
                        *slot = v;
                    }
                }
            }
            for (k, slot) in [
                ("volume", &mut m.volume),
                ("lowpass", &mut m.lowpass),
                ("delay", &mut m.delay),
                ("reverb", &mut m.reverb),
                ("drive", &mut m.drive),
                ("chorus", &mut m.chorus),
                ("send_amount", &mut m.send_amount),
            ] {
                if let Some(v) = opt_num(a, k) {
                    *slot = (v as f32).clamp(0.0, 1.0);
                }
            }
            for (k, slot) in [("eq_low", &mut m.eq_low), ("eq_mid", &mut m.eq_mid), ("eq_high", &mut m.eq_high)] {
                if let Some(v) = opt_num(a, k) {
                    *slot = (v as f32).clamp(-12.0, 12.0);
                }
            }
            if let Some(v) = opt_num(a, "stereo_sep") {
                m.stereo_sep = (v as f32).clamp(-1.0, 1.0);
            }
            if let Some(v) = opt_num(a, "pan") {
                m.pan = (v as f32).clamp(-1.0, 1.0);
            }
            if let Some(v) = a.get("mute").and_then(Value::as_bool) {
                m.mute = v;
            }
            if let Some(v) = a.get("solo").and_then(Value::as_bool) {
                m.solo = v;
            }
            if let Some(v) = opt_num(a, "route_to") {
                let dst = (v as i64).clamp(0, MIXER_INSERTS as i64) as usize;
                if i > 0 && i <= MIXER_INSERTS && dst != i {
                    m.route_to = dst;
                }
            }
            if let Some(v) = a.get("send_to") {
                if v.is_null() {
                    m.send_to = None;
                } else if let Some(d) = v.as_f64() {
                    let dst = d as i64;
                    if i > 0 && i <= MIXER_INSERTS && dst > 0 && dst <= MIXER_INSERTS as i64 && dst as usize != i {
                        m.send_to = Some(dst as usize);
                    }
                }
            }
            p.sanitize();
            let m = &p.mixer[i];
            Ok(json!({"insert": i, "name": m.name, "volume_db": fader_db(m.volume), "pan": m.pan, "mute": m.mute, "solo": m.solo, "route_to": m.route_to, "send_to": m.send_to}))
        }
        "mixer.load_fx" => {
            let i = idx(a, "insert", MIXER_TRACKS, "mixer track")?;
            let s = idx(a, "slot", FX_SLOTS, "slot")?;
            let fx = match a.get("fx").and_then(Value::as_str).unwrap_or("").to_lowercase().as_str() {
                "eq" | "3bandeq" => Some(FxKind::Eq),
                "filter" | "lowpass" => Some(FxKind::Filter),
                "drive" | "clipper" | "distortion" => Some(FxKind::Drive),
                "chorus" => Some(FxKind::Chorus),
                "delay" => Some(FxKind::Delay),
                "reverb" => Some(FxKind::Reverb),
                "compressor" | "comp" => Some(FxKind::Compressor),
                "limiter" => Some(FxKind::Limiter),
                "none" | "" => None,
                f => return Err(format!("unknown effect `{f}`")),
            };
            p.mixer[i].slots[s] = fx;
            Ok(json!({"insert": i, "slot": s, "fx": fx.map(|f| f.label())}))
        }
        "transport.metronome" => {
            p.metronome = a.get("on").and_then(Value::as_bool).ok_or("missing `on` (true or false)")?;
            Ok(json!({"metronome": p.metronome}))
        }
        "transport.count_in" => {
            let bars = num(a, "bars")?;
            let bars = COUNT_IN_BARS.iter().copied().find(|&b| f64::from(b) == bars).ok_or("bars must be 0, 1, 2 or 4")?;
            p.count_in_bars = bars;
            Ok(json!({"count_in_bars": p.count_in_bars}))
        }
        "transport.set_loop" => {
            let from = a.get("from_bar").filter(|v| !v.is_null());
            let to = a.get("to_bar").filter(|v| !v.is_null());
            let bars = match (from, to) {
                (None, None) => None,
                (Some(f), Some(t)) => {
                    let (f, t) = (bar_param(f, "from_bar")?, bar_param(t, "to_bar")?);
                    if f >= t {
                        return Err("from_bar must be before to_bar".into());
                    }
                    Some((f, t))
                }
                _ => return Err("give both `from_bar` and `to_bar`, or neither to clear the loop".into()),
            };
            p.loop_range = bars.map(|(f, t)| (f * BAR_TICKS, t * BAR_TICKS));
            Ok(json!({"from_bar": bars.map(|b| b.0), "to_bar": bars.map(|b| b.1)}))
        }
        "song.export_wav" => {
            let path = a.get("path").and_then(Value::as_str).ok_or("missing `path`")?;
            if p.clips.is_empty() {
                return Err("the playlist is empty: add clips first".into());
            }
            let opts = export_options(p, a)?;
            let info = crate::engine::export_wav_with(p, std::path::Path::new(path), &opts).map_err(|e| e.to_string())?;
            let song_end = p.song_length_ticks();
            let (from, to) = opts.range.map_or((0, song_end), |(f, t)| (f, t.min(song_end)));
            let bar = f64::from(BAR_TICKS);
            Ok(json!({
                "path": path,
                "seconds": info.seconds,
                "measured_bpm": info.measured_bpm,
                "from_bar": f64::from(from) / bar,
                "to_bar": f64::from(to) / bar,
                "sample_rate": opts.sample_rate,
                "bits": opts.bits,
            }))
        }
        _ => Err(format!("unknown command `{id}` (list them with `list`)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_ok(p: &mut Project, id: &str, params: Value) -> Value {
        run(p, id, &params).unwrap_or_else(|e| panic!("{id} {params} failed: {e}"))
    }

    fn run_err(p: &mut Project, id: &str, params: Value) -> String {
        match run(p, id, &params) {
            Ok(v) => panic!("{id} {params} should have failed, returned {v}"),
            Err(e) => e,
        }
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("beatcraft-test-{}-{name}", std::process::id()))
    }

    #[test]
    fn only_export_takes_a_path() {
        for c in COMMANDS.iter().filter(|c| c.id != "song.export_wav") {
            assert!(!c.params.contains("path"), "{} takes a path: add it to the MCP file-access check", c.id);
        }
    }

    #[test]
    fn every_listed_command_is_known() {
        for c in COMMANDS {
            let mut p = Project::demo();
            if let Err(e) = run(&mut p, c.id, &json!({})) {
                assert!(!e.contains("unknown command"), "{}: {e}", c.id);
            }
        }
        let e = run_err(&mut Project::demo(), "no.such.command", json!({}));
        assert!(e.contains("unknown command"), "{e}");
    }

    #[test]
    fn list_json_describes_every_command() {
        let v = list_json();
        let list = v.as_array().unwrap();
        assert_eq!(list.len(), COMMANDS.len());
        for c in list {
            for k in ["id", "params", "help"] {
                assert!(c[k].as_str().is_some_and(|s| !s.is_empty()), "{c}");
            }
        }
    }

    #[test]
    fn project_level_commands() {
        let mut p = Project::empty();
        run_ok(&mut p, "project.set_tempo", json!({"bpm": 5}));
        assert_eq!(p.tempo, TEMPO_MIN);
        run_ok(&mut p, "project.set_tempo", json!({"bpm": 9999}));
        assert_eq!(p.tempo, TEMPO_MAX);
        assert!(run_err(&mut p, "project.set_tempo", json!({})).contains("bpm"));
        run_ok(&mut p, "project.set_swing", json!({"amount": 0.126}));
        assert_eq!(p.swing, 0.13);
        run_ok(&mut p, "project.rename", json!({"name": "Night"}));
        assert_eq!(p.name, "Night");
        run_ok(&mut p, "project.new", json!({"template": "demo"}));
        assert!(!p.clips.is_empty());
        assert!(run_err(&mut p, "project.new", json!({"template": "weird"})).contains("unknown template"));
    }

    #[test]
    fn channel_commands() {
        let mut p = Project::empty();
        for name in ["bass", "Sub bass", "open-hat", "OpenHat", "KEYS"] {
            run_ok(&mut p, "channel.add", json!({"kind": name}));
        }
        for k in InstKind::ALL {
            for name in [format!("{k:?}"), k.label().to_string()] {
                let r = run_ok(&mut p, "channel.add", json!({"kind": name}));
                assert_eq!(p.channels[r["channel"].as_u64().unwrap() as usize].kind, k, "{name}");
            }
        }
        assert!(run_err(&mut p, "channel.add", json!({"kind": "banjo"})).contains("unknown instrument"));
        assert!(run_err(&mut p, "channel.remove", json!({"channel": 99})).contains("doesn't exist"));
        run_ok(&mut p, "channel.set", json!({"channel": 0, "volume": 5, "pan": -3, "pitch": 99, "insert": 999, "name": "Boom"}));
        let c = &p.channels[0];
        assert_eq!((c.volume, c.pan, c.pitch, c.insert), (1.0, -1.0, 24.0, MIXER_INSERTS));
        assert_eq!(c.name, "Boom");
        while p.channels.len() > 1 {
            run_ok(&mut p, "channel.remove", json!({"channel": 0}));
        }
        assert!(run_err(&mut p, "channel.remove", json!({"channel": 0})).contains("at least one"));
    }

    #[test]
    fn pattern_commands() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "pattern.add", json!({"name": "Verse"}));
        assert_eq!(r["pattern"], json!(1));
        assert_eq!(p.patterns[1].name, "Verse");
        for bad in [0, 8, 48, 128] {
            run_err(&mut p, "pattern.set_steps", json!({"pattern": 0, "count": bad}));
        }
        for n in [32, 64, 16] {
            run_ok(&mut p, "pattern.set_steps", json!({"pattern": 0, "count": n}));
            assert!(p.patterns[0].data.iter().all(|d| d.steps.len() == n));
        }
    }

    #[test]
    fn b3_pattern_add_at_the_limit_errors_and_keeps_names() {
        let mut p = Project::empty();
        while p.patterns.len() < MAX_PATTERNS {
            p.add_pattern();
        }
        let before: Vec<String> = p.patterns.iter().map(|x| x.name.clone()).collect();
        let err = run_err(&mut p, "pattern.add", json!({"name": "Overwrite"}));
        assert!(err.contains("at most"), "{err}");
        let after: Vec<String> = p.patterns.iter().map(|x| x.name.clone()).collect();
        assert_eq!(before, after);
    }

    #[test]
    fn step_commands() {
        let mut p = Project::empty();
        run_ok(&mut p, "step.set", json!({"pattern": 0, "channel": 0, "step": 3}));
        assert!((p.patterns[0].data[0].steps[3] - 0.8).abs() < 1e-6);
        let r = run_ok(&mut p, "step.set", json!({"pattern": 0, "channel": 0, "step": 3, "velocity": 0}));
        assert_eq!(r["lit_steps"], json!([]));
        assert!(run_err(&mut p, "step.set", json!({"pattern": 0, "channel": 0, "step": 16})).contains("doesn't exist"));
        let r = run_ok(&mut p, "step.fill", json!({"pattern": 0, "channel": 1, "every": 4, "offset": 2}));
        assert_eq!(r["lit_steps"], json!([2, 6, 10, 14]));
    }

    #[test]
    fn b1_note_add_far_past_the_end_is_an_error() {
        let mut p = Project::empty();
        let err = run_err(&mut p, "note.add", json!({"pattern": 0, "channel": 0, "key": 60, "start_step": 1e12}));
        assert!(err.contains("bar 1000"), "{err}");
        assert!(p.patterns[0].data[0].notes.is_empty());
    }

    #[test]
    fn note_commands() {
        let mut p = Project::empty();
        assert!(run_err(&mut p, "note.add", json!({"pattern": 0, "channel": 0, "key": 128, "start_step": 0})).contains("key"));
        run_ok(&mut p, "note.add", json!({"pattern": 0, "channel": 0, "key": 60, "start_step": 0}));
        let n = p.patterns[0].data[0].notes[0];
        assert_eq!((n.len, n.vel), (24, 0.8));
        let r = run_ok(&mut p, "note.add", json!({"pattern": 0, "channel": 0, "key": 60, "start_step": 16, "length_steps": 16}));
        assert_eq!(r["pattern_bars"], json!(2.0));
        run_ok(&mut p, "step.set", json!({"pattern": 0, "channel": 0, "step": 1}));
        run_ok(&mut p, "note.clear", json!({"pattern": 0, "channel": 0}));
        let d = &p.patterns[0].data[0];
        assert!(d.notes.is_empty() && d.steps.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn info_reports_fractional_pattern_bars() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "note.add", json!({"pattern": 0, "channel": 0, "key": 60, "start_step": 16}));
        assert_eq!(r["pattern_bars"], json!(1.25));
        assert_eq!(info(&p)["patterns"][0]["bars"], json!(1.25));
    }

    #[test]
    fn note_clear_survives_short_pattern_data() {
        let mut p = Project::empty();
        p.channels.push(Channel::new(InstKind::Tom, 5));
        run_ok(&mut p, "note.clear", json!({"pattern": 0, "channel": 4}));
    }

    #[test]
    fn b2_clip_add_far_past_the_end_is_an_error() {
        let mut p = Project::empty();
        let err = run_err(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 1e9}));
        assert!(err.contains("bar 1000"), "{err}");
        assert!(p.clips.is_empty());
    }

    #[test]
    fn clip_commands() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 2}));
        assert_eq!((p.clips[0].start, p.clips[0].len), (768, 384));
        assert_eq!(r["song_bars"], json!(3));
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 1, "bar": 0, "bars": 0.1}));
        assert_eq!(p.clips[1].len, 96);
        assert!(run_err(&mut p, "clip.add", json!({"pattern": 0, "track": 500, "bar": 0})).contains("doesn't exist"));
        run_ok(&mut p, "clip.remove", json!({"index": 0}));
        assert_eq!(p.clips.len(), 1);
        run_err(&mut p, "clip.remove", json!({"index": 5}));
    }

    #[test]
    fn clip_move_resize_and_duplicate() {
        let mut p = Project::empty();
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 0, "bars": 2}));

        let r = run_ok(&mut p, "clip.move", json!({"index": 0, "start": 4, "track": 3}));
        assert_eq!((p.clips[0].start, p.clips[0].track), (4 * BAR_TICKS, 3));
        assert_eq!((r["bar"].clone(), r["track"].clone()), (json!(4), json!(3)));
        run_ok(&mut p, "clip.move", json!({"index": 0, "track": 1}));
        assert_eq!((p.clips[0].start, p.clips[0].track), (4 * BAR_TICKS, 1), "start is kept when only track is given");
        assert!(run_err(&mut p, "clip.move", json!({"index": 0})).contains("`start` (bar) or `track`"));
        assert!(run_err(&mut p, "clip.move", json!({"index": 0, "track": 500})).contains("doesn't exist"));
        assert!(run_err(&mut p, "clip.move", json!({"index": 0, "start": 1e9})).contains("bar 1000"));
        assert!(run_err(&mut p, "clip.move", json!({"index": 4, "start": 0})).contains("doesn't exist"));
        assert_eq!((p.clips[0].start, p.clips[0].track), (4 * BAR_TICKS, 1), "a refused move changes nothing");

        run_ok(&mut p, "clip.resize", json!({"index": 0, "len": 0.1}));
        assert_eq!(p.clips[0].len, BAR_TICKS / 4, "length is raised to a quarter bar");
        let r = run_ok(&mut p, "clip.resize", json!({"index": 0, "len": 1.5, "offset": 0.5}));
        assert_eq!((p.clips[0].len, p.clips[0].offset), (BAR_TICKS * 3 / 2, BAR_TICKS / 2));
        assert_eq!(r["bars"], json!(1.5));
        run_ok(&mut p, "clip.resize", json!({"index": 0, "offset": 1}));
        assert_eq!((p.clips[0].len, p.clips[0].offset), (BAR_TICKS * 3 / 2, BAR_TICKS), "a length left out is kept");
        assert!(run_err(&mut p, "clip.resize", json!({"index": 0})).contains("`len` (bars) or `offset`"));
        assert!(run_err(&mut p, "clip.resize", json!({"index": 0, "len": 1e9})).contains("bar 1000"));
        assert!(run_err(&mut p, "clip.resize", json!({"index": 0, "offset": 1e9})).contains("before bar 1000"));
        assert_eq!((p.clips[0].len, p.clips[0].offset), (BAR_TICKS * 3 / 2, BAR_TICKS), "a refused resize changes nothing");

        let r = run_ok(&mut p, "clip.duplicate", json!({"index": 0}));
        let (orig, copy) = (p.clips[0], p.clips[1]);
        assert_eq!(copy.start, orig.start + orig.len, "default start is right after the clip");
        assert_eq!((copy.track, copy.pattern, copy.len, copy.offset), (orig.track, orig.pattern, orig.len, orig.offset));
        assert_eq!(r["clip"], json!(1));
        run_ok(&mut p, "clip.duplicate", json!({"index": 0, "start": 0}));
        assert_eq!(p.clips[2].start, 0);
        assert!(run_err(&mut p, "clip.duplicate", json!({"index": 0, "start": 1e9})).contains("bar 1000"));
        assert!(run_err(&mut p, "clip.duplicate", json!({"index": 9})).contains("doesn't exist"));
        assert_eq!(p.clips.len(), 3, "a refused duplicate adds nothing");

        p.clips[0].start = MAX_TICKS - BAR_TICKS;
        p.clips[0].len = BAR_TICKS;
        assert!(run_err(&mut p, "clip.duplicate", json!({"index": 0})).contains("bar 1000"), "no room after the last bar");
    }

    #[test]
    fn pattern_clone_rename_and_remove() {
        let mut p = Project::empty();
        run_ok(&mut p, "pattern.add", json!({"name": "Verse"}));
        run_ok(&mut p, "step.set", json!({"pattern": 1, "channel": 0, "step": 5}));
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 0}));
        run_ok(&mut p, "clip.add", json!({"pattern": 1, "track": 1, "bar": 0}));
        run_ok(&mut p, "clip.add", json!({"pattern": 1, "track": 2, "bar": 1}));
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 3, "bar": 2}));

        let r = run_ok(&mut p, "pattern.clone", json!({"index": 1}));
        assert_eq!(r["pattern"], json!(2));
        assert_eq!(p.patterns[2].name, "Verse copy");
        assert_eq!(p.patterns[2].data[0].steps[5], 0.8, "the copy keeps the steps");
        assert!(run_err(&mut p, "pattern.clone", json!({"index": 9})).contains("doesn't exist"));

        run_ok(&mut p, "pattern.rename", json!({"index": 2, "name": "  Chorus  "}));
        assert_eq!(p.patterns[2].name, "Chorus");
        assert!(run_err(&mut p, "pattern.rename", json!({"index": 2, "name": "   "})).contains("can't be empty"));
        assert!(run_err(&mut p, "pattern.rename", json!({"index": 2})).contains("`name`"));
        assert!(run_err(&mut p, "pattern.rename", json!({"index": 7, "name": "X"})).contains("doesn't exist"));
        assert_eq!(p.patterns[2].name, "Chorus", "refused renames change nothing");

        run_ok(&mut p, "clip.add", json!({"pattern": 2, "track": 4, "bar": 3}));
        let r = run_ok(&mut p, "pattern.remove", json!({"index": 1}));
        assert_eq!((r["patterns"].clone(), r["clips_removed"].clone()), (json!(2), json!(2)));
        assert_eq!(p.clips.len(), 3);
        assert_eq!(
            (p.clips[0].pattern, p.clips[1].pattern, p.clips[2].pattern, p.clips[2].track),
            (0, 0, 1, 4),
            "clips of the removed pattern go; later clips move down one pattern index"
        );
        assert!(run_err(&mut p, "pattern.remove", json!({"index": 5})).contains("doesn't exist"));

        run_ok(&mut p, "pattern.remove", json!({"index": 0}));
        assert_eq!(p.patterns.len(), 1);
        assert!(run_err(&mut p, "pattern.remove", json!({"index": 0})).contains("at least one"));
        assert_eq!(p.patterns.len(), 1);

        let mut full = Project::empty();
        while full.patterns.len() < MAX_PATTERNS {
            full.add_pattern();
        }
        assert!(run_err(&mut full, "pattern.clone", json!({"index": 0})).contains("at most"));
    }

    #[test]
    fn mixer_commands() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "mixer.set", json!({"insert": 1, "volume": 0.8, "pan": 4, "reverb": 7}));
        assert!(r["volume_db"].as_f64().unwrap().abs() < 0.05);
        assert_eq!((p.mixer[1].pan, p.mixer[1].reverb), (1.0, 1.0));
        for (name, kind) in [("filter", FxKind::Filter), ("delay", FxKind::Delay), ("reverb", FxKind::Reverb), ("limiter", FxKind::Limiter)] {
            run_ok(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 3, "fx": name}));
            assert_eq!(p.mixer[2].slots[3], Some(kind));
        }
        run_ok(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 3, "fx": "none"}));
        assert_eq!(p.mixer[2].slots[3], None);
        assert!(run_err(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 3, "fx": "phaser"})).contains("unknown effect"));
        run_err(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 10, "fx": "delay"}));
    }

    #[test]
    fn mixer_effect_and_routing_commands() {
        let mut p = Project::empty();
        // EQ bands clamp to plus or minus 12 dB, drive, chorus and send level to 0..1, stereo to -1..1
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "eq_low": 20, "eq_mid": -3, "eq_high": -20, "drive": 2, "chorus": 0.4, "stereo_sep": -2, "send_amount": 0.7}));
        let m = &p.mixer[1];
        assert_eq!((m.eq_low, m.eq_mid, m.eq_high), (12.0, -3.0, -12.0));
        assert_eq!((m.drive, m.chorus, m.stereo_sep), (1.0, 0.4, -1.0));
        assert!((m.send_amount - 0.7).abs() < 1e-6);
        // a route and a send are set and cleared; master (0) takes a route
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "route_to": 2}));
        assert_eq!(p.mixer[1].route_to, 2);
        run_ok(&mut p, "mixer.set", json!({"insert": 2, "send_to": 3}));
        assert_eq!(p.mixer[2].send_to, Some(3));
        run_ok(&mut p, "mixer.set", json!({"insert": 2, "send_to": null}));
        assert_eq!(p.mixer[2].send_to, None);
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "route_to": 0}));
        assert_eq!(p.mixer[1].route_to, 0);
        // a loop is refused and changes nothing: 1 -> 2 already, so 2 -> 1 (route or send) would close it
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "route_to": 2}));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 2, "route_to": 1})).contains("would make a loop"));
        assert_eq!(p.mixer[2].route_to, 0);
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 2, "send_to": 1})).contains("would make a loop"));
        assert_eq!(p.mixer[2].send_to, None);
    }

    #[test]
    fn mixer_compressor_commands() {
        let mut p = Project::empty();
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "comp_threshold": -30, "comp_ratio": 8, "comp_attack": 10, "comp_release": 250, "comp_makeup": 3}));
        let c = p.mixer[1].compressor.unwrap();
        assert_eq!((c.threshold_db, c.ratio, c.attack_ms, c.release_ms, c.makeup_db), (-30.0, 8.0, 10.0, 250.0, 3.0));
        // Only the settings named in a call change.
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "comp_ratio": 2}));
        let c = p.mixer[1].compressor.unwrap();
        assert_eq!((c.threshold_db, c.ratio), (-30.0, 2.0));
        // Each setting is range-checked at its ends.
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "comp_threshold": -60, "comp_ratio": 20, "comp_attack": 0.1, "comp_release": 1000, "comp_makeup": 24}));
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "comp_threshold": 0, "comp_ratio": 1, "comp_attack": 200, "comp_release": 5, "comp_makeup": 0}));
        // Out of range is an error, and the whole call changes nothing.
        let before = p.mixer[1].compressor;
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 1, "comp_threshold": -18, "comp_ratio": 0.5})).contains("comp_ratio"));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 1, "comp_threshold": 1})).contains("comp_threshold"));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 1, "comp_attack": 0.05})).contains("comp_attack"));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 1, "comp_release": 4})).contains("comp_release"));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 1, "comp_makeup": 25})).contains("comp_makeup"));
        assert_eq!(p.mixer[1].compressor, before);
        // The old `comp` amount still works and sets all five settings from the amount.
        run_ok(&mut p, "mixer.set", json!({"insert": 2, "comp": 0.6}));
        assert_eq!(p.mixer[2].compressor, Some(Compressor::from_legacy_amount(0.6)));
        run_ok(&mut p, "mixer.set", json!({"insert": 2, "comp": 0}));
        assert_eq!(p.mixer[2].compressor.unwrap().ratio, 1.0);
        // The compressor settings can be set on Master too, and survive a sanitize.
        run_ok(&mut p, "mixer.set", json!({"insert": 0, "comp_ratio": 6}));
        p.sanitize();
        assert_eq!(p.mixer[0].compressor.unwrap().ratio, 6.0);
    }

    #[test]
    fn transport_commands() {
        let mut p = Project::empty();
        run_ok(&mut p, "transport.metronome", json!({"on": true}));
        assert!(p.metronome);
        assert_eq!(info(&p)["metronome"], json!(true));
        assert!(run_err(&mut p, "transport.metronome", json!({})).contains("`on`"));
        assert!(run_err(&mut p, "transport.metronome", json!({"on": "yes"})).contains("`on`"));
        run_ok(&mut p, "transport.metronome", json!({"on": false}));
        assert!(!p.metronome);
        for bars in [1, 2, 4] {
            let r = run_ok(&mut p, "transport.count_in", json!({"bars": bars}));
            assert_eq!((p.count_in_bars, &r["count_in_bars"]), (bars, &json!(bars)));
        }
        run_ok(&mut p, "transport.count_in", json!({"bars": 0}));
        assert_eq!(info(&p)["count_in_bars"], json!(0));
        for bad in [json!({"bars": 3}), json!({"bars": 8}), json!({"bars": -1}), json!({"bars": 1.5}), json!({})] {
            let e = run_err(&mut p, "transport.count_in", bad.clone());
            assert!(e.contains("bars"), "{bad}: {e}");
        }
        assert_eq!(p.count_in_bars, 0, "a refused value changes nothing");
    }

    #[test]
    fn export_wav_command() {
        let mut p = Project::empty();
        let path = temp_path("export.wav");
        let path_str = path.to_str().unwrap();
        assert!(run_err(&mut p, "song.export_wav", json!({"path": path_str})).contains("empty"));
        p.patterns[0].data[0].steps[0] = 1.0;
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 0}));
        let r = run_ok(&mut p, "song.export_wav", json!({"path": path_str}));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let u16_at = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
        let u32_at = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!((u16_at(20), u16_at(22), u32_at(24), u16_at(34)), (1, 2, 44100, 16));
        assert_eq!(u32_at(40) as usize, bytes.len() - 44);
        assert_eq!(r["measured_bpm"], json!(140.0));
    }

    #[test]
    fn transport_set_loop() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "transport.set_loop", json!({"from_bar": 1, "to_bar": 3}));
        assert_eq!(p.loop_range, Some((BAR_TICKS, 3 * BAR_TICKS)));
        assert_eq!((&r["from_bar"], &r["to_bar"]), (&json!(1), &json!(3)));
        let bad = [
            json!({"from_bar": 3, "to_bar": 3}),
            json!({"from_bar": 4, "to_bar": 2}),
            json!({"from_bar": 1.5, "to_bar": 2}),
            json!({"from_bar": -1, "to_bar": 2}),
            json!({"from_bar": 0, "to_bar": MAX_SONG_BARS + 1}),
            json!({"from_bar": 0}),
            json!({"to_bar": 2}),
        ];
        for b in bad {
            let e = run_err(&mut p, "transport.set_loop", b.clone());
            assert!(e.contains("bar") || e.contains("from_bar"), "{b}: {e}");
        }
        assert_eq!(p.loop_range, Some((BAR_TICKS, 3 * BAR_TICKS)), "a refused value changes nothing");
        run_ok(&mut p, "transport.set_loop", json!({"from_bar": 0, "to_bar": MAX_SONG_BARS}));
        assert_eq!(p.loop_range, Some((0, MAX_TICKS)));
        let r = run_ok(&mut p, "transport.set_loop", json!({"from_bar": null, "to_bar": null}));
        assert_eq!((p.loop_range, &r["from_bar"]), (None, &json!(null)));
        run_ok(&mut p, "transport.set_loop", json!({}));
        assert_eq!(p.loop_range, None);
    }

    #[test]
    fn export_options_from_the_command() {
        let mut p = Project::empty();
        p.patterns[0].data[0].steps[0] = 1.0;
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 0, "bars": 4}));
        let path = temp_path("export-opts.wav");
        let ps = path.to_str().unwrap();
        assert!(run_err(&mut p, "song.export_wav", json!({"path": ps, "use_loop": true})).contains("transport.set_loop"));
        assert!(run_err(&mut p, "song.export_wav", json!({"path": ps, "sample_rate": 22050})).contains("sample_rate"));
        assert!(run_err(&mut p, "song.export_wav", json!({"path": ps, "bits": 32})).contains("bits"));
        assert!(run_err(&mut p, "song.export_wav", json!({"path": ps, "use_loop": "yes"})).contains("use_loop"));
        assert!(run_err(&mut p, "song.export_wav", json!({"path": ps, "from_bar": 2, "to_bar": 1})).contains("before"));
        assert!(run_err(&mut p, "song.export_wav", json!({"path": ps, "use_loop": true, "from_bar": 0})).contains("not both"));
        assert!(!path.exists(), "refused exports write no file");
        run_ok(&mut p, "transport.set_loop", json!({"from_bar": 1, "to_bar": 3}));
        let r = run_ok(&mut p, "song.export_wav", json!({"path": ps, "use_loop": true, "sample_rate": 48000, "bits": 24}));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let u16_at = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
        let u32_at = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        assert_eq!((u16_at(20), u16_at(22), u32_at(24), u32_at(28), u16_at(32), u16_at(34)), (1, 2, 48000, 288_000, 6, 24));
        // bars 1 to 3 at 48 kHz is 164571 frames (rounded to whole frames at each bar line), plus the 2 s tail
        assert_eq!(u32_at(40) as usize, (164_571 + 96_000) * 6);
        assert_eq!((&r["from_bar"], &r["to_bar"], &r["sample_rate"], &r["bits"]), (&json!(1.0), &json!(3.0), &json!(48000), &json!(24)));
        let r = run_ok(&mut p, "song.export_wav", json!({"path": ps, "from_bar": 1, "to_bar": 2}));
        assert_eq!((&r["from_bar"], &r["to_bar"], &r["sample_rate"]), (&json!(1.0), &json!(2.0), &json!(44100)));
        std::fs::remove_file(&path).unwrap();
    }
}
