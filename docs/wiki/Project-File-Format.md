# Project File Format

A BeatCraft project is one JSON file, usually named `something.beatcraft.json`. The app, the CLI
and the MCP server all read and write the same format. There is **no version field yet**: the
format is whatever the current code writes, and it may change while BeatCraft is in alpha.

You can edit files by hand. Every field below must be present (a missing one gives
`not a BeatCraft project: missing field `tempo` …`); unknown extra fields are ignored. Values that
are out of range are repaired on load (see [What is repaired on load](#what-is-repaired-on-load)).

## Units

- **Time** inside patterns and on the playlist is counted in **ticks**: 96 ticks per quarter
  note, 24 ticks per 1/16 step, 384 ticks per bar (16 steps).
- Note and clip positions are whole numbers of ticks. A pattern note starts at `start` ticks from
  the start of its pattern; a clip starts at `start` ticks from the start of the song.
- The last allowed tick is just before bar 1000 (384000 ticks).
- **Volumes and pans** are knob positions, not decibels (see [Sound Engine](Sound-Engine)).

## Fields

### Project (the file's top level)

| Field | Type | Meaning |
|---|---|---|
| `name` | string | Project name |
| `tempo` | number | BPM, 20 to 400 |
| `swing` | number | 0 to 1, in whole percent (0.18 is 18%) |
| `master_volume` | number | Master knob, 0 to 1 (0.8 is 0 dB) |
| `master_pitch` | number | Semitones, -12 to 12, applied to every channel |
| `channels` | array of Channel | The instruments, in rack order |
| `patterns` | array of Pattern | Up to 999 |
| `clips` | array of Clip | The playlist |
| `track_names` | array of string | Exactly 500 playlist track names |
| `track_mutes`, `track_solos` | array of boolean | Playlist track mute and solo, 500 each. Optional: missing means all `false` |
| `loop_range` | `[start, end]` or null | Song loop in ticks, start before end, both at most 384000. Optional: missing means no loop |
| `markers` | array of Marker | Named time markers on the playlist ruler: `{"bar": number, "name": string}`, `bar` counted from 0. Optional: missing means none |
| `automations` | array of AutomationLane | Automation lanes, played in song mode. Optional: missing means none |
| `auto_clips` | array of AutomationClip | Automation clips on the playlist, played in song mode. Optional: missing means none |
| `mixer` | array of Insert | Exactly 127: index 0 is Master, 1 to 125 inserts, 126 Current |
| `metronome` | boolean | The metronome click on live playback (MET). Optional: missing means `false` |
| `count_in_bars` | number | Count-in before live playback: 0, 1, 2 or 4 bars. Optional: missing means 0 |

### Channel

| Field | Type | Meaning |
|---|---|---|
| `name` | string | Shown in the rack |
| `kind` | string | `Kick`, `Snare`, `Clap`, `HiHat`, `OpenHat`, `Tom`, `Bass`, `Sub808`, `Lead`, `Pad`, `Pluck`, `Keys`, `Bell` or `Sampler` |
| `volume` | number | 0 to 1 |
| `pan` | number | -1 (left) to 1 (right) |
| `pitch` | number | Semitones, -24 to 24 |
| `mute` | boolean | |
| `solo` | boolean | Optional: missing means `false` |
| `insert` | number | Mixer track the channel plays into, 0 to 125 |
| `color` | `[r, g, b]` | Three numbers 0 to 255 |
| `params` | SynthParams | Sound settings |
| `sample` | SampleSlot | *optional* The audio file a `Sampler` channel plays. Kept when the channel changes to another instrument, so switching back finds it. Missing means none (and is not written) |

### SynthParams

| Field | Meaning |
|---|---|
| `attack` | Envelope attack time in seconds (melodic instruments) |
| `decay` | Envelope decay time in seconds |
| `sustain` | Envelope sustain level, 0 to 1 |
| `release` | Envelope release time in seconds |
| `cutoff` | Low-pass cutoff of the instrument, 0 to 1 |
| `reso` | Filter resonance, 0 to 1 |
| `tone` | Drum tone, or oscillator detune, 0 to 1 |
| `lfo_rate` | *optional* LFO speed in Hz, 0.05 to 20 [5] |
| `lfo_amount` | *optional* LFO depth, 0 to 1; 0 switches the LFO off, so older files sound as before [0] |
| `lfo_target` | *optional* `"Pitch"` (up to 2 semitones each way at depth 1) or `"Cutoff"` (up to 3 octaves each way) [`"Pitch"`] |

### SampleSlot

| Field | Type | Meaning |
|---|---|---|
| `path` | string | The WAV file, as it was loaded. The audio itself is never stored: it is read again when the project opens. A file that can't be read leaves the channel silent and keeps the path |
| `root_key` | number | *optional* The key that plays the file at its own pitch, 0 to 127 (60 = C5) [60] |

### Pattern

| Field | Type | Meaning |
|---|---|---|
| `name` | string | |
| `steps` | number | 16, 32 or 64 |
| `color` | `[r, g, b]` | |
| `data` | array of ChannelPattern | One entry per channel, in channel order |

### ChannelPattern

| Field | Type | Meaning |
|---|---|---|
| `steps` | array of number | One velocity per step, 0 to 1. 0 is off. The length equals the pattern's `steps` |
| `notes` | array of Note | Piano-roll notes |
| `step_pitch` | array of number | Optional. Per-step pitch offset in whole semitones, -12 to 12. Missing (older files) means 0 on every step |
| `step_pan` | array of number | Optional. Per-step pan offset, -1 (left) to 1 (right). Missing means 0 |
| `step_shift` | array of number | Optional. Per-step start delay as a fraction of a step, 0 to 0.95. Missing means 0 |

### Note

| Field | Type | Meaning |
|---|---|---|
| `key` | number | 0 to 127 (60 = C5) |
| `start` | number | Ticks from the start of the pattern |
| `len` | number | Length in ticks |
| `vel` | number | Velocity, 0.05 to 1 |
| `muted` | boolean | Optional: missing means `false` |

### Clip

| Field | Type | Meaning |
|---|---|---|
| `track` | number | Playlist track, 0 to 499 |
| `pattern` | number | Index into `patterns` |
| `start` | number | Ticks from the start of the song |
| `len` | number | Length in ticks. If longer than the pattern, the pattern repeats; if shorter, it is cut |
| `offset` | number | Optional: ticks into the pattern where the clip starts playing. Missing means 0 |
| `muted` | boolean | Optional: missing means `false` |

### Insert (a mixer track)

Fields marked *optional* may be missing; the default is in brackets.

| Field | Type | Meaning |
|---|---|---|
| `name` | string | |
| `volume` | number | Fader position, 0 to 1 (0.8 is 0 dB) |
| `pan` | number | -1 to 1 |
| `mute` | boolean | |
| `solo` | boolean | |
| `lowpass` | number | 0 to 1; 1 is open. Only used while a `Filter` is in a slot |
| `filter_mode` | string | *optional* `LowPass`, `HighPass` or `BandPass` [`LowPass`] |
| `filter_reso` | number | *optional* 0 to 0.9 [0.12] |
| `delay` | number | Wet amount 0 to 1. Only used while a `Delay` is in a slot |
| `delay_sync` | string | *optional* `Eighth`, `DottedEighth`, `Quarter` or `Half` [`DottedEighth`] |
| `delay_feedback` | number | *optional* 0 to 0.88 [0.45] |
| `reverb` | number | Wet amount 0 to 1. Only used while a `Reverb` is in a slot |
| `drive` | number | *optional* Soft clipper amount 0 to 1 [0.35] |
| `chorus` | number | *optional* Stereo chorus amount 0 to 1 [0.35] |
| `stereo_sep` | number | *optional* -1 (mono) to 1 (wide), 0 is normal [0] |
| `phaser` | number | *optional* Phaser amount 0 to 1 [0.5] |
| `flanger` | number | *optional* Flanger amount 0 to 1 [0.5] |
| `gate_threshold_db` | number | *optional* Noise gate threshold in dB, -80 to 0 [-40] |
| `invert` | boolean | *optional* Flips the polarity of the track's output, with or without effects [`false`] |
| `eq_low`, `eq_mid`, `eq_high` | number | *optional* 3-band EQ gains in dB, -12 to 12 [0] |
| `slots` | array of 10 | Each is `null` or one of `"Eq"`, `"Filter"`, `"Drive"`, `"Chorus"`, `"Delay"`, `"Reverb"`, `"Compressor"`, `"Limiter"`, `"Phaser"`, `"Flanger"` or `"Gate"` |
| `slot_enabled` | array of 10 | *optional* A slot that is off is skipped [all `true`] |
| `slot_mix` | array of 10 | *optional* Per-slot mix, 0 to 1 [all 1] |
| `compressor` | Compressor | *optional* The compressor settings (see below). Written by BeatCraft; an old file's `comp` amount is turned into these on load |
| `route_to` | number | *optional* OUT bus: 0 is Master, 1 to 125 another insert [0] |
| `send_to` | number or null | *optional* Aux SEND bus, 1 to 125, or null [null] |
| `send_amount` | number | *optional* Aux send level, 0 to 1 [0] |
| `comp_sidechain` | number | *optional* The insert, 1 to 125, whose output drives this insert's compressor instead of its own signal. Missing means the compressor hears its own track (and is not written) |

Routing (`route_to`, `send_to`, `comp_sidechain`) must not form a loop through OUT, SEND and sidechain
links (a sidechain from insert `s` into insert `t` counts as a link from `s` to `t`, since `s` must be
processed first). A project that
has one is repaired on load (see below).

### Compressor

| Field | Type | Meaning |
|---|---|---|
| `threshold_db` | number | -60 to 0 dB [-18] |
| `ratio` | number | 1 to 20; 1 does nothing [4] |
| `attack_ms` | number | 0.1 to 200 ms [5] |
| `release_ms` | number | 5 to 1000 ms [100] |
| `makeup_db` | number | 0 to 24 dB [0] |

The older single `comp` amount on an insert (0 to 1) is still read, once, by older files. BeatCraft
never writes it.

### AutomationLane

| Field | Type | Meaning |
|---|---|---|
| `name` | string | Shown in the automation list |
| `target` | string or object | `"MasterVolume"`, or an object such as `{"MixerVolume": 3}`, `{"MixerCutoff": 3}`, `{"MixerDelay": 3}`, `{"MixerReverb": 3}` or `{"ChannelVolume": 0}`, `"Tempo"`, `{"ChannelPan": 0}` or `{"ChannelCutoff": 0}`, where the number is the mixer track or channel index |
| `color` | `[r, g, b]` | Three numbers 0 to 255 |
| `points` | array of `{"tick", "value"}` | Breakpoints: `tick` in song ticks, `value` in the target's own range; each may also carry a `shape` (see AutoPoint below) |
| `muted` | boolean | *optional* [`false`] |

### AutomationClip

| Field | Type | Meaning |
|---|---|---|
| `track` | number | Playlist track, 0 to 499 |
| `start` | number | First tick in the song |
| `len` | number | Length in ticks, at least 1; the clip ends by tick 384000 |
| `target` | string or object | As for an AutomationLane. A clip whose channel is missing is dropped on load |
| `points` | array of `{"tick", "value"}` | Breakpoints: `tick` from the clip's start (0 to `len`), `value` 0 to 1, joined by the shape of each point. At most 4096 |
| `muted` | boolean | *optional* [`false`] |

### AutoPoint

| Field | Type | Meaning |
|---|---|---|
| `tick` | number | Position in ticks |
| `value` | number | The value |
| `shape` | string | *optional* How the segment that starts at this point reaches the next one: `"Linear"` (a straight line), `"Hold"` (the value stays and jumps at the next point) or `"Smooth"` (smoothstep). Only written when it is not `"Linear"`; a point without it is linear [`"Linear"`] |

Where an automation clip covers the playhead it wins over an automation lane with the same target.
A `Tempo` value maps 0 to 1 onto 20 to 400 BPM, a `ChannelPan` value onto hard left to hard right.

## A real excerpt

From the project built in [Your First Beat](Your-First-Beat):

```json
{
  "name": "Four on the Floor",
  "tempo": 120.0,
  "swing": 0.0,
  "master_volume": 0.8,
  "master_pitch": 0.0,
  "channels": [
    …
    {
      "name": "Sub bass",
      "kind": "Bass",
      "volume": 0.8,
      "pan": 0.0,
      "pitch": 0.0,
      "mute": false,
      "insert": 5,
      "color": [90, 170, 235],
      "params": {
        "attack": 0.003, "decay": 0.25, "sustain": 0.8,
        "release": 0.08, "cutoff": 0.35, "reso": 0.0, "tone": 0.5
      }
    }
  ],
  "patterns": [
    {
      "name": "Pattern 1",
      "steps": 16,
      "color": [96, 150, 200],
      "data": [
        {
          "steps": [0.8, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0],
          "notes": []
        },
        …
        {
          "steps": [0.0, …],
          "notes": [
            {"key": 36, "start": 48, "len": 48, "vel": 0.8},
            {"key": 36, "start": 144, "len": 48, "vel": 0.8},
            …
          ]
        }
      ]
    }
  ],
  "clips": [{"track": 0, "pattern": 0, "start": 0, "len": 3072}],
  "track_names": ["Track 1", "Track 2", …],
  "mixer": [
    {"name": "Master", "volume": 0.8, "pan": 0.0, "mute": false, "solo": false, "lowpass": 1.0,
     "delay": 0.0, "reverb": 0.0, "slots": ["Limiter", null, null, null, null, null, null, null, null, null]},
    …
    {"name": "Clap", "volume": 0.8, "pan": 0.0, "mute": false, "solo": false, "lowpass": 1.0,
     "delay": 0.0, "reverb": 0.25, "slots": ["Reverb", null, null, null, null, null, null, null, null, null]},
    …
  ]
}
```

(The real file is pretty-printed with one value per line and is longer; `…` marks parts left
out here.) The clip is 3072 ticks, 8 bars of 384.

## What is repaired on load

Every project is passed through `Project::sanitize` when it is opened by the app, the CLI or the
MCP server. It leaves a good project unchanged, and running it twice changes nothing more. The
rules, in order:

**Project**
- `tempo`: a value that is not a finite number becomes 140, then it is clamped to 20 to 400.
- `swing`: not finite becomes 0, then it is clamped to 0 to 1 and snapped to whole percent.
- `master_volume`: not finite becomes 0.8, then clamped to 0 to 1.
- `master_pitch`: not finite becomes 0, then clamped to -12 to 12.
- `count_in_bars`: the longest of 0, 1, 2 or 4 that is not above the value (3 becomes 2, 8 becomes 4).

**Mixer**
- `mixer` is cut or padded with fresh default tracks to exactly 127 entries. Each has exactly 10
  slots (padded with empty ones).
- `volume`, `lowpass`, `delay`, `reverb`, `drive`, `chorus`, `phaser`, `flanger`, `send_amount` and each `slot_mix` are clamped
  to 0 to 1 and `pan` and `stereo_sep` to -1 to 1. A value that is not finite is replaced by that
  track's default (volume 0.8, pan 0, lowpass 1, delay 0, reverb 0, stereo 0, `send_amount` 0).
- `gate_threshold_db` is clamped to -80 to 0 dB (not finite becomes -40), `eq_low`, `eq_mid` and `eq_high` are clamped to -12 to 12 dB, and `filter_reso` to 0 to 0.9 and
  `delay_feedback` to 0 to 0.88.
- `slots`, `slot_enabled` and `slot_mix` are padded or cut to 10 entries.
- `compressor` is repaired field by field, and an insert without one gets it from the old `comp` amount.
- `route_to` above 125 or pointing at the track itself goes to Master. `send_to` is cleared unless it
  names an insert from 1 to 125 other than the track itself.
- Loops are broken: a route or send that would lead back to its own track (through OUT and SEND links)
  is cleared. Tracks are checked in index order, and each link that would close a loop is dropped.
- `comp_sidechain` is cleared on Master and Current, when it names a track outside 1 to 125 or the
  track itself, and when it would close a loop through OUT, SEND and sidechain links.
- `loop_range` is clamped to the song and dropped when its end is not after its start.
- `track_mutes` and `track_solos` are cut or padded to 500 entries.
- `markers` are cut to 999, a `bar` past 999 is moved to 999, names are trimmed and cut to 48 characters
  (an empty name becomes "Marker"), and the list is sorted by bar.

**Playlist**
- `track_names` is cut or padded (`Track 1`, `Track 2`, …) to exactly 500.

**Channels**
- An empty `channels` list gets one Kick.
- `solo` is read as `false` when missing.
- `insert` is limited to 125. `volume` is clamped to 0 to 1 (not finite becomes 0.8), `pan` to
  -1 to 1 (not finite becomes 0), `pitch` to -24 to 24 (not finite becomes 0).
- If any of `attack`, `decay`, `sustain`, `release`, `cutoff`, `reso` or `tone` is not finite, all
  `params` of that channel are replaced by the instrument's defaults.
- `lfo_rate` is clamped to 0.05 to 20 Hz (not finite becomes 5) and `lfo_amount` to 0 to 1 (not
  finite becomes 0).
- A `sample`'s `root_key` is limited to 127. Its file is read again; a file that is missing or
  can't be read is not an error: the channel stays silent and keeps its path.

**Patterns**
- An empty `patterns` list gets one empty pattern; more than 999 are cut.
- `steps` becomes 16, 32 or 64: the smallest of those that is at least the stored number, or 64.
- `data` is cut to the number of channels and padded with empty rows, and every `steps` list is
  cut or padded with zeros to the pattern's length.
- Step velocities are clamped to 0 to 1 (not finite becomes 0).
- `step_pitch`, `step_pan` and `step_shift` are cut or padded with zeros to the pattern's length
  like `steps`, then clamped to their ranges (pitch also rounded to whole semitones; not finite
  becomes 0).
- Notes: `key` is limited to 127; `vel` is clamped to 0.05 to 1 (not finite becomes 0.8); `start`
  is limited to the last tick before bar 1000; `len` is clamped to at least 1 tick and so that the
  note ends no later than bar 1000.

**Clips**
- A clip is dropped if its `pattern` does not exist, its `track` is 500 or more, or its `start` is
  at or past bar 1000.
- The remaining clips get `len` clamped to at least 1 tick and so that they end no later than
  bar 1000.

So anything past bar 1000 is clamped (notes and clip lengths) or dropped (clips that start there).
Values are not checked for names, colours or `params` ranges beyond the rules above.
