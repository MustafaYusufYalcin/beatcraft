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
    CommandSpec { id: "channel.add", params: "{kind: Kick|Snare|Clap|HiHat|OpenHat|Tom|Bass|Sub808|Lead|Pad|Pluck|Keys|Bell|Sampler}", help: "Add an instrument channel; returns its index." },
    CommandSpec { id: "channel.remove", params: "{channel}", help: "Remove a channel." },
    CommandSpec { id: "channel.set", params: "{channel, name?, volume?: 0..1, pan?: -1..1, pitch?: semitones, mute?, solo?, insert?: 0..125, root_key?: 0..127, lfo_rate?: 0.05..20 Hz, lfo_amount?: 0..1, lfo_target?: pitch|cutoff}", help: "Change a channel's settings. While any channel is soloed, only soloed channels play. lfo_amount 0 turns the LFO off; root_key needs a loaded sample." },
    CommandSpec { id: "channel.clone", params: "{channel}", help: "Copy a channel's instrument, sound and mixer track (not its steps or notes) to just below it; returns its index." },
    CommandSpec { id: "channel.move", params: "{channel, to}", help: "Move a channel to another position in the rack; its steps and notes move with it in every pattern." },
    CommandSpec { id: "channel.load_sample", params: "{channel, path, root_key?: 0..127 (default 60 = C5)}", help: "Load a WAV file (PCM 8/16/24/32-bit or float, mono or stereo) and make the channel a Sampler. The project saves the path, not the audio." },
    CommandSpec { id: "pattern.add", params: "{name?}", help: "Add a pattern; returns its index." },
    CommandSpec { id: "pattern.set_steps", params: "{pattern, count: 16|32|64}", help: "Set how many steps a pattern shows." },
    CommandSpec { id: "pattern.clone", params: "{index}", help: "Copy a pattern to the end as \"<name> copy\"; returns its index." },
    CommandSpec { id: "pattern.rename", params: "{index, name}", help: "Rename a pattern." },
    CommandSpec { id: "pattern.remove", params: "{index}", help: "Remove a pattern and the playlist clips that use it." },
    CommandSpec { id: "step.set", params: "{pattern, channel, step, velocity?: 0..1}", help: "Light a step (velocity 0 clears it; default 0.8)." },
    CommandSpec { id: "step.fill", params: "{pattern, channel, every, offset?, velocity?}", help: "Light every Nth step, clearing the others." },
    CommandSpec {
        id: "step.set_param",
        params: "{pattern, channel, param: pitch|pan|shift, value, step?, from?, to?}",
        help: "Set a per-step value on one step or a range (default all): pitch -12..12 semitones, pan -1..1, shift 0..0.95 of a step. Clamped.",
    },
    CommandSpec { id: "note.add", params: "{pattern, channel, key: 0..127, start_step, length_steps?, velocity?}", help: "Add a piano-roll note (60 = C5)." },
    CommandSpec { id: "note.clear", params: "{pattern, channel}", help: "Remove all notes and steps of a channel in a pattern." },
    CommandSpec { id: "clip.add", params: "{pattern, track, bar, bars?}", help: "Place a pattern on the playlist (bars counted from 0)." },
    CommandSpec { id: "clip.remove", params: "{index}", help: "Remove a playlist clip." },
    CommandSpec { id: "clip.move", params: "{index, start?: bar, track?}", help: "Move a playlist clip to another bar and/or track." },
    CommandSpec { id: "clip.resize", params: "{index, len?: bars, offset?: bars}", help: "Change a clip's length and/or its start inside the pattern." },
    CommandSpec { id: "clip.duplicate", params: "{index, start?: bar}", help: "Copy a playlist clip (same pattern and track) to start right after it, or at bar start." },
    CommandSpec { id: "clip.set", params: "{index, muted: true|false}", help: "Mute or unmute a playlist clip; a muted clip stays in place but is silent in playback and export." },
    CommandSpec { id: "track.set", params: "{track, mute?, solo?, name?}", help: "Mute, solo or rename a playlist track. While any track is soloed, only soloed tracks play." },
    CommandSpec {
        id: "automation.add",
        params: "{track, bar, bars?: 4, target: master.volume|tempo|channel.<n>.volume|channel.<n>.pan|channel.<n>.cutoff|mixer.<n>.volume}",
        help: "Place an automation clip on a playlist track; its curve starts flat at the target's current value. Returns its index.",
    },
    CommandSpec {
        id: "automation.set_points",
        params: "{clip, points: [{tick, value: 0..1, shape?: linear|hold|smooth}, ...]}",
        help: "Replace an automation clip's curve. Ticks count from the clip's start (96 per beat, up to its length). A point's shape is how the segment that starts there reaches the next point: a straight line (default, and the [tick, value] pair form), a hold that jumps at the next point, or a smooth ease. Returns the clip with every point's shape.",
    },
    CommandSpec { id: "automation.remove", params: "{clip}", help: "Remove an automation clip." },
    CommandSpec { id: "mixer.set", params: "{insert, volume?: 0..1, pan?, mute?, solo?, lowpass?, delay?, reverb?, eq_low?, eq_mid?, eq_high?, drive?, chorus?, phaser?: 0..1, flanger?: 0..1, gate_threshold?: -80..0 (dB), invert?: true|false, comp?, comp_threshold?, comp_ratio?, comp_attack?, comp_release?, comp_makeup?, comp_sidechain?: insert|null, stereo_sep?, route_to?, send_to?, send_amount?}", help: "Change a mixer track (0 = Master). phaser and flanger are the effect amounts, gate_threshold the noise gate threshold in dB and invert flips the track's polarity; the first three only sound while their effect is loaded in a slot. The reply includes those four values." },
    CommandSpec { id: "mixer.load_fx", params: "{insert, slot: 0..9, fx: eq|filter|drive|chorus|delay|reverb|compressor|limiter|phaser|flanger|gate|none}", help: "Load an effect into a mixer slot." },
    CommandSpec { id: "transport.metronome", params: "{on: true|false}", help: "Turn the metronome click on or off for live playback (saved with the project)." },
    CommandSpec { id: "transport.count_in", params: "{bars: 0|1|2|4}", help: "Set the count-in before live playback: clicks for that many bars (0 = off). Not used in exports." },
    CommandSpec { id: "transport.set_loop", params: "{from_bar?, to_bar?}", help: "Set the loop range in bars (to_bar is exclusive); both absent or null clears it. The same range as the playlist ruler." },
    CommandSpec { id: "marker.add", params: "{bar, name?}", help: "Add a named time marker at a bar (counted from 0); returns its index. Markers stay sorted by bar." },
    CommandSpec { id: "marker.rename", params: "{index, name}", help: "Rename a time marker." },
    CommandSpec { id: "marker.move", params: "{index, bar}", help: "Move a time marker to another bar; returns its new index." },
    CommandSpec { id: "marker.remove", params: "{index}", help: "Remove a time marker." },
    CommandSpec { id: "song.export_wav", params: "{path, from_bar?, to_bar?, use_loop?: true|false, sample_rate?: 44100|48000, bits?: 16|24}", help: "Render the song to a stereo WAV file: the whole song (default), a range of bars or the loop range. Default 44.1 kHz, 16-bit." },
    CommandSpec { id: "song.export_midi", params: "{path, pattern?}", help: "Write the song (or one pattern) as a type 1 Standard MIDI File at 96 PPQ: a tempo track (with tempo automation, a tempo change wherever it moves), then one track per channel. Lit steps are written as the sequencer plays them: root key plus the step's pitch (drums keep the root key) and delayed by its shift. Muted and un-soloed channels and tracks are left out; swing is not written." },
    CommandSpec { id: "song.import_midi", params: "{path, set_tempo?: true|false}", help: "Read a type 0 or 1 MIDI file into a new pattern, adding one channel per track and MIDI channel with notes. Only notes are read; set_tempo also takes the file's first tempo." },
];

/// The commands that read or write a file through `path`, and whether they write it. The MCP
/// server checks these paths against its read and write roots.
pub const PATH_COMMANDS: &[(&str, bool)] = &[("song.export_wav", true), ("song.export_midi", true), ("song.import_midi", false), ("channel.load_sample", false)];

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

/// An optional number that must lie in `lo..=hi`.
fn range_param(p: &Value, key: &str, lo: f32, hi: f32) -> Result<Option<f32>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(x) if (x as f32) >= lo && (x as f32) <= hi => Ok(Some(x as f32)),
            _ => Err(format!("`{key}` must be a number from {lo} to {hi}")),
        },
    }
}

/// The optional `root_key` of a sample: a whole number from 0 to 127.
fn root_key_param(p: &Value) -> Result<Option<u8>, String> {
    match p.get("root_key") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().filter(|k| *k <= 127).map(|k| Some(k as u8)).ok_or_else(|| "`root_key` must be a whole number from 0 to 127 (60 = C5)".into()),
    }
}

fn lfo_target_of(s: &str) -> Result<LfoTarget, String> {
    LfoTarget::ALL.iter().copied().find(|t| t.label().eq_ignore_ascii_case(s.trim())).ok_or_else(|| format!("unknown lfo_target `{s}` (pitch or cutoff)"))
}

/// What a channel's sample slot holds, for command results: `null` when it has none.
fn sample_json(c: &Channel) -> Value {
    match &c.sample {
        None => Value::Null,
        Some(s) => json!({
            "path": s.path, "file": s.file_name(), "root_key": s.root_key, "root_name": key_name(s.root_key),
            "loaded": s.audio.is_some(), "error": s.error,
            "frames": s.audio.as_ref().map(|a| a.frames()), "rate": s.audio.as_ref().map(|a| a.rate),
            "stereo": s.audio.as_ref().map(|a| a.stereo), "seconds": s.audio.as_ref().map(|a| a.seconds()),
        }),
    }
}

fn kind_of(s: &str) -> Result<InstKind, String> {
    let s = s.to_lowercase().replace([' ', '-', '_'], "");
    InstKind::ALL
        .iter()
        .copied()
        .find(|k| format!("{k:?}").to_lowercase() == s || k.label().to_lowercase().replace([' ', '-', '_'], "") == s)
        .ok_or_else(|| format!("unknown instrument `{s}`"))
}

/// The playlist tracks that differ from a new project's: renamed, muted or soloed.
fn track_summary(p: &Project) -> Vec<Value> {
    (0..PLAYLIST_TRACKS)
        .filter_map(|t| {
            let name = p.track_names.get(t).cloned().unwrap_or_default();
            let mute = p.track_mutes.get(t).copied().unwrap_or(false);
            let solo = p.track_solos.get(t).copied().unwrap_or(false);
            (mute || solo || name != format!("Track {}", t + 1)).then(|| json!({"index": t, "name": name, "mute": mute, "solo": solo}))
        })
        .collect()
}

/// An optional boolean parameter: absent or null is `None`, anything but true or false is an error.
fn opt_bool(p: &Value, k: &str) -> Result<Option<bool>, String> {
    match p.get(k).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v.as_bool().map(Some).ok_or_else(|| format!("`{k}` must be true or false")),
    }
}

pub fn info(p: &Project) -> Value {
    let bar = STEPS_PER_BAR * STEP_TICKS;
    json!({
        "name": p.name, "tempo": p.tempo, "swing": p.swing,
        "metronome": p.metronome, "count_in_bars": p.count_in_bars,
        "channels": p.channels.iter().enumerate().map(|(i, c)| {
            let mut v = json!({"index": i, "name": c.name, "kind": format!("{:?}", c.kind), "volume": c.volume, "pan": c.pan, "mute": c.mute, "solo": c.solo, "insert": c.insert});
            if c.sample.is_some() {
                v["sample"] = sample_json(c);
            }
            v
        }).collect::<Vec<_>>(),
        "patterns": p.patterns.iter().enumerate().map(|(i, pt)| json!({
            "index": i, "name": pt.name, "steps": pt.steps, "bars": pt.length_ticks() as f32 / bar as f32,
            "lit_steps": pt.data.iter().map(|d| d.steps.iter().filter(|v| **v > 0.0).count()).sum::<usize>(),
            "notes": pt.data.iter().map(|d| d.notes.len()).sum::<usize>(),
        })).collect::<Vec<_>>(),
        "clips": p.clips.iter().enumerate().map(|(i, c)| json!({"index": i, "pattern": c.pattern, "track": c.track, "bar": c.start / bar, "bars": c.len as f32 / bar as f32, "muted": c.muted})).collect::<Vec<_>>(),
        "markers": p.markers.iter().enumerate().map(|(i, m)| json!({"index": i, "bar": m.bar, "name": m.name})).collect::<Vec<_>>(),
        "tracks": track_summary(p),
        "automation_clips": p.auto_clips.iter().enumerate().map(|(i, c)| auto_clip_json(i, c)).collect::<Vec<_>>(),
        "song_bars": p.song_length_ticks() / bar,
    })
}

/// The name the commands use: `master.volume`, `tempo`, `channel.<n>.volume|pan|cutoff` or
/// `mixer.<n>.volume|cutoff|delay|reverb`.
fn target_id(t: AutomationTarget) -> String {
    match t {
        AutomationTarget::MasterVolume => "master.volume".into(),
        AutomationTarget::Tempo => "tempo".into(),
        AutomationTarget::MixerVolume(i) => format!("mixer.{i}.volume"),
        AutomationTarget::MixerCutoff(i) => format!("mixer.{i}.cutoff"),
        AutomationTarget::MixerDelay(i) => format!("mixer.{i}.delay"),
        AutomationTarget::MixerReverb(i) => format!("mixer.{i}.reverb"),
        AutomationTarget::ChannelVolume(i) => format!("channel.{i}.volume"),
        AutomationTarget::ChannelPan(i) => format!("channel.{i}.pan"),
        AutomationTarget::ChannelCutoff(i) => format!("channel.{i}.cutoff"),
    }
}

/// Reads a target name (see [`target_id`]) and checks that its channel or mixer track exists.
fn parse_target(text: &str, p: &Project) -> Result<AutomationTarget, String> {
    let bad = || format!("unknown automation target `{text}` (use master.volume, tempo, channel.<n>.volume|pan|cutoff or mixer.<n>.volume|cutoff|delay|reverb)");
    let parts: Vec<&str> = text.trim().split('.').collect();
    let t = match parts.as_slice() {
        ["master", "volume"] => AutomationTarget::MasterVolume,
        ["tempo"] => AutomationTarget::Tempo,
        [kind @ ("channel" | "mixer"), n, what] => {
            let i: usize = n.parse().map_err(|_| bad())?;
            match (*kind, *what) {
                ("channel", "volume") => AutomationTarget::ChannelVolume(i),
                ("channel", "pan") => AutomationTarget::ChannelPan(i),
                ("channel", "cutoff") => AutomationTarget::ChannelCutoff(i),
                ("mixer", "volume") => AutomationTarget::MixerVolume(i),
                ("mixer", "cutoff") => AutomationTarget::MixerCutoff(i),
                ("mixer", "delay") => AutomationTarget::MixerDelay(i),
                ("mixer", "reverb") => AutomationTarget::MixerReverb(i),
                _ => return Err(bad()),
            }
        }
        _ => return Err(bad()),
    };
    if !t.exists_in(p) {
        return Err(match t {
            AutomationTarget::ChannelVolume(i) | AutomationTarget::ChannelPan(i) | AutomationTarget::ChannelCutoff(i) => {
                format!("channel {i} doesn't exist (there are {})", p.channels.len())
            }
            _ => format!("the mixer has no track for `{text}` (tracks are 0..{})", MIXER_TRACKS - 1),
        });
    }
    if !t.can_add(p) {
        return Err(format!("`{text}`: a drum channel has no filter, so its cutoff can't be automated"));
    }
    Ok(t)
}

fn auto_clip_json(i: usize, c: &AutomationClip) -> Value {
    let bar = f64::from(BAR_TICKS);
    json!({
        "clip": i, "track": c.track, "target": target_id(c.target),
        "bar": f64::from(c.start) / bar, "bars": f64::from(c.len) / bar, "len_ticks": c.len, "muted": c.muted,
        "points": c.points.iter().map(|pt| json!({"tick": pt.tick, "value": pt.value, "shape": pt.shape.id()})).collect::<Vec<_>>(),
    })
}

/// The points of `automation.set_points`: each `{tick, value, shape}` (or the linear pair
/// `[tick, value]`), with the tick a whole number from 0 to the clip's length, the value from 0 to 1
/// and the optional shape `linear`, `hold` or `smooth`. Anything else is refused.
fn auto_points(v: Option<&Value>, len: u32) -> Result<Vec<AutoPoint>, String> {
    let list = v.and_then(Value::as_array).ok_or("missing `points` (a list of {tick, value})")?;
    if list.is_empty() {
        return Err("`points` needs at least one point".into());
    }
    if list.len() > MAX_AUTO_POINTS {
        return Err(format!("a curve holds at most {MAX_AUTO_POINTS} points"));
    }
    let mut out = Vec::with_capacity(list.len());
    for (k, pt) in list.iter().enumerate() {
        let (tick, value) = match pt {
            Value::Array(pair) if pair.len() == 2 => (&pair[0], &pair[1]),
            Value::Object(_) => (pt.get("tick").unwrap_or(&Value::Null), pt.get("value").unwrap_or(&Value::Null)),
            _ => return Err(format!("point {k} must be {{tick, value}}")),
        };
        let tick = tick.as_u64().filter(|t| *t <= u64::from(len)).ok_or_else(|| format!("point {k}: `tick` must be a whole number from 0 to the clip's length ({len})"))?;
        let value = value.as_f64().filter(|v| (0.0..=1.0).contains(v)).ok_or_else(|| format!("point {k}: `value` must be from 0 to 1"))?;
        let mut point = AutoPoint::new(tick as u32, value as f32);
        if let Some(shape) = pt.get("shape").filter(|s| !s.is_null()) {
            let id = shape.as_str().unwrap_or_default();
            point.shape = CurveShape::ALL.into_iter().find(|s| s.id() == id).ok_or_else(|| format!("point {k}: `shape` must be linear, hold or smooth"))?;
        }
        out.push(point);
    }
    out.sort_by_key(|pt| pt.tick);
    Ok(out)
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
            // Check every value before changing anything, so a refused call leaves the channel as it was.
            let rate = range_param(a, "lfo_rate", LFO_RATE_MIN, LFO_RATE_MAX)?;
            let amount = range_param(a, "lfo_amount", 0.0, 1.0)?;
            let target = match a.get("lfo_target") {
                None | Some(Value::Null) => None,
                Some(v) => Some(lfo_target_of(v.as_str().unwrap_or_default())?),
            };
            let root = root_key_param(a)?;
            if root.is_some() && p.channels[i].sample.is_none() {
                return Err(format!("channel {i} has no sample: load one with channel.load_sample first"));
            }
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
            if let Some(v) = a.get("solo").and_then(Value::as_bool) {
                c.solo = v;
            }
            if let Some(v) = opt_num(a, "insert") {
                c.insert = (v as usize).min(MIXER_INSERTS);
            }
            if let Some(v) = rate {
                c.params.lfo_rate = v;
            }
            if let Some(v) = amount {
                c.params.lfo_amount = v;
            }
            if let Some(t) = target {
                c.params.lfo_target = t;
            }
            if let (Some(k), Some(s)) = (root, c.sample.as_mut()) {
                s.root_key = k;
            }
            Ok(json!({"channel": i, "name": c.name, "volume": c.volume, "pan": c.pan, "pitch": c.pitch, "mute": c.mute, "solo": c.solo, "insert": c.insert,
                "lfo": {"rate": c.params.lfo_rate, "amount": c.params.lfo_amount, "target": c.params.lfo_target.label().to_lowercase()},
                "sample": sample_json(c)}))
        }
        "channel.clone" => {
            let i = idx(a, "channel", p.channels.len(), "channel")?;
            let n = p.clone_channel(i).ok_or_else(|| format!("channel {i} can't be cloned"))?;
            let c = &p.channels[n];
            Ok(json!({"channel": n, "name": c.name, "kind": format!("{:?}", c.kind), "insert": c.insert, "channels": p.channels.len()}))
        }
        "channel.move" => {
            let n = p.channels.len();
            let from = idx(a, "channel", n, "channel")?;
            let to = idx(a, "to", n, "position")?;
            if !p.move_channel(from, to) {
                return Err(format!("channel {from} can't move to {to}"));
            }
            Ok(json!({"channel": to, "name": p.channels[to].name, "order": p.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>()}))
        }
        "channel.load_sample" => {
            let i = idx(a, "channel", p.channels.len(), "channel")?;
            let path = a.get("path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).ok_or("missing `path`")?;
            let root = root_key_param(a)?.unwrap_or(ROOT_KEY);
            // keep the full path, so the project finds the file again from any folder
            let full = std::fs::canonicalize(path).map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|_| path.to_string());
            let slot = SampleSlot::load(&full, root)?;
            let c = &mut p.channels[i];
            c.make_sampler(slot);
            Ok(json!({"channel": i, "kind": "Sampler", "name": c.name, "sample": sample_json(c)}))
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
        "step.set_param" => {
            let pi = idx(a, "pattern", p.patterns.len(), "pattern")?;
            let ci = idx(a, "channel", p.channels.len(), "channel")?;
            let which = match a.get("param").and_then(Value::as_str) {
                Some("pitch") => StepParam::Pitch,
                Some("pan") => StepParam::Pan,
                Some("shift") => StepParam::Shift,
                Some(other) => return Err(format!("unknown param `{other}` (use pitch, pan or shift)")),
                None => return Err("missing `param` (pitch, pan or shift)".into()),
            };
            let value = which.clamp(num(a, "value")? as f32);
            let nch = p.channels.len();
            let pat = &mut p.patterns[pi];
            pat.ensure_channels(nch);
            let n = pat.steps;
            if n == 0 {
                return Err(format!("pattern {pi} has no steps"));
            }
            let (from, to) = if a.get("step").is_some() {
                let s = idx(a, "step", n, "step")?;
                (s, s)
            } else {
                let from = if a.get("from").is_some() { idx(a, "from", n, "step")? } else { 0 };
                let to = if a.get("to").is_some() { idx(a, "to", n, "step")? } else { n - 1 };
                if from > to {
                    return Err("`from` must not be after `to`".into());
                }
                (from, to)
            };
            let d = &mut pat.data[ci];
            for s in from..=to {
                d.set(which, s, value);
            }
            let values: Vec<f32> = (0..n).map(|s| d.get(which, s)).collect();
            Ok(json!({"pattern": pi, "channel": ci, "param": a["param"], "from": from, "to": to, "value": value, "values": values}))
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
            d.reset_step_params(0, usize::MAX);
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
        "clip.set" => {
            let i = idx(a, "index", p.clips.len(), "clip")?;
            let muted = opt_bool(a, "muted")?.ok_or("missing `muted` (true or false)")?;
            p.clips[i].muted = muted;
            Ok(json!({"clip": i, "muted": muted}))
        }
        "track.set" => {
            let t = idx(a, "track", PLAYLIST_TRACKS, "track")?;
            // Check everything before changing anything, so a bad value leaves the track as it was.
            let mute = opt_bool(a, "mute")?;
            let solo = opt_bool(a, "solo")?;
            let name = match a.get("name").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => {
                    let n = v.as_str().ok_or("`name` must be text")?.trim();
                    if n.is_empty() {
                        return Err("the track name can't be empty".into());
                    }
                    Some(n.to_string())
                }
            };
            if mute.is_none() && solo.is_none() && name.is_none() {
                return Err("track.set needs `mute`, `solo` or `name`".into());
            }
            p.ensure_tracks();
            if let Some(v) = mute {
                p.track_mutes[t] = v;
            }
            if let Some(v) = solo {
                p.track_solos[t] = v;
            }
            if let Some(n) = name {
                p.track_names[t] = n;
            }
            Ok(json!({"track": t, "name": p.track_names[t], "mute": p.track_mutes[t], "solo": p.track_solos[t]}))
        }
        "automation.add" => {
            let track = idx(a, "track", PLAYLIST_TRACKS, "track")?;
            let start = bar_param(a.get("bar").ok_or("missing `bar`")?, "bar")?;
            let bars = match a.get("bars").filter(|v| !v.is_null()) {
                None => 4.0,
                Some(v) => v.as_f64().filter(|b| *b > 0.0).ok_or("`bars` must be a number above 0")?,
            };
            let target = parse_target(a.get("target").and_then(Value::as_str).ok_or("missing `target`")?, p)?;
            let (start, len) = (f64::from(start * BAR_TICKS), (bars * bar as f64).floor().max(1.0));
            check_fits(start, len)?;
            let value = target.current_unit(p);
            p.auto_clips.push(AutomationClip::flat(track, start as u32, len as u32, target, value));
            let i = p.auto_clips.len() - 1;
            Ok(json!({"clip": i, "target": target_id(target), "value": value, "len_ticks": len as u32, "song_bars": p.song_length_ticks() / bar}))
        }
        "automation.set_points" => {
            let i = idx(a, "clip", p.auto_clips.len(), "automation clip")?;
            let points = auto_points(a.get("points"), p.auto_clips[i].len)?;
            p.auto_clips[i].points = points;
            Ok(auto_clip_json(i, &p.auto_clips[i]))
        }
        "automation.remove" => {
            let i = idx(a, "clip", p.auto_clips.len(), "automation clip")?;
            p.auto_clips.remove(i);
            Ok(json!({"automation_clips": p.auto_clips.len()}))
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
            let fx_new = [comp_param(a, "phaser", (0.0, 1.0))?, comp_param(a, "flanger", (0.0, 1.0))?, comp_param(a, "gate_threshold", (-80.0, 0.0))?];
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
            // The links as they will be after this call, so a sidechain is checked against the requested route and send too.
            let mut links = p.mixer.clone();
            if (1..=MIXER_INSERTS).contains(&i) {
                if let Some(v) = opt_num(a, "route_to") {
                    let dst = (v as i64).clamp(0, MIXER_INSERTS as i64) as usize;
                    if dst != i {
                        links[i].route_to = dst;
                    }
                }
                match a.get("send_to") {
                    Some(Value::Null) => links[i].send_to = None,
                    Some(v) => {
                        if let Some(d) = v.as_f64().map(|d| d as i64) {
                            if d > 0 && d <= MIXER_INSERTS as i64 && d as usize != i {
                                links[i].send_to = Some(d as usize);
                            }
                        }
                    }
                    None => {}
                }
            }
            // The compressor's sidechain source: an insert or null. A bad or looping source is refused up front.
            let sidechain = match a.get("comp_sidechain") {
                Some(Value::Null) => Some(None),
                Some(v) => match v.as_f64() {
                    Some(src) => {
                        let src = src.trunc(); // a fractional index is cut down, as everywhere
                        let ok_index = src >= 1.0 && src <= MIXER_INSERTS as f64 && src as usize != i;
                        if !(1..=MIXER_INSERTS).contains(&i) || !ok_index {
                            return Err(format!("comp_sidechain must be another insert from 1 to {MIXER_INSERTS}, on an insert from 1 to {MIXER_INSERTS}"));
                        }
                        let src = src as usize;
                        if !sidechain_allowed(&links, i, src) {
                            return Err(format!("keying track {i} from track {src} would make a loop"));
                        }
                        Some(Some(src))
                    }
                    None => return Err("`comp_sidechain` must be an insert number or null".into()),
                },
                None => None,
            };
            let m = &mut p.mixer[i];
            if let Some(sc) = sidechain {
                m.comp_sidechain = sc;
            }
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
            for (slot, v) in [(&mut m.phaser, fx_new[0]), (&mut m.flanger, fx_new[1]), (&mut m.gate_threshold_db, fx_new[2])] {
                if let Some(v) = v {
                    *slot = v;
                }
            }
            if let Some(v) = a.get("invert").and_then(Value::as_bool) {
                m.invert = v;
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
            Ok(
                json!({"insert": i, "name": m.name, "volume_db": fader_db(m.volume), "pan": m.pan, "mute": m.mute, "solo": m.solo, "route_to": m.route_to, "send_to": m.send_to, "comp_sidechain": m.comp_sidechain, "phaser": m.phaser, "flanger": m.flanger, "gate_threshold": m.gate_threshold_db, "invert": m.invert}),
            )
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
                "phaser" => Some(FxKind::Phaser),
                "flanger" => Some(FxKind::Flanger),
                "gate" => Some(FxKind::Gate),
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
        "marker.add" => {
            let b = bar_param(a.get("bar").ok_or("missing `bar`")?, "bar")?.min(MAX_SONG_BARS - 1);
            let name = match a.get("name").filter(|v| !v.is_null()) {
                None => p.next_marker_name(),
                Some(v) => clean_marker_name(v.as_str().ok_or("`name` must be text")?).ok_or("the marker name can't be empty")?,
            };
            let i = p.add_marker(b, name).ok_or_else(|| format!("a project holds at most {MAX_MARKERS} markers"))?;
            Ok(json!({"marker": i, "bar": p.markers[i].bar, "name": p.markers[i].name, "markers": p.markers.len()}))
        }
        "marker.rename" => {
            let i = idx(a, "index", p.markers.len(), "marker")?;
            let name = clean_marker_name(a.get("name").and_then(Value::as_str).ok_or("missing `name`")?).ok_or("the marker name can't be empty")?;
            p.markers[i].name = name;
            Ok(json!({"marker": i, "bar": p.markers[i].bar, "name": p.markers[i].name}))
        }
        "marker.move" => {
            let i = idx(a, "index", p.markers.len(), "marker")?;
            let b = bar_param(a.get("bar").ok_or("missing `bar`")?, "bar")?;
            let j = p.move_marker(i, b).ok_or_else(|| format!("marker {i} doesn't exist"))?;
            Ok(json!({"marker": j, "bar": p.markers[j].bar, "name": p.markers[j].name}))
        }
        "marker.remove" => {
            let i = idx(a, "index", p.markers.len(), "marker")?;
            let m = p.markers.remove(i);
            Ok(json!({"removed": m.name, "markers": p.markers.len()}))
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
        "song.export_midi" => {
            let path = a.get("path").and_then(Value::as_str).ok_or("missing `path`")?;
            let pattern = match a.get("pattern").filter(|v| !v.is_null()) {
                None => None,
                Some(_) => Some(idx(a, "pattern", p.patterns.len(), "pattern")?),
            };
            let bytes = crate::midi::export_bytes(p, pattern)?;
            std::fs::write(path, &bytes).map_err(|e| format!("could not write {path}: {e}"))?;
            Ok(json!({"path": path, "pattern": pattern, "tracks": p.channels.len() + 1, "ppq": PPQ, "bytes": bytes.len()}))
        }
        "song.import_midi" => {
            let path = a.get("path").and_then(Value::as_str).ok_or("missing `path`")?;
            let set_tempo = match a.get("set_tempo").filter(|v| !v.is_null()) {
                None => false,
                Some(v) => v.as_bool().ok_or("`set_tempo` must be true or false")?,
            };
            let len = std::fs::metadata(path).map_err(|e| format!("could not read {path}: {e}"))?.len();
            if len > crate::midi::MAX_FILE_BYTES as u64 {
                return Err(format!("{path} is larger than {} MB", crate::midi::MAX_FILE_BYTES / (1024 * 1024)));
            }
            let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
            let r = crate::midi::import_bytes(p, &bytes, set_tempo)?;
            Ok(json!({
                "pattern": r.pattern, "name": p.patterns[r.pattern].name, "channels": r.channels, "notes": r.notes,
                "division": r.division, "file_tempo": r.file_tempo, "tempo": p.tempo, "tempo_set": r.tempo_set,
                "pattern_bars": p.patterns[r.pattern].length_ticks() as f32 / bar as f32,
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
    fn channel_set_refused_changes_nothing() {
        let mut p = Project::demo();
        let before = serde_json::to_value(&p.channels[1]).unwrap();
        run_err(&mut p, "channel.set", json!({"channel": 1, "volume": 0.1, "name": "X", "mute": true, "lfo_rate": 99}));
        run_err(&mut p, "channel.set", json!({"channel": 1, "pan": -1, "solo": true, "root_key": 40}));
        run_err(&mut p, "channel.set", json!({"channel": 1, "pitch": 5, "insert": 3, "lfo_target": "wobble"}));
        assert_eq!(serde_json::to_value(&p.channels[1]).unwrap(), before);
    }

    #[test]
    fn only_listed_commands_take_a_path() {
        for c in COMMANDS {
            let listed = PATH_COMMANDS.iter().any(|(id, _)| *id == c.id);
            assert_eq!(c.params.contains("path"), listed, "{}: list it in PATH_COMMANDS for the MCP file-access check", c.id);
        }
    }

    /// Upward zero crossings in `frames` frames of the left side of a render, from `from`.
    fn crossings(pcm: &[f32], from: usize, frames: usize) -> usize {
        let mut prev = 0.0f32;
        let mut n = 0;
        for f in from..from + frames {
            let x = pcm[f * 2];
            if prev < 0.0 && x >= 0.0 {
                n += 1;
            }
            prev = x;
        }
        n
    }

    /// A project whose channel 0 is a sampler playing `wav`, with one note of `key` at bar 0.
    fn sampler_song(wav: &std::path::Path, key: u8) -> Project {
        let mut p = Project::empty();
        run_ok(&mut p, "channel.load_sample", json!({"channel": 0, "path": wav.to_str().unwrap()}));
        run_ok(&mut p, "note.add", json!({"pattern": 0, "channel": 0, "key": key, "start_step": 0, "length_steps": 16}));
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 0}));
        p
    }

    #[test]
    fn load_sample_plays_the_file_and_resamples_by_key() {
        let wav = temp_path("sine441.wav");
        crate::sample::tests::write_sine(&wav, 441.0, 44100, 1.0, 1, 16, false);
        let mut p = Project::empty();
        let r = run_ok(&mut p, "channel.load_sample", json!({"channel": 0, "path": wav.to_str().unwrap()}));
        assert_eq!(r["kind"], json!("Sampler"));
        assert_eq!(r["sample"]["root_key"], json!(60));
        assert_eq!(r["sample"]["root_name"], json!("C5"));
        assert_eq!(r["sample"]["loaded"], json!(true));
        assert_eq!(r["sample"]["frames"], json!(44100));
        assert_eq!(p.channels[0].kind, InstKind::Sampler);
        assert!(p.channels[0].name.contains("sine441"), "{}", p.channels[0].name);

        let quarter = 44100 / 4;
        let root = crate::engine::render_song(&sampler_song(&wav, 60));
        let peak = root.pcm[..44100 * 2].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.05, "the sampler is silent: peak {peak}");
        let up = crate::engine::render_song(&sampler_song(&wav, 72));
        let (a, b) = (crossings(&root.pcm, 1000, quarter), crossings(&up.pcm, 1000, quarter));
        assert!((a as i32 - 110).abs() <= 2, "C5 plays the file at its own pitch (441 Hz): {a} crossings in 0.25 s");
        assert!((b as f32 / a as f32 - 2.0).abs() < 0.05, "an octave up doubles the pitch: {a} -> {b}");
        // the root key moves the pitch: root 72 plays key 72 at the file's pitch
        let mut moved = sampler_song(&wav, 72);
        run_ok(&mut moved, "channel.set", json!({"channel": 0, "root_key": 72}));
        let c = crossings(&crate::engine::render_song(&moved).pcm, 1000, quarter);
        assert!((c as i32 - a as i32).abs() <= 2, "{a} vs {c}");
        std::fs::remove_file(&wav).unwrap();
    }

    #[test]
    fn load_sample_refuses_bad_input_and_leaves_the_channel_alone() {
        let mut p = Project::empty();
        let before = p.channels[0].clone();
        let e = run_err(&mut p, "channel.load_sample", json!({"channel": 0, "path": temp_path("no-such-file.wav").to_str().unwrap()}));
        assert!(e.contains("not found"), "{e}");
        assert!(run_err(&mut p, "channel.load_sample", json!({"channel": 0})).contains("path"));
        assert!(run_err(&mut p, "channel.load_sample", json!({"channel": 9, "path": "x.wav"})).contains("doesn't exist"));
        let junk = temp_path("junk-sample.wav");
        std::fs::write(&junk, b"RIFF nonsense").unwrap();
        assert!(run_err(&mut p, "channel.load_sample", json!({"channel": 0, "path": junk.to_str().unwrap()})).contains("not a WAV"));
        assert!(run_err(&mut p, "channel.load_sample", json!({"channel": 0, "path": junk.to_str().unwrap(), "root_key": 200})).contains("root_key"));
        std::fs::remove_file(&junk).unwrap();
        assert_eq!(p.channels[0], before);
    }

    #[test]
    fn a_saved_sampler_keeps_the_path_and_opens_without_its_file() {
        let wav = temp_path("reopen.wav");
        crate::sample::tests::write_sine(&wav, 300.0, 22050, 0.3, 2, 24, false);
        let mut p = sampler_song(&wav, 64);
        run_ok(&mut p, "channel.set", json!({"channel": 0, "root_key": 62}));
        let text = serde_json::to_string(&p).unwrap();
        assert!(text.contains("reopen.wav") && text.contains("\"root_key\":62"));
        assert!(text.len() < 200_000, "the audio is not saved in the project: {} bytes", text.len());
        let back = Project::from_json(&text).unwrap();
        let slot = back.channels[0].sample.as_ref().unwrap();
        assert!(slot.audio.as_ref().is_some_and(|a| a.stereo && a.rate == 22050), "{:?}", slot.error);
        assert_eq!(back, p);
        // without the file the project still opens; the channel is silent and says why
        std::fs::remove_file(&wav).unwrap();
        let mut gone = Project::from_json(&text).unwrap();
        let slot = gone.channels[0].sample.as_ref().unwrap();
        assert!(slot.audio.is_none() && slot.error.as_deref().is_some_and(|e| e.contains("not found")), "{:?}", slot.error);
        assert_eq!(info(&gone)["channels"][0]["sample"]["loaded"], json!(false));
        let song = crate::engine::render_song(&gone);
        assert!(song.pcm.iter().all(|v| *v == 0.0), "a sampler without its file is silent");
        run_ok(&mut gone, "project.info", json!({}));
    }

    #[test]
    fn channel_set_changes_the_lfo_and_refuses_bad_values() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "channel.set", json!({"channel": 1, "lfo_rate": 3.5, "lfo_amount": 0.25, "lfo_target": "Cutoff"}));
        assert_eq!(r["lfo"], json!({"rate": 3.5, "amount": 0.25, "target": "cutoff"}));
        let q = p.channels[1].params;
        assert_eq!((q.lfo_rate, q.lfo_amount, q.lfo_target), (3.5, 0.25, LfoTarget::Cutoff));
        for bad in [json!({"lfo_rate": 99}), json!({"lfo_amount": -1}), json!({"lfo_target": "wobble"}), json!({"lfo_amount": "lots"})] {
            let mut a = bad.clone();
            a["channel"] = json!(1);
            let e = run_err(&mut p, "channel.set", a);
            assert!(e.contains("lfo"), "{bad}: {e}");
        }
        assert_eq!(p.channels[1].params, q, "a refused change leaves the LFO alone");
        assert!(run_err(&mut p, "channel.set", json!({"channel": 1, "root_key": 60})).contains("no sample"));
        run_ok(&mut p, "channel.add", json!({"kind": "sampler"}));
        assert_eq!(p.channels.last().unwrap().kind, InstKind::Sampler);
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
    fn step_set_param_command() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "pitch", "value": 5, "step": 2}));
        assert_eq!((&r["from"], &r["to"], &r["values"][2], &r["values"][3]), (&json!(2), &json!(2), &json!(5.0), &json!(0.0)));
        // a range, and out-of-range values clamped like step.set's velocity
        run_ok(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "pan", "value": -4, "from": 4, "to": 7}));
        assert!((4..=7).all(|s| p.patterns[0].data[1].step_pan[s] == -1.0));
        assert_eq!(p.patterns[0].data[1].step_pan[8], 0.0);
        let r = run_ok(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "shift", "value": 3}));
        assert_eq!((&r["from"], &r["to"]), (&json!(0), &json!(15)), "no step or range means every step");
        assert!(p.patterns[0].data[1].step_shift.iter().all(|&v| v == STEP_SHIFT_MAX));
        let r = run_ok(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "pitch", "value": -40.2, "step": 0}));
        assert_eq!(r["value"], json!(-12.0));
        // errors change nothing
        let before = p.clone();
        assert!(run_err(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "volume", "value": 1})).contains("unknown param"));
        assert!(run_err(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "value": 1})).contains("missing `param`"));
        assert!(run_err(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "pan"})).contains("`value`"));
        assert!(run_err(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "pan", "value": 0, "step": 16})).contains("doesn't exist"));
        assert!(run_err(&mut p, "step.set_param", json!({"pattern": 0, "channel": 1, "param": "pan", "value": 0, "from": 9, "to": 3})).contains("after"));
        assert!(run_err(&mut p, "step.set_param", json!({"pattern": 0, "channel": 9, "param": "pan", "value": 0})).contains("doesn't exist"));
        assert_eq!(p, before);
        // note.clear puts the per-step values back to neutral
        run_ok(&mut p, "note.clear", json!({"pattern": 0, "channel": 1}));
        assert!((0..16).all(|s| p.patterns[0].data[1].params(s) == StepParams::default()));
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

    /// An empty project whose pattern 0 has the kick (channel 0) on step 0 and the hat (channel 2)
    /// on step 8, placed once on track 0. Pattern 1 holds the clap (channel 1) alone.
    fn two_sound_song() -> Project {
        let mut p = Project::empty();
        p.patterns[0].data[0].steps[0] = 1.0;
        p.patterns[0].data[2].steps[8] = 1.0;
        run_ok(&mut p, "pattern.add", json!({}));
        p.patterns[1].data[1].steps[4] = 1.0;
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 0}));
        p
    }

    fn pcm(p: &Project) -> Vec<f32> {
        crate::engine::render_song(p).pcm
    }

    fn silent(v: &[f32]) -> bool {
        v.iter().all(|s| s.abs() < 1e-6)
    }

    #[test]
    fn channel_solo_plays_only_soloed_channels() {
        let mut p = two_sound_song();
        let both = pcm(&p);
        let mut kick_only = p.clone();
        kick_only.channels[2].mute = true;
        let kick_only = pcm(&kick_only);
        let r = run_ok(&mut p, "channel.set", json!({"channel": 0, "solo": true}));
        assert_eq!(r["solo"], json!(true));
        let soloed = pcm(&p);
        assert_eq!(soloed, kick_only, "a solo on the kick sounds like muting the hat");
        assert_ne!(soloed, both);
        assert!(!silent(&soloed));
        // A soloed channel that is also muted stays silent; the others stay out while it is soloed.
        run_ok(&mut p, "channel.set", json!({"channel": 0, "mute": true}));
        assert!(silent(&pcm(&p)));
        // Two solos play both; clearing them plays everything again.
        run_ok(&mut p, "channel.set", json!({"channel": 0, "mute": false}));
        run_ok(&mut p, "channel.set", json!({"channel": 2, "solo": true}));
        assert_eq!(pcm(&p), both);
        run_ok(&mut p, "channel.set", json!({"channel": 0, "solo": false}));
        run_ok(&mut p, "channel.set", json!({"channel": 2, "solo": false}));
        assert_eq!(pcm(&p), both);
        assert_eq!(info(&p)["channels"][0]["solo"], json!(false));
        assert!(run_err(&mut p, "channel.set", json!({"channel": 9, "solo": true})).contains("doesn't exist"));
    }

    #[test]
    fn channel_clone_copies_settings_without_notes() {
        let mut p = two_sound_song();
        run_ok(&mut p, "channel.set", json!({"channel": 0, "volume": 0.5, "pan": -0.4, "pitch": 3, "insert": 7, "solo": true}));
        p.channels[0].params.cutoff = 0.33;
        p.patterns[0].data[0].notes.push(Note { key: 60, start: 0, len: STEP_TICKS, vel: 0.8, muted: false });
        let r = run_ok(&mut p, "channel.clone", json!({"channel": 0}));
        assert_eq!((r["channel"].clone(), r["name"].clone(), r["insert"].clone(), r["channels"].clone()), (json!(1), json!("Kick copy"), json!(7), json!(5)));
        let (src, copy) = (&p.channels[0], &p.channels[1]);
        assert_eq!((copy.kind, copy.volume, copy.pan, copy.pitch, copy.insert, copy.params), (src.kind, src.volume, src.pan, src.pitch, src.insert, src.params));
        assert!(!copy.solo, "the copy is not soloed");
        for pat in &p.patterns {
            assert_eq!(pat.data.len(), p.channels.len());
            assert!(pat.data[1].notes.is_empty() && pat.data[1].steps.iter().all(|v| *v == 0.0), "the copy has no steps or notes");
        }
        // The rows below moved down with their channels.
        assert_eq!((p.channels[3].name.as_str(), p.patterns[0].data[3].steps[8]), ("Hat", 1.0));
        assert_eq!(p.patterns[0].data[0].notes.len(), 1, "the original keeps its notes");
        assert!(run_err(&mut p, "channel.clone", json!({"channel": 5})).contains("doesn't exist"));
        assert!(run_err(&mut p, "channel.clone", json!({})).contains("missing number"));
    }

    #[test]
    fn channel_move_keeps_notes_with_their_channel() {
        let mut p = two_sound_song();
        p.patterns[1].data[2].notes.push(Note { key: 72, start: 0, len: STEP_TICKS, vel: 0.7, muted: false });
        let before = pcm(&p);
        let r = run_ok(&mut p, "channel.move", json!({"channel": 2, "to": 0}));
        assert_eq!(r["order"], json!(["Hat", "Kick", "Clap", "Snare"]));
        assert_eq!(r["channel"], json!(0));
        assert_eq!(p.patterns[0].data[0].steps[8], 1.0, "the hat's step went with it");
        assert_eq!(p.patterns[0].data[1].steps[0], 1.0, "the kick's step went with it");
        assert_eq!(p.patterns[1].data[0].notes[0].key, 72, "the hat's notes in another pattern went with it");
        assert_eq!(p.patterns[1].data[2].steps[4], 1.0, "the clap's step went with it");
        assert_eq!(pcm(&p), before, "moving a channel doesn't change the sound");
        run_ok(&mut p, "channel.move", json!({"channel": 0, "to": 3}));
        assert_eq!(p.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Kick", "Clap", "Snare", "Hat"]);
        assert!(run_err(&mut p, "channel.move", json!({"channel": 0, "to": 4})).contains("position 4 doesn't exist"));
        assert!(run_err(&mut p, "channel.move", json!({"channel": 0})).contains("missing number `to`"));
        assert_eq!(p.channels[0].name, "Kick", "a refused move changes nothing");
    }

    #[test]
    fn muted_clip_is_silent_in_export() {
        let mut p = two_sound_song();
        let r = run_ok(&mut p, "clip.set", json!({"index": 0, "muted": true}));
        assert_eq!(r, json!({"clip": 0, "muted": true}));
        assert_eq!(info(&p)["clips"][0]["muted"], json!(true));
        let path = temp_path("muted-clip.wav");
        let ps = path.to_str().unwrap();
        run_ok(&mut p, "song.export_wav", json!({"path": ps}));
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 44 && bytes[44..].iter().all(|b| *b == 0), "a muted clip writes only silence");
        run_ok(&mut p, "clip.set", json!({"index": 0, "muted": false}));
        run_ok(&mut p, "song.export_wav", json!({"path": ps}));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(bytes[44..].iter().any(|b| *b != 0), "unmuted, the clip sounds again");
        assert!(run_err(&mut p, "clip.set", json!({"index": 0})).contains("missing `muted`"));
        assert!(run_err(&mut p, "clip.set", json!({"index": 0, "muted": "yes"})).contains("true or false"));
        assert!(run_err(&mut p, "clip.set", json!({"index": 3, "muted": true})).contains("clip 3 doesn't exist"));
    }

    #[test]
    fn track_mute_solo_and_name() {
        let mut p = two_sound_song();
        run_ok(&mut p, "clip.add", json!({"pattern": 1, "track": 1, "bar": 0}));
        let both = pcm(&p);
        let mut track0_only = p.clone();
        track0_only.clips.truncate(1);
        let track0_only = pcm(&track0_only);
        let r = run_ok(&mut p, "track.set", json!({"track": 0, "solo": true, "name": "  Drums "}));
        assert_eq!(r, json!({"track": 0, "name": "Drums", "mute": false, "solo": true}));
        assert_eq!(pcm(&p), track0_only, "only the soloed track plays");
        run_ok(&mut p, "track.set", json!({"track": 0, "mute": true}));
        assert!(silent(&pcm(&p)), "a muted soloed track is silent and keeps the others out");
        run_ok(&mut p, "track.set", json!({"track": 0, "mute": false, "solo": false}));
        assert_eq!(pcm(&p), both);
        run_ok(&mut p, "track.set", json!({"track": 1, "mute": true}));
        assert_eq!(pcm(&p), track0_only, "a muted track is left out");
        assert_eq!(info(&p)["tracks"], json!([{"index": 0, "name": "Drums", "mute": false, "solo": false}, {"index": 1, "name": "Track 2", "mute": true, "solo": false}]));
        // Errors change nothing.
        assert!(run_err(&mut p, "track.set", json!({"track": 0})).contains("needs `mute`, `solo` or `name`"));
        assert!(run_err(&mut p, "track.set", json!({"track": 0, "solo": true, "name": " "})).contains("can't be empty"));
        assert!(run_err(&mut p, "track.set", json!({"track": 0, "mute": 1})).contains("true or false"));
        assert!(run_err(&mut p, "track.set", json!({"track": 500, "mute": true})).contains("track 500 doesn't exist"));
        assert!(!p.track_solos[0], "the refused solo was not applied");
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
        assert!(run_err(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 3, "fx": "zigzag"})).contains("unknown effect"));
        run_err(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 10, "fx": "delay"}));
    }

    #[test]
    fn mixer_loads_the_phaser_flanger_and_gate() {
        let mut p = Project::empty();
        for (name, kind, label) in [("phaser", FxKind::Phaser, "Phaser"), ("flanger", FxKind::Flanger, "Flanger"), ("gate", FxKind::Gate, "Noise gate")] {
            let r = run_ok(&mut p, "mixer.load_fx", json!({"insert": 2, "slot": 4, "fx": name}));
            assert_eq!((p.mixer[2].slots[4], r["fx"].as_str()), (Some(kind), Some(label)));
        }
    }

    #[test]
    fn mixer_set_takes_the_new_effect_values_and_refuses_out_of_range_ones() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "mixer.set", json!({"insert": 1, "phaser": 0.8, "flanger": 0.2, "gate_threshold": -55, "invert": true}));
        let m = &p.mixer[1];
        assert_eq!((m.phaser, m.flanger, m.gate_threshold_db, m.invert), (0.8, 0.2, -55.0, true));
        assert_eq!((r["phaser"].as_f64(), r["gate_threshold"].as_f64(), r["invert"].as_bool()), (Some(0.800000011920929), Some(-55.0), Some(true)));
        let before = p.mixer[1].clone();
        for bad in [
            json!({"phaser": 1.5}),
            json!({"flanger": -0.1}),
            json!({"gate_threshold": 3}),
            json!({"gate_threshold": -90}),
            json!({"volume": 0.1, "phaser": 0.1, "gate_threshold": 1}),
        ] {
            let mut params = bad.clone();
            params["insert"] = json!(1);
            run_err(&mut p, "mixer.set", params);
            assert_eq!(p.mixer[1], before, "{bad} left the insert unchanged");
        }
        run_ok(&mut p, "mixer.set", json!({"insert": 1, "invert": false}));
        assert!(!p.mixer[1].invert);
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
    fn mixer_compressor_sidechain() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "mixer.set", json!({"insert": 2, "comp_sidechain": 1.9}));
        assert_eq!(r["comp_sidechain"], json!(1));
        assert_eq!(p.mixer[2].comp_sidechain, Some(1));
        // A choice that closes a loop is refused and changes nothing: through the sidechain itself,
        // through OUT, and through SEND.
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 1, "comp_sidechain": 2, "volume": 0.1})).contains("would make a loop"));
        assert_eq!((p.mixer[1].comp_sidechain, p.mixer[1].volume), (None, FADER_UNITY));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 2, "route_to": 1})).contains("would make a loop"));
        run_ok(&mut p, "mixer.set", json!({"insert": 3, "send_to": 1}));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 3, "comp_sidechain": 2})).contains("would make a loop"));
        // Itself, Master, Current and out-of-range sources are errors.
        for (ins, src) in [(2, 2), (0, 1), (MIXER_TRACKS - 1, 1), (2, 0), (2, MIXER_TRACKS - 1), (2, 999)] {
            assert!(run_err(&mut p, "mixer.set", json!({"insert": ins, "comp_sidechain": src})).contains("comp_sidechain"), "{ins} <- {src}");
        }
        assert_eq!(p.mixer[2].comp_sidechain, Some(1));
        // null clears it; a call without it leaves it alone.
        run_ok(&mut p, "mixer.set", json!({"insert": 2, "volume": 0.5}));
        assert_eq!(p.mixer[2].comp_sidechain, Some(1));
        let r = run_ok(&mut p, "mixer.set", json!({"insert": 2, "comp_sidechain": null}));
        assert_eq!(r["comp_sidechain"], Value::Null);
        assert_eq!(p.mixer[2].comp_sidechain, None);
    }

    #[test]
    fn mixer_sidechain_checked_against_links_in_the_same_call() {
        let mut p = Project::empty();
        // The sidechain 1 -> 2 plus OUT 2 -> 1, or SEND 2 -> 1, in one call is a loop: refused, nothing changes.
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 2, "comp_sidechain": 1, "route_to": 1})).contains("would make a loop"));
        assert!(run_err(&mut p, "mixer.set", json!({"insert": 2, "comp_sidechain": 1, "send_to": 1})).contains("would make a loop"));
        assert_eq!((p.mixer[2].comp_sidechain, p.mixer[2].route_to, p.mixer[2].send_to), (None, 0, None));
        // A sidechain that is neither a number nor null is refused, like the other parameters.
        for bad in [json!("3"), json!(true), json!([1])] {
            assert!(run_err(&mut p, "mixer.set", json!({"insert": 2, "comp_sidechain": bad})).contains("comp_sidechain"));
        }
        assert_eq!(p.mixer[2].comp_sidechain, None);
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
    fn marker_commands() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "marker.add", json!({"bar": 8, "name": "Chorus"}));
        assert_eq!((&r["marker"], &r["bar"], &r["name"]), (&json!(0), &json!(8), &json!("Chorus")));
        let r = run_ok(&mut p, "marker.add", json!({"bar": 0}));
        assert_eq!((&r["marker"], &r["name"]), (&json!(0), &json!("Marker 2")), "sorted before Chorus, default name");
        run_ok(&mut p, "marker.add", json!({"bar": 4, "name": "  Verse "}));
        let names = |p: &Project| p.markers.iter().map(|m| (m.bar, m.name.clone())).collect::<Vec<_>>();
        assert_eq!(names(&p), vec![(0, "Marker 2".into()), (4, "Verse".into()), (8, "Chorus".into())]);
        run_ok(&mut p, "marker.rename", json!({"index": 0, "name": "Intro"}));
        assert_eq!(p.markers[0].name, "Intro");
        let r = run_ok(&mut p, "marker.move", json!({"index": 0, "bar": 12}));
        assert_eq!(r["marker"], json!(2), "the moved marker's new index");
        assert_eq!(names(&p), vec![(4, "Verse".into()), (8, "Chorus".into()), (12, "Intro".into())]);
        let info = run_ok(&mut p, "project.info", json!({}));
        assert_eq!(info["markers"][2], json!({"index": 2, "bar": 12, "name": "Intro"}));
        // errors change nothing
        let before = p.markers.clone();
        assert!(run_err(&mut p, "marker.remove", json!({"index": 3})).contains("marker 3 doesn't exist"));
        assert!(run_err(&mut p, "marker.remove", json!({})).contains("index"));
        assert!(run_err(&mut p, "marker.rename", json!({"index": 0, "name": "  "})).contains("empty"));
        assert!(run_err(&mut p, "marker.rename", json!({"index": 7, "name": "x"})).contains("doesn't exist"));
        assert!(run_err(&mut p, "marker.move", json!({"index": 0, "bar": 1.5})).contains("whole number"));
        assert!(run_err(&mut p, "marker.move", json!({"index": 0})).contains("bar"));
        assert!(run_err(&mut p, "marker.add", json!({"bar": -1})).contains("whole number"));
        assert!(run_err(&mut p, "marker.add", json!({"name": "x"})).contains("bar"));
        assert!(run_err(&mut p, "marker.add", json!({"bar": 1, "name": 5})).contains("text"));
        assert_eq!(p.markers, before);
        // the last bar of the song is the furthest a marker goes
        let r = run_ok(&mut p, "marker.add", json!({"bar": MAX_SONG_BARS}));
        assert_eq!(r["bar"], json!(MAX_SONG_BARS - 1));
        let r = run_ok(&mut p, "marker.remove", json!({"index": 0}));
        assert_eq!((&r["removed"], &r["markers"]), (&json!("Verse"), &json!(3)));
        // saved with the project
        let q = Project::from_json(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(q.markers, p.markers);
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

    /// The notes of a channel in a pattern as (key, start, len, vel), sorted by start then key.
    fn sorted_notes(p: &Project, pi: usize, ci: usize) -> Vec<(u8, u32, u32, f32)> {
        let mut v: Vec<_> = p.patterns[pi].data[ci].notes.iter().map(|n| (n.key, n.start, n.len, n.vel)).collect();
        v.sort_by_key(|n| (n.1, n.0));
        v
    }

    #[test]
    fn midi_export_then_import_keeps_the_notes() {
        let mut p = Project::empty();
        let bass = p.add_channel(InstKind::Bass);
        let keys = p.add_channel(InstKind::Keys);
        let notes = [(36u8, 0u32, 48u32, 0.8f32), (43, 48, 24, 0.5), (36, 96, 7, 1.0), (40, 300, 1, 0.05)];
        for (k, s, l, v) in notes {
            p.patterns[0].data[bass].notes.push(Note { key: k, start: s, len: l, vel: v, muted: false });
        }
        // a chord, and two notes of the same key back to back
        for (k, s, l) in [(60u8, 0u32, 96u32), (64, 0, 96), (67, 0, 96), (72, 100, 20), (72, 120, 20)] {
            p.patterns[0].data[keys].notes.push(Note { key: k, start: s, len: l, vel: 0.7, muted: false });
        }
        p.tempo = 123.0;
        let path = temp_path("roundtrip.mid");
        let ps = path.to_str().unwrap();
        let r = run_ok(&mut p, "song.export_midi", json!({"path": ps, "pattern": 0}));
        assert_eq!((&r["ppq"], &r["tracks"]), (&json!(96), &json!(7)));

        let mut q = Project::empty();
        let r = run_ok(&mut q, "song.import_midi", json!({"path": ps}));
        assert_eq!(r["division"], json!(96));
        let pi = r["pattern"].as_u64().unwrap() as usize;
        assert_eq!(pi, 1, "a new pattern after the existing one");
        let chans: Vec<usize> = r["channels"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap() as usize).collect();
        assert_eq!(chans, [4, 5], "one new channel per track with notes");
        assert_eq!(q.channels[4].name, p.channels[bass].name, "the track name names the channel");
        assert_eq!(q.channels[4].kind, InstKind::Bass);
        assert_eq!(q.channels[5].kind, InstKind::Keys);
        for (src, dst) in [(bass, 4), (keys, 5)] {
            let (a, b) = (sorted_notes(&p, 0, src), sorted_notes(&q, pi, dst));
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(&b) {
                assert_eq!((x.0, x.1, x.2), (y.0, y.1, y.2), "key, start and length");
                assert!((x.3 - y.3).abs() <= 0.5 / 127.0 + 1e-6, "velocity {} came back as {}", x.3, y.3);
            }
        }
        assert_eq!(r["notes"], json!(9));
        assert_eq!((&r["file_tempo"], q.tempo), (&json!(123.0), DEFAULT_TEMPO), "the tempo is kept unless asked");
        let r = run_ok(&mut q, "song.import_midi", json!({"path": ps, "set_tempo": true}));
        std::fs::remove_file(&path).unwrap();
        assert_eq!((&r["pattern"], &r["tempo_set"], q.tempo), (&json!(2), &json!(true), 123.0));
    }

    #[test]
    fn midi_song_export_follows_the_playlist() {
        let mut p = Project::empty();
        let path = temp_path("song.mid");
        let ps = path.to_str().unwrap();
        assert!(run_err(&mut p, "song.export_midi", json!({"path": ps})).contains("playlist is empty"));
        assert!(run_err(&mut p, "song.export_midi", json!({"path": ps, "pattern": 3})).contains("doesn't exist"));
        assert!(!path.exists(), "refused exports write no file");
        p.patterns[0].data[0].steps[0] = 1.0;
        run_ok(&mut p, "clip.add", json!({"pattern": 0, "track": 0, "bar": 2, "bars": 1}));
        run_ok(&mut p, "song.export_midi", json!({"path": ps}));
        let mut q = Project::empty();
        let r = run_ok(&mut q, "song.import_midi", json!({"path": ps}));
        std::fs::remove_file(&path).unwrap();
        let pi = r["pattern"].as_u64().unwrap() as usize;
        let ci = r["channels"][0].as_u64().unwrap() as usize;
        assert_eq!(sorted_notes(&q, pi, ci), [(ROOT_KEY, 2 * BAR_TICKS, STEP_TICKS, 1.0)]);
    }

    #[test]
    fn midi_import_converts_a_480_ppq_file() {
        use midly::num::{u15, u24, u28, u4, u7};
        use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
        let ev = |delta: u32, kind| TrackEvent { delta: u28::new(delta), kind };
        let note = |ch: u8, key: u8, vel: u8| TrackEventKind::Midi { channel: u4::new(ch), message: MidiMessage::NoteOn { key: u7::new(key), vel: u7::new(vel) } };
        let off = |ch: u8, key: u8| TrackEventKind::Midi { channel: u4::new(ch), message: MidiMessage::NoteOff { key: u7::new(key), vel: u7::new(64) } };
        let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical(u15::new(480))));
        // 100 BPM, and events that are not notes
        smf.tracks.push(vec![ev(0, TrackEventKind::Meta(MetaMessage::Tempo(u24::new(600_000)))), ev(0, TrackEventKind::Meta(MetaMessage::EndOfTrack))]);
        smf.tracks.push(vec![
            ev(0, TrackEventKind::Meta(MetaMessage::TrackName(b"Lead line"))),
            ev(0, TrackEventKind::Midi { channel: u4::new(0), message: MidiMessage::ProgramChange { program: u7::new(5) } }),
            // a quarter note at beat 1, then an eighth at beat 2 and a half (note-on with velocity 0 ends it)
            ev(480, note(0, 72, 127)),
            ev(480, off(0, 72)),
            ev(240, note(0, 74, 64)),
            ev(0, TrackEventKind::Midi { channel: u4::new(0), message: MidiMessage::Controller { controller: u7::new(7), value: u7::new(90) } }),
            ev(240, note(0, 74, 0)),
            // a tick that falls between project ticks: 1447 file ticks = 289.4 project ticks, so 289
            ev(7, note(9, 38, 100)),
            ev(120, off(9, 38)),
            ev(0, TrackEventKind::Meta(MetaMessage::EndOfTrack)),
        ]);
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let path = temp_path("ppq480.mid");
        std::fs::write(&path, &bytes).unwrap();
        let ps = path.to_str().unwrap();

        let mut p = Project::empty();
        let r = run_ok(&mut p, "song.import_midi", json!({"path": ps, "set_tempo": true}));
        std::fs::remove_file(&path).unwrap();
        assert_eq!((&r["division"], &r["tempo_set"], &r["tempo"]), (&json!(480), &json!(true), &json!(100.0)));
        let pi = r["pattern"].as_u64().unwrap() as usize;
        let chans: Vec<usize> = r["channels"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap() as usize).collect();
        assert_eq!(chans.len(), 2, "MIDI channels 1 and 10 of one track are two parts");
        let lead = sorted_notes(&p, pi, chans[0]);
        assert_eq!(lead.iter().map(|n| (n.0, n.1, n.2)).collect::<Vec<_>>(), [(72, 96, 96), (74, 240, 48)]);
        assert_eq!((lead[0].3, lead[1].3), (1.0, 64.0 / 127.0));
        assert_eq!(p.channels[chans[0]].name, "Lead line");
        assert_eq!(p.channels[chans[0]].kind, InstKind::Keys);
        assert_eq!(sorted_notes(&p, pi, chans[1]).iter().map(|n| (n.0, n.1, n.2)).collect::<Vec<_>>(), [(38, 289, 24)]);
        assert_eq!(p.channels[chans[1]].kind, InstKind::Snare);
    }

    #[test]
    fn midi_import_refuses_bad_files() {
        let mut p = Project::empty();
        let before = p.clone();
        let path = temp_path("bad.mid");
        let ps = path.to_str().unwrap();
        assert!(run_err(&mut p, "song.import_midi", json!({"path": ps})).contains("could not read"), "a missing file");
        std::fs::write(&path, b"MThd this is not really a MIDI file").unwrap();
        assert!(run_err(&mut p, "song.import_midi", json!({"path": ps})).contains("not a MIDI file"));
        std::fs::write(&path, b"").unwrap();
        assert!(run_err(&mut p, "song.import_midi", json!({"path": ps})).contains("not a MIDI file"));
        // a valid file without notes
        let mut smf = midly::Smf::new(midly::Header::new(midly::Format::SingleTrack, midly::Timing::Metrical(midly::num::u15::new(96))));
        smf.tracks.push(vec![]);
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert!(run_err(&mut p, "song.import_midi", json!({"path": ps})).contains("no notes"));
        assert!(run_err(&mut p, "song.import_midi", json!({"path": ps, "set_tempo": "yes"})).contains("set_tempo"));
        std::fs::remove_file(&path).unwrap();
        assert!(run_err(&mut p, "song.import_midi", json!({})).contains("path"));
        assert_eq!(p, before, "a refused import changes nothing");
    }

    #[test]
    fn set_points_stores_shapes_and_refuses_unknown_ones() {
        let mut p = Project::empty();
        run_ok(&mut p, "automation.add", json!({"track": 0, "bar": 0, "bars": 2, "target": "master.volume"}));
        let r = run_ok(
            &mut p,
            "automation.set_points",
            json!({"clip": 0, "points": [{"tick": 0, "value": 0, "shape": "hold"}, [96, 1.0], {"tick": 192, "value": 0.5, "shape": "smooth"}]}),
        );
        let shapes: Vec<CurveShape> = p.auto_clips[0].points.iter().map(|pt| pt.shape).collect();
        assert_eq!(shapes, vec![CurveShape::Hold, CurveShape::Linear, CurveShape::Smooth]);
        assert_eq!(r["points"][0]["shape"], "hold");
        assert_eq!(r["points"][1]["shape"], "linear");
        let before = p.auto_clips[0].points.clone();
        let e = run_err(&mut p, "automation.set_points", json!({"clip": 0, "points": [[0, 0.1], {"tick": 10, "value": 0.2, "shape": "zigzag"}]}));
        assert!(e.contains("point 1") && e.contains("shape"), "{e}");
        assert_eq!(p.auto_clips[0].points, before);
    }

    #[test]
    fn automation_add_set_points_and_remove() {
        let mut p = Project::empty();
        let r = run_ok(&mut p, "automation.add", json!({"track": 2, "bar": 1, "bars": 2, "target": "master.volume"}));
        assert_eq!(r["clip"], json!(0));
        assert_eq!(r["target"], json!("master.volume"));
        assert_eq!(r["song_bars"], json!(3));
        let c = &p.auto_clips[0];
        assert_eq!((c.track, c.start, c.len), (2, BAR_TICKS, 2 * BAR_TICKS));
        // the curve starts flat at the target's own value
        assert_eq!(c.points, vec![AutoPoint::new(0, p.master_volume), AutoPoint::new(2 * BAR_TICKS, p.master_volume)]);

        let r = run_ok(&mut p, "automation.set_points", json!({"clip": 0, "points": [{"tick": 384, "value": 1.0}, [0, 0.0]]}));
        assert_eq!(r["points"], json!([{"tick": 0, "value": 0.0, "shape": "linear"}, {"tick": 384, "value": 1.0, "shape": "linear"}]));
        assert_eq!(p.auto_clips[0].points[1], AutoPoint::new(384, 1.0));

        let r = run_ok(&mut p, "automation.add", json!({"track": 0, "bar": 0, "target": "channel.1.pan"}));
        assert_eq!(r["clip"], json!(1));
        assert_eq!(p.auto_clips[1].len, 4 * BAR_TICKS, "4 bars by default");
        assert_eq!(p.auto_clips[1].target, AutomationTarget::ChannelPan(1));
        let keys = p.add_channel(InstKind::Keys);
        for t in ["tempo", "channel.0.volume", &format!("channel.{keys}.cutoff"), "mixer.4.volume"] {
            run_ok(&mut p, "automation.add", json!({"track": 0, "bar": 0, "bars": 1, "target": t}));
        }
        assert_eq!(info(&p)["automation_clips"].as_array().unwrap().len(), 6);

        run_ok(&mut p, "automation.remove", json!({"clip": 0}));
        assert_eq!(p.auto_clips.len(), 5);
        assert_eq!(p.auto_clips[0].target, AutomationTarget::ChannelPan(1));
    }

    #[test]
    fn automation_rejects_bad_targets_and_points() {
        let mut p = Project::empty();
        for t in ["channel.9.volume", "mixer.200.volume", "master.pan", "speed", ""] {
            let e = run_err(&mut p, "automation.add", json!({"track": 0, "bar": 0, "bars": 1, "target": t}));
            assert!(e.contains("target") || e.contains("doesn't exist") || e.contains("no track"), "{t}: {e}");
        }
        assert!(run_err(&mut p, "automation.add", json!({"track": 0, "bar": 0})).contains("target"));
        assert!(run_err(&mut p, "automation.add", json!({"track": 0, "bar": 1.5, "target": "tempo"})).contains("bar"));
        assert!(run_err(&mut p, "automation.add", json!({"track": 0, "bar": 0, "bars": 0, "target": "tempo"})).contains("bars"));
        assert!(run_err(&mut p, "automation.add", json!({"track": 0, "bar": MAX_SONG_BARS, "bars": 1, "target": "tempo"})).contains("playlist ends"));
        assert!(run_err(&mut p, "automation.add", json!({"track": PLAYLIST_TRACKS, "bar": 0, "target": "tempo"})).contains("track"));
        assert!(p.auto_clips.is_empty(), "nothing was added");

        run_ok(&mut p, "automation.add", json!({"track": 0, "bar": 0, "bars": 1, "target": "tempo"}));
        let before = p.auto_clips[0].clone();
        for pts in [json!([]), json!([{"tick": 385, "value": 0.5}]), json!([{"tick": 0, "value": 1.5}]), json!([{"tick": -1, "value": 0.5}]), json!(["x"]), json!(null)] {
            run_err(&mut p, "automation.set_points", json!({"clip": 0, "points": pts}));
        }
        assert_eq!(p.auto_clips[0], before, "a refused curve changes nothing");
        assert!(run_err(&mut p, "automation.set_points", json!({"clip": 3, "points": [[0, 0.5]]})).contains("doesn't exist"));
        assert!(run_err(&mut p, "automation.remove", json!({"clip": 1})).contains("doesn't exist"));
    }

    #[test]
    fn automation_targets_parse_and_print_the_same_names() {
        let mut p = Project::empty();
        p.add_channel(InstKind::Bass); // channel 4: a cutoff to automate
        for t in [
            AutomationTarget::MasterVolume,
            AutomationTarget::Tempo,
            AutomationTarget::ChannelVolume(2),
            AutomationTarget::ChannelPan(0),
            AutomationTarget::ChannelCutoff(4),
            AutomationTarget::MixerVolume(5),
            AutomationTarget::MixerCutoff(0),
        ] {
            assert_eq!(parse_target(&target_id(t), &p), Ok(t));
        }
        assert!(parse_target("channel.0.cutoff", &p).unwrap_err().contains("drum"));
        for bad in ["", "volume", "channel.9.volume", "channel.x.pan", "mixer.127.volume", "channel.1.wobble", "master.pan"] {
            assert!(parse_target(bad, &p).is_err(), "{bad}");
        }
        assert!((unit_to_tempo(tempo_to_unit(128.0)) - 128.0).abs() < 1e-3);
    }
}
