# Command Reference

BeatCraft has 43 commands. The `beatcraft-cli run` program, the MCP `execute` and `batch` tools
and (for `song.export_wav`) `beatcraft-cli render` all run the same commands. Parameters are a JSON
object; results are a JSON object.

## Conventions

- **Indexes start at 0**: channels, patterns, steps, tracks, clips and mixer tracks. A fractional
  index is cut down to a whole number (`1.9` is `1`).
- **Steps are 1/16 notes**, 16 steps per bar, 4 per beat. A bar is 4 beats.
- **Key numbers** are MIDI-style, 0 to 127, and **key 60 is C5** (so 61 is C#5 and 36 is C3).
- **Bars count from 0** in parameters (`bar: 0` is the first bar).
- **Limits**: a song can be at most 1000 bars long, a project holds at most 999 patterns, the
  playlist has 500 tracks (0 to 499), a pattern has 16, 32 or 64 steps.
- **Mixer tracks**: 0 is Master, 1 to 125 are inserts, 126 is Current. Every track has 10 effect
  slots (0 to 9). A channel can be routed to 0 to 125.
- **`velocity: 0` clears a step.** Step velocity runs 0 to 1; any velocity above 0 lights the step.
- **Effect amounts need the effect loaded.** The `lowpass`, `delay` and `reverb` amounts of
  `mixer.set` only sound while the matching effect (filter, delay, reverb) is loaded in one of the
  track's slots with `mixer.load_fx`. Master starts with the limiter in slot 0. Insert tracks start
  with empty slots.
- **Numbers must be JSON numbers.** A required number that is missing or is not a number gives
  `missing number `name``. An optional number or boolean of the wrong type is ignored without an
  error.
- **Out-of-range values** are either clamped or rejected. Each command below says which, per
  parameter.
- **A command that returns an error changes nothing**, apart from the earlier steps of a `batch`
  (see [MCP Setup](MCP-Setup)).

### Errors shared by many commands

| Message | When |
|---|---|
| `missing number `x`` | A required numeric parameter `x` is missing or not a number |
| `missing `x`` | A required text parameter `x` is missing or not a string |
| `channel 9 doesn't exist (there are 5)` | An index is out of range or negative. The same form is used for `pattern`, `step`, `track`, `clip`, `mixer track` and `slot` |
| `unknown command `x` (list them with `list`)` | The command id does not exist |

## The commands

### project.new

Starts a new project, replacing the one in memory (or, through `run`, the project in the file).

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `template` | `"empty"` or `"demo"` | no | `"empty"` | `empty` is four drum channels (Kick, Clap, Hat, Snare), one 16-step pattern, no clips. `demo` is the built-in 16-bar song |

Result: the same summary object as `project.info`. Error: ``unknown template `x` ``.

```sh
beatcraft-cli run beat.json project.new '{"template": "demo"}'
```

```json
{
  "channels": [
    {
      "index": 0,
      "insert": 1,
      "kind": "Kick",
      "mute": false,
      "name": "Kick",
      "pan": 0.0,
      "solo": false,
      "volume": 0.800000011920929
    },
    {
      "index": 1,
      "insert": 2,
…
```

### project.info

Summary of the project. No parameters. Result fields: `name`, `tempo`, `swing`, `channels` (index,
name, kind, volume, pan, mute, solo, insert), `patterns` (index, name, steps, `bars`, `lit_steps`,
`notes`), `clips` (index, pattern, track, `bar`, `bars`, `muted`), `markers` (index, `bar`, name),
`tracks` (index, name, mute, solo; only the playlist tracks that are renamed, muted or soloed),
`automation_clips` (see [automation.set_points](#automationset_points)),
`song_bars`, `metronome` and `count_in_bars`. `bars` of a pattern is
its length in bars (it can be fractional, for example 1.25); a clip's `bar` is its first bar
(whole number, counted from 0) and its `bars` its length. Over MCP the same summary comes from
`inspect_project`.

```sh
beatcraft-cli run beat.json project.info
```

```json
{
  "channels": [
    {
      "index": 0,
      "insert": 1,
      "kind": "Kick",
      "mute": false,
      "name": "Kick",
      "pan": 0.0,
      "solo": false,
      "volume": 0.800000011920929
    },
    {
      "index": 1,
      "insert": 2,
…
```

### project.rename

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `name` | string | yes | | Any text. The app uses it for the saved file names |

Result: `{"name": …}`. Error: ``missing `name` ``.

```sh
beatcraft-cli run beat.json project.rename '{"name": "Night Drive"}'
```

```json
{
  "name": "Night Drive"
}
```

### project.set_tempo

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `bpm` | number | yes | | Clamped to 20 to 400. Fractions are kept |

Result: `{"tempo": …}`. Error: ``missing number `bpm` ``.

```sh
beatcraft-cli run beat.json project.set_tempo '{"bpm": 128}'
```

```json
{
  "tempo": 128.0
}
```

### project.set_swing

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `amount` | number | yes | | Clamped to 0 to 1, then snapped to the nearest whole percent. 0 is straight; 1 delays every odd 1/16 step by half a step |

Result: `{"swing": …}`, the snapped value (0.126 becomes 0.13). Error:
``missing number `amount` ``.

```sh
beatcraft-cli run beat.json project.set_swing '{"amount": 0.2}'
```

```json
{
  "swing": 0.20000000298023224
}
```

### channel.add

Adds an instrument channel at the end of the rack. It is routed to the next free mixer insert
(channel number + 1, never above 125) and every pattern gets an empty row for it. A second channel
of the same instrument is named "Kick 2", "Kick 3" and so on.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `kind` | string | yes | | `Kick`, `Snare`, `Clap`, `HiHat`, `OpenHat`, `Tom`, `Bass`, `Sub808`, `Lead`, `Pad`, `Pluck`, `Keys`, `Bell` or `Sampler` (silent until a file is loaded with `channel.load_sample`). Case, spaces, hyphens and underscores are ignored, so `open-hat` works. The display labels (`Hat`, `Open hat`, `Sub bass`, `808 bass`, `Saw lead`, `Warm pad`, `E-keys`, `FM bell`) work too |

Result: `{"channel": index, "name": …, "insert": …}`. Errors: ``missing `kind` ``,
``unknown instrument `x` `` (shown lower-cased with spaces and hyphens removed).

```sh
beatcraft-cli run beat.json channel.add '{"kind": "E-keys"}'
```

```json
{
  "channel": 4,
  "insert": 5,
  "name": "E-keys"
}
```

### channel.remove

Removes a channel and its steps and notes in every pattern. Later channels move down one index.
Their mixer routing does not change.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `channel` | number | yes | | Must exist |

Result: `{"channels": remaining count}`. Errors: the shared `channel N doesn't exist` form, and
`a project keeps at least one channel` when only one is left.

```sh
beatcraft-cli run beat.json channel.remove '{"channel": 3}'
```

```json
{
  "channels": 3
}
```

### channel.set

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `channel` | number | yes | | Must exist |
| `name` | string | no | unchanged | |
| `volume` | number | no | unchanged | Clamped to 0 to 1 (a new channel starts at 0.8) |
| `pan` | number | no | unchanged | Clamped to -1 (left) to 1 (right) |
| `pitch` | number | no | unchanged | Semitones, clamped to -24 to 24. It transposes the melodic instruments and the tom; the other drum sounds ignore it |
| `mute` | boolean | no | unchanged | |
| `solo` | boolean | no | unchanged | While any channel is soloed, only the soloed channels play. Several channels can be soloed at once. A soloed channel that is also muted stays silent |
| `insert` | number | no | unchanged | Mixer track, clamped to 0 to 125 (0 is Master; a negative number becomes 0) |
| `lfo_rate` | number | no | unchanged | LFO speed in Hz, 0.05 to 20 (a new channel starts at 5). Out of range is an error |
| `lfo_amount` | number | no | unchanged | LFO depth, 0 to 1. 0 (the default) turns the LFO off. Out of range is an error |
| `lfo_target` | string | no | unchanged | `pitch` (up to 2 semitones each way at amount 1) or `cutoff` (up to 3 octaves each way). Case is ignored |
| `root_key` | number | no | unchanged | 0 to 127: the key that plays the channel's sample at its own pitch. Needs a loaded sample |

The LFO is a sine that starts from zero on every note. Pitch moves every tonal instrument, the
sampler, and the kick, snare and tom; the hats and clap are noise and do not change. Cutoff moves
the channel filter of the tonal instruments and the sampler; the drums have no channel filter.

Result: `{"channel", "name", "volume", "pan", "pitch", "mute", "solo", "insert", "lfo", "sample"}`
with the stored values. `lfo` is `{"rate", "amount", "target"}`; `sample` is `null` or the object that
`channel.load_sample` returns. Errors: `` `lfo_rate` must be a number from 0.05 to 20 `` (the same
form for `lfo_amount`), ``unknown lfo_target `x` (pitch or cutoff)``, `` `root_key` must be a whole
number from 0 to 127 (60 = C5) ``, and `channel N has no sample: load one with channel.load_sample
first`. When one of these fails nothing is changed.

Channel solo works in the rack, in song playback and in exports. In the app, right-clicking a
channel's LED solos that channel alone; the command sets one channel's flag and leaves the others.

```sh
beatcraft-cli run beat.json channel.set '{"channel": 0, "name": "Big Kick", "volume": 0.9, "pan": -0.2}'
```

```json
{
  "channel": 0,
  "insert": 1,
  "lfo": {
    "amount": 0.0,
    "rate": 5.0,
    "target": "pitch"
  },
  "mute": false,
  "name": "Big Kick",
  "pan": -0.20000000298023224,
  "pitch": 0.0,
  "sample": null,
  "solo": false,
  "volume": 0.8999999761581421
}
```

### channel.clone

Copies a channel's instrument, sound settings (volume, pan, pitch, envelope and filter), colour and
mixer track to a new channel right below it, named "<name> copy". The copy has no steps or notes in
any pattern, and it is not soloed (its mute is copied). The channels below move down one index,
together with their steps, notes and automation lanes.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `channel` | number | yes | | Must exist |

Result: `{"channel": index of the copy, "name", "kind", "insert", "channels": new count}`. Error:
the shared `channel N doesn't exist` form.

```sh
beatcraft-cli run beat.json channel.clone '{"channel": 0}'
```

```json
{
  "channel": 1,
  "channels": 5,
  "insert": 1,
  "kind": "Kick",
  "name": "Kick copy"
}
```

### channel.move

Moves a channel to another position in the rack. Its steps and notes in every pattern and its
automation lanes go with it, so the song sounds the same. The channels in between shift by one.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `channel` | number | yes | | The channel to move. Must exist |
| `to` | number | yes | | Its new index. Must be an existing index (0 to the channel count minus 1) |

Result: `{"channel": new index, "name", "order": channel names from first to last}`. Errors: the
shared `channel N doesn't exist` form, and `position N doesn't exist (there are M)` for `to`. A
refused move changes nothing. In the app, drag a channel's name up or down, or use Move up and Move
down in its menu.

The example starts from an empty project after the `channel.clone` above.

```sh
beatcraft-cli run beat.json channel.move '{"channel": 3, "to": 0}'
```

```json
{
  "channel": 0,
  "name": "Hat",
  "order": [
    "Hat",
    "Kick",
    "Kick copy",
    "Clap",
    "Snare"
  ]
}
```

### channel.load_sample

Reads a WAV file and makes the channel a Sampler that plays it. PCM files at 8, 16, 24 or 32 bits
and 32-bit float files are read, mono or stereo, at 1 kHz to 384 kHz, up to 16,000,000 frames.
The audio is kept in memory; the project file saves the full path and the root key, not the audio,
and reads the file again when the project is opened. If the file is missing or unreadable then,
the project still opens: the channel is silent and `project.info` shows the reason in its
`sample.error`.

The root key plays the file at its own pitch; other keys play it faster or slower (linear
interpolation), so an octave up plays it twice as fast and ends in half the time. The channel's
envelope, filter, volume, pan, pitch and LFO apply. With the filter fully open (the default) and no
cutoff LFO the file is not filtered. A channel that was another instrument takes the Sampler's
envelope (instant attack, full sustain, 0.3 s release) and keeps its LFO. A channel still named
after its instrument (or after its previous file) is renamed after the file.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `channel` | number | yes | | Must exist |
| `path` | string | yes | | A `.wav` file. A relative path is read from the current folder and saved as a full path |
| `root_key` | number | no | 60 (C5) | 0 to 127. Out of range is an error |

Result: `{"channel", "kind": "Sampler", "name", "sample"}`, where `sample` is `{"path", "file",
"root_key", "root_name", "loaded", "error", "frames", "rate", "stereo", "seconds"}`. Errors:
``missing `path` ``, `<path>: file not found`, `<path>: not a WAV file we can read (…)`,
`unsupported sample format`, `only mono or stereo files can be loaded`, `too long`, and the
`root_key` error of `channel.set`. When the file cannot be read the channel is not changed. A
confined MCP server (see [MCP Setup](MCP-Setup)) reads samples only inside its read roots, both
here and when it opens a project.

```sh
beatcraft-cli run beat.json channel.load_sample '{"channel": 0, "path": "loop.wav"}'
```

```json
{
  "channel": 0,
  "kind": "Sampler",
  "name": "loop",
  "sample": {
    "error": null,
    "file": "loop.wav",
    "frames": 44100,
    "loaded": true,
    "path": "/home/you/beats/loop.wav",
    "rate": 44100,
    "root_key": 60,
    "root_name": "C5",
    "seconds": 1.0,
    "stereo": true
  }
}
```

### pattern.add

Adds an empty 16-step pattern at the end. It is named "Pattern N" unless you give a name.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `name` | string | no | `Pattern N` | |

Result: `{"pattern": index, "name": …}`. Error: `a project holds at most 999 patterns`.

```sh
beatcraft-cli run beat.json pattern.add '{"name": "Verse"}'
```

```json
{
  "name": "Verse",
  "pattern": 1
}
```

### pattern.set_steps

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `count` | number | yes | | Exactly 16, 32 or 64; anything else is an error. Making a pattern shorter drops the lit steps past the new end; notes are kept |

Result: `{"pattern", "steps"}`. Error: `count must be 16, 32 or 64`.

```sh
beatcraft-cli run beat.json pattern.set_steps '{"pattern": 0, "count": 32}'
```

```json
{
  "pattern": 0,
  "steps": 32
}
```

### pattern.clone

Copies a pattern (its name, steps and notes) to the end of the list. The copy is named
`<name> copy` and gets the next colour. Playlist clips keep playing the original.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Must exist |

Result: `{"pattern": index of the copy, "name": …}`. Error: `a project holds at most 999 patterns`.

The example starts from a project with one pattern added (two patterns in all).

```sh
beatcraft-cli run beat.json pattern.clone '{"index": 1}'
```

```json
{
  "name": "Verse copy",
  "pattern": 2
}
```

### pattern.rename

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Must exist |
| `name` | string | yes | | Spaces at the start and end are removed. A name that is empty after that is an error |

Result: `{"pattern", "name"}`. Errors: ``missing `name` `` when the name is absent, and
`the pattern name can't be empty`.

```sh
beatcraft-cli run beat.json pattern.rename '{"index": 2, "name": "  Chorus "}'
```

```json
{
  "name": "Chorus",
  "pattern": 2
}
```

### pattern.remove

Removes a pattern and every playlist clip that plays it. Later patterns move down one index, and
the clips that play them follow. A project always keeps at least one pattern.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Must exist |

Result: `{"patterns": remaining count, "clips_removed": clips that were dropped}`. Error:
`a project keeps at least one pattern` when it is the last one.

The example starts from a project with three patterns, and no clips.

```sh
beatcraft-cli run beat.json pattern.remove '{"index": 1}'
```

```json
{
  "clips_removed": 0,
  "patterns": 2
}
```

### step.set

Lights or clears one step of a channel.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `channel` | number | yes | | Must exist |
| `step` | number | yes | | Must be inside the pattern (0 to steps - 1); otherwise an error |
| `velocity` | number | no | 0.8 | Clamped to 0 to 1. 0 clears the step |

Result: `{"pattern", "channel", "lit_steps": [every lit step of that channel]}`. Steps are played
together with the channel's notes, but the app's channel rack hides the step buttons of a channel
that has notes.

```sh
beatcraft-cli run beat.json step.set '{"pattern": 0, "channel": 0, "step": 4, "velocity": 0.9}'
```

```json
{
  "channel": 0,
  "lit_steps": [
    4
  ],
  "pattern": 0
}
```

### step.fill

Lights every Nth step and clears all the others of that channel in the pattern.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `channel` | number | yes | | Must exist |
| `every` | number | yes | | Raised to at least 1 |
| `offset` | number | no | 0 | First lit step; negative becomes 0. Past the end of the pattern nothing is lit (and everything is cleared) |
| `velocity` | number | no | 0.8 | Clamped to 0 to 1. With 0 the result clears the whole channel |

Result: same as `step.set`.

```sh
beatcraft-cli run beat.json step.fill '{"pattern": 0, "channel": 2, "every": 4, "offset": 2}'
```

```json
{
  "channel": 2,
  "lit_steps": [
    2,
    6,
    10,
    14
  ],
  "pattern": 0
}
```

### step.set_param

Sets a step's own pitch, pan or shift, on one step, a range of steps or the whole channel. These
values sit beside the step's velocity (see [Sound Engine](Sound-Engine)); all are 0 in a new step.
They only play on lit steps.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `channel` | number | yes | | Must exist |
| `param` | string | yes | | `pitch`, `pan` or `shift`; anything else is an error |
| `value` | number | yes | | `pitch`: semitones, rounded and clamped to -12 to 12. `pan`: clamped to -1 (left) to 1 (right). `shift`: start delay as a fraction of a step, clamped to 0 to 0.95 |
| `step` | number | no | | One step. Must be inside the pattern; otherwise an error. Takes the place of `from` and `to` |
| `from` | number | no | 0 | First step of the range. Must be inside the pattern |
| `to` | number | no | last step | Last step of the range. Must be inside the pattern and not before `from` |

Out-of-range values are clamped, the same way `step.set` clamps velocity; a step outside the
pattern is an error. Result: `{"pattern", "channel", "param", "from", "to", "value"` (after
clamping)`, "values": [that value for every step of the channel]}`.

```sh
beatcraft-cli run beat.json step.set_param '{"pattern": 0, "channel": 2, "param": "shift", "value": 0.3, "from": 1, "to": 3}'
```

```json
{
  "channel": 2,
  "from": 1,
  "param": "shift",
  "pattern": 0,
  "to": 3,
  "value": 0.3,
  "values": [0.0, 0.3, 0.3, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
}
```

### note.add

Adds a piano-roll note. Notes are kept in order of creation, and the pattern grows to the next
whole beat past the last note.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `channel` | number | yes | | Must exist |
| `key` | number | yes | | 0 to 127; outside that range is an error (60 = C5) |
| `start_step` | number | yes | | In 1/16 steps. Negative is clamped to 0. Fractions are allowed (a step is 24 ticks) |
| `length_steps` | number | no | 1 | In 1/16 steps, raised to at least 0.5 |
| `velocity` | number | no | 0.8 | Clamped to 0.05 to 1 |

Result: `{"pattern", "channel", "notes": notes in that channel, "pattern_bars": pattern length in bars}`.
Error: `the note must end before bar 1000` when start plus length passes bar 1000.

```sh
beatcraft-cli run beat.json note.add '{"pattern": 0, "channel": 4, "key": 36, "start_step": 2, "length_steps": 2}'
```

```json
{
  "channel": 4,
  "notes": 1,
  "pattern": 0,
  "pattern_bars": 1.0
}
```

### note.clear

Removes all notes and clears all steps of a channel in a pattern, and puts the steps' pitch, pan and
shift (see `step.set_param`) back to neutral.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `channel` | number | yes | | Must exist |

Result: `{"pattern", "channel"}`.

```sh
beatcraft-cli run beat.json note.clear '{"pattern": 0, "channel": 4}'
```

```json
{
  "channel": 4,
  "pattern": 0
}
```

### clip.add

Places a pattern on the playlist. Clips may overlap, and the same pattern can be placed many times.
In song mode every clip plays, whatever its track.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `pattern` | number | yes | | Must exist |
| `track` | number | yes | | 0 to 499; otherwise an error |
| `bar` | number | yes | | First bar, counted from 0. Negative is clamped to 0, fractions are cut down |
| `bars` | number | no | the pattern's length | Length in bars, raised to at least 0.25 |

Result: `{"clip": index, "song_bars": total length of the song in bars}`. Error:
`the playlist ends at bar 1000` when the clip would end past bar 1000.

```sh
beatcraft-cli run beat.json clip.add '{"pattern": 0, "track": 0, "bar": 0, "bars": 4}'
```

```json
{
  "clip": 0,
  "song_bars": 4
}
```

### clip.remove

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Position in the clips list (see `project.info`); later clips move down one |

Result: `{"clips": remaining count}`. Error: `clip N doesn't exist (there are M)`.

```sh
beatcraft-cli run beat.json clip.remove '{"index": 0}'
```

```json
{
  "clips": 0
}
```

### clip.move

Moves a playlist clip to another first bar, another track, or both. Give `start`, `track` or
both; the one you leave out stays as it is. Clips may overlap after a move.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Position in the clips list (see `project.info`) |
| `start` | number | no | unchanged | New first bar, counted from 0. Negative is clamped to 0, fractions are cut down |
| `track` | number | no | unchanged | 0 to 499; otherwise an error |

Result: `{"clip", "track", "bar", "song_bars"}`. Errors: ``clip.move needs `start` (bar) or `track` `` when
neither is given, and `the playlist ends at bar 1000` when the clip would end past bar 1000. A
refused move changes nothing.

The examples start from one clip, `clip.add` with `{"pattern": 0, "track": 0, "bar": 0, "bars": 4}`.

```sh
beatcraft-cli run beat.json clip.move '{"index": 0, "start": 2, "track": 1}'
```

```json
{
  "bar": 2,
  "clip": 0,
  "song_bars": 6,
  "track": 1
}
```

### clip.resize

Changes a clip's length, the point in its pattern where it starts playing (`offset`), or both.
Give `len`, `offset` or both; the one you leave out stays as it is. A pattern shorter than the clip
loops from its offset.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Position in the clips list |
| `len` | number | no | unchanged | Length in bars. Raised to at least 0.25; cut down to a whole tick (1/384 of a bar) |
| `offset` | number | no | unchanged | Bars into the pattern where playback starts (0.5 is half a bar). Negative is clamped to 0 |

Result: `{"clip", "bars", "offset_bars", "song_bars"}`. Errors: ``clip.resize needs `len` (bars) or `offset` (bars) `` when neither is given,
`the playlist ends at bar 1000` when the new length runs past bar 1000, and
`offset must be before bar 1000`. A refused resize changes nothing.

The examples start from one clip, `clip.add` with `{"pattern": 0, "track": 0, "bar": 0, "bars": 4}`.

```sh
beatcraft-cli run beat.json clip.resize '{"index": 0, "len": 2, "offset": 0.5}'
```

```json
{
  "bars": 2.0,
  "clip": 0,
  "offset_bars": 0.5,
  "song_bars": 2
}
```

### clip.duplicate

Copies a playlist clip onto the same track, with the same pattern, length and offset. The copy
starts right after the original ends, unless you give `start`. The copy plays the same pattern, so
changing that pattern changes both clips. For an independent copy, run `pattern.clone` and then
`clip.add` with the new pattern.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Position in the clips list |
| `start` | number | no | right after the clip | First bar of the copy, counted from 0. Negative is clamped to 0, fractions are cut down |

Result: `{"clip": index of the copy, "track", "bar", "song_bars"}`. Error:
`the playlist ends at bar 1000` when the copy would not fit. A refused duplicate adds nothing.

The examples start from one clip, `clip.add` with `{"pattern": 0, "track": 0, "bar": 0, "bars": 4}`.

```sh
beatcraft-cli run beat.json clip.duplicate '{"index": 0}'
```

```json
{
  "bar": 4,
  "clip": 1,
  "song_bars": 8,
  "track": 0
}
```

### clip.set

Mutes or unmutes one playlist clip. A muted clip stays where it is, drawn dimmed in the playlist,
and is silent in song playback and in exports.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | number | yes | | Position in the clips list |
| `muted` | boolean | yes | | `true` mutes, `false` unmutes |

Result: `{"clip", "muted"}`. Errors: the shared `clip N doesn't exist` form, ``missing `muted` (true
or false)`` when it is absent, and ``muted` must be true or false`` for another type.

```sh
beatcraft-cli run beat.json clip.set '{"index": 0, "muted": true}'
```

```json
{
  "clip": 0,
  "muted": true
}
```

### track.set

Mutes, solos or renames a playlist track. A muted track's clips are silent. While any track is
soloed, only the clips on soloed tracks play; a soloed track that is also muted stays silent. This
works in song playback and in exports, and is separate from the mixer's mute and solo. In the app,
click a track's LED to mute it and right-click it to solo that track alone.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `track` | number | yes | | 0 to 499 |
| `mute` | boolean | no | unchanged | |
| `solo` | boolean | no | unchanged | Sets this track's flag only; other soloed tracks stay soloed |
| `name` | string | no | unchanged | Spaces at the ends are removed; it can't be empty |

At least one of `mute`, `solo` and `name` is needed. Result: `{"track", "name", "mute", "solo"}`.
Errors: the shared `track N doesn't exist` form, ``track.set needs `mute`, `solo` or `name` ``,
`the track name can't be empty`, ``mute` must be true or false`` (or `solo`) and ``name` must be
text``. A refused command changes nothing.

```sh
beatcraft-cli run beat.json track.set '{"track": 0, "name": "Drums", "solo": true}'
```

```json
{
  "mute": false,
  "name": "Drums",
  "solo": true,
  "track": 0
}
```

### automation.add

Places an automation clip on a playlist track. An automation clip holds a curve and a target. While
the song plays over the clip, the curve sets the target; where no automation clip covers the
playhead, the target keeps its own value. The new curve starts flat at the target's current value
(two points, at the clip's start and end). Automation clips only act in song mode.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `track` | number | yes | | 0 to 499; otherwise an error |
| `bar` | number | yes | | First bar, a whole number from 0 to 1000; fractions and negative numbers are refused |
| `bars` | number | no | 4 | Length in bars, above 0; cut down to a whole tick (1/384 of a bar) |
| `target` | text | yes | | What the curve moves, see below |

Targets:

| `target` | What it moves | Curve 0 to 1 means |
|---|---|---|
| `master.volume` | The master volume | The fader position, as `mixer.set` `volume` (0.8 is 0 dB) |
| `tempo` | The song tempo | 20 BPM to 400 BPM, in a straight line |
| `channel.<n>.volume` | Channel `n`'s volume | The channel volume, as `channel.set` `volume` |
| `channel.<n>.pan` | Channel `n`'s pan | Hard left to hard right; 0.5 is centred |
| `channel.<n>.cutoff` | The filter cutoff of channel `n`'s instrument; refused for a drum channel, whose voices have no filter | Closed to open |
| `mixer.<n>.volume` | Mixer track `n`'s fader (0 is Master) | The fader position |

`mixer.<n>.cutoff`, `mixer.<n>.delay` and `mixer.<n>.reverb` are accepted too, for the amounts of
those effects. When two automation clips cover the playhead with the same target, the one added
later wins. A clip on a muted playlist track does nothing. Automation clips also count towards the
song's length.

Result: `{"clip": index, "target", "value": the starting value, "len_ticks", "song_bars"}`. Errors:
``unknown automation target `x` (use master.volume, tempo, …)`` for a name it does not know,
`channel 9 doesn't exist (there are 4)` for a missing channel,
`` `channel.0.cutoff`: a drum channel has no filter, so its cutoff can't be automated ``, `the mixer has no track for …` for a
mixer track past 126, `` `bars` must be a number above 0 ``, and `the playlist ends at bar 1000`.
A refused add adds nothing.

```sh
beatcraft-cli run beat.json automation.add '{"track": 1, "bar": 0, "bars": 1, "target": "master.volume"}'
```

```json
{
  "clip": 0,
  "len_ticks": 384,
  "song_bars": 1,
  "target": "master.volume",
  "value": 0.800000011920929
}
```

### automation.set_points

Replaces the curve of an automation clip. Each point has a shape for the segment that starts there:
a straight line (the default), a hold (the value stays and jumps at the next point) or a smooth ease
(smoothstep). Before the first point and after the last the value holds.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `clip` | number | yes | | Position in the automation clips list |
| `points` | list | yes | | 1 to 4096 points, each `{"tick", "value", "shape"}` or `[tick, value]`, in any order (they are sorted). `shape` is optional: `"linear"`, `"hold"` or `"smooth"`; the `[tick, value]` form is linear |

`tick` is a whole number of ticks from the clip's start, 0 to the clip's length (96 per beat, 384
per bar). `value` is 0 to 1. Any point out of range refuses the whole list, for example
``point 0: `tick` must be a whole number from 0 to the clip's length (384)``; a refused curve
changes nothing. An unknown shape is refused too, naming the point: ``point 1: `shape` must be linear, hold or smooth``.

Result: the clip, as listed in `project.info` under `automation_clips`: `{"clip", "track",
"target", "bar", "bars", "len_ticks", "muted", "points"}`, every point as `{"tick", "value", "shape"}`.

The example starts from the clip of the `automation.add` example: the master volume rises from
silence to full over the bar.

```sh
beatcraft-cli run beat.json automation.set_points '{"clip": 0, "points": [{"tick": 0, "value": 0.0}, {"tick": 384, "value": 1.0}]}'
```

```json
{
  "bar": 0.0,
  "bars": 1.0,
  "clip": 0,
  "len_ticks": 384,
  "muted": false,
  "points": [
    {
      "shape": "linear",
      "tick": 0,
      "value": 0.0
    },
    {
      "shape": "linear",
      "tick": 384,
      "value": 1.0
    }
  ],
  "target": "master.volume",
  "track": 1
}
```

### automation.remove

Removes an automation clip. Later clips move down one place in the list.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `clip` | number | yes | | Position in the automation clips list |

Result: `{"automation_clips": how many are left}`.

```sh
beatcraft-cli run beat.json automation.remove '{"clip": 0}'
```

```json
{
  "automation_clips": 0
}
```

### mixer.set

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `insert` | number | yes | | 0 (Master) to 126 (Current); otherwise an error |
| `volume` | number | no | unchanged | Fader position, clamped to 0 to 1. 0.8 is 0 dB, 1 is about +5.8 dB |
| `pan` | number | no | unchanged | Clamped to -1 to 1 |
| `lowpass` | number | no | unchanged | Clamped to 0 to 1; 1 is open. Needs the low-pass filter loaded |
| `delay` | number | no | unchanged | Wet amount, clamped to 0 to 1. Needs the delay loaded |
| `reverb` | number | no | unchanged | Wet amount, clamped to 0 to 1. Needs the reverb loaded |
| `eq_low`, `eq_mid`, `eq_high` | number | no | unchanged | 3-band EQ gain in dB, clamped to -12 to 12. Needs the 3-band EQ loaded |
| `drive` | number | no | unchanged | Soft clipper amount, clamped to 0 to 1. Needs the soft clipper loaded |
| `chorus` | number | no | unchanged | Stereo chorus amount, clamped to 0 to 1. Needs the stereo chorus loaded |
| `phaser` | number | no | unchanged | Phaser amount, **rejected** unless it is from 0 to 1. Needs the phaser loaded |
| `flanger` | number | no | unchanged | Flanger amount, **rejected** unless it is from 0 to 1. Needs the flanger loaded |
| `gate_threshold` | number | no | unchanged | Noise gate threshold in dB, **rejected** unless it is from -80 to 0. Needs the noise gate loaded |
| `invert` | boolean | no | unchanged | Flips the polarity of the track's output; works without any effect loaded |
| `stereo_sep` | number | no | unchanged | Stereo width, clamped to -1 to 1: -1 is mono, 0 is normal, 1 is wide |
| `route_to` | number | no | unchanged | OUT bus: 0 (Master) or an insert from 1 to 125 (values above 125 become 125). Routing a track to itself is ignored; **rejected** when it would close a loop back to this track (through OUT or SEND links) |
| `send_to` | number or null | no | unchanged | Aux SEND bus, an insert from 1 to 125, or `null` to clear it. Out-of-range values and a send to itself are ignored; **rejected** when it would close a loop |
| `send_amount` | number | no | unchanged | Aux send level, clamped to 0 to 1. Only heard while `send_to` is set |
| `comp` | number | no | unchanged | Older single compressor amount, clamped to 0 to 1. Sets all five compressor settings from it (threshold, ratio and makeup gain follow the amount; attack 5 ms, release 90 ms). Needs the compressor loaded to be heard |
| `comp_threshold` | number | no | unchanged | Compressor threshold in dB, **rejected** unless it is from -60 to 0. Needs the compressor loaded |
| `comp_ratio` | number | no | unchanged | Compressor ratio, **rejected** unless it is from 1 to 20 (1 does nothing) |
| `comp_attack` | number | no | unchanged | Attack in milliseconds, **rejected** unless it is from 0.1 to 200 |
| `comp_release` | number | no | unchanged | Release in milliseconds, **rejected** unless it is from 5 to 1000 |
| `comp_makeup` | number | no | unchanged | Makeup gain in dB, **rejected** unless it is from 0 to 24 |
| `comp_sidechain` | number or null | no | unchanged | Sidechain source of the compressor: another insert from 1 to 125 whose output (after its fader, even while muted) drives the compressor instead of this track's own level, or `null` to key from the track itself. Only on inserts 1 to 125. **Rejected** when it is neither a number nor `null`, when it is not another insert from 1 to 125, or when it would close a loop (the source must be processed first, so a source that this track feeds through OUT, SEND or another sidechain is refused, counting a `route_to` or `send_to` given in the same call). Needs the compressor loaded |
| `mute` | boolean | no | unchanged | |
| `solo` | boolean | no | unchanged | Solo on Master is stored but does nothing |

Result: `{"insert", "name", "volume_db", "pan", "mute", "solo", "route_to", "send_to", "comp_sidechain", "phaser", "flanger", "gate_threshold", "invert"}`. `volume_db` is `null` when the
fader is at 0. Numbers are stored as 32-bit floats and printed as their nearest 64-bit value, so
`-0.3` can appear as `-0.30000001192092896`. The other effect amounts are stored but not repeated in the result.

```sh
beatcraft-cli run beat.json mixer.set '{"insert": 1, "volume": 0.6, "pan": -0.3}'
```

```json
{
  "comp_sidechain": null,
  "flanger": 0.5,
  "gate_threshold": -40.0,
  "insert": 1,
  "invert": false,
  "mute": false,
  "name": "Kick",
  "pan": -0.30000001192092896,
  "phaser": 0.5,
  "route_to": 0,
  "send_to": null,
  "solo": false,
  "volume_db": -7.496324062347412
}
```

### mixer.load_fx

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `insert` | number | yes | | 0 to 126 |
| `slot` | number | yes | | 0 to 9 |
| `fx` | string | no | empty slot | `eq`, `filter` (or `lowpass`), `drive` (or `clipper`), `chorus`, `delay`, `reverb`, `compressor`, `limiter`, `phaser`, `flanger`, `gate`, or `none`; case is ignored. `none`, an empty string, or leaving `fx` out empties the slot |

Result: `{"insert", "slot", "fx": label or null}`. The labels are "3-band EQ", "Low-pass filter",
"Soft clipper", "Stereo chorus", "Echo delay", "Room reverb", "Compressor", "Soft limiter", "Phaser", "Flanger" and "Noise gate".
Error: ``unknown effect `x` ``. Effects run in slot order on Master and on every insert track.

```sh
beatcraft-cli run beat.json mixer.load_fx '{"insert": 1, "slot": 0, "fx": "delay"}'
```

```json
{
  "fx": "Echo delay",
  "insert": 1,
  "slot": 0
}
```

### transport.metronome

Turns the metronome click on or off. The click sounds on every beat of live playback, with the bar's
first beat higher. It is saved with the project (`metronome` in the project file), and it is never
heard in an export. Same as the MET button and ⌘M / Ctrl+M in the app.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `on` | boolean | yes | | `true` turns the click on, `false` off |

Result: `{"metronome": …}`, the new setting. Error: ``missing `on` (true or false)`` when `on` is missing
or not a boolean. A command that fails changes nothing.

```sh
beatcraft-cli run beat.json transport.metronome '{"on": true}'
```

```json
{
  "metronome": true
}
```

### transport.count_in

Sets the count-in: when live playback starts (play after a stop or a pause), it plays clicks for
that many bars before the song or pattern starts. The playhead stays where it was during the count-in,
the clicks sound even when the metronome is off, and the first bar's click is the accented one. The
count-in is saved with the project (`count_in_bars`) and never affects an export. Same as the CNT
button and ⌘P / Ctrl+P in the app, where the right-click menu picks the length.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `bars` | number | yes | | One of `0`, `1`, `2` or `4`. `0` turns the count-in off. Any other number is refused |

Result: `{"count_in_bars": …}`, the new setting. Errors: ``missing number `bars` `` when `bars` is
missing, and `bars must be 0, 1, 2 or 4` for any other value (3, 8, -1, 1.5). A refused value changes
nothing. A project file that holds another value loads with the nearest offered length below it (3
becomes 2).

```sh
beatcraft-cli run beat.json transport.count_in '{"bars": 2}'
```

```json
{
  "count_in_bars": 2
}
```

### transport.set_loop

Sets the loop range, the same range the playlist ruler draws (right-drag on the ruler, or Cmd/Ctrl-drag).
It is stored in the project as `loop_range`, in ticks. Playback loops it only when song mode and loop
playback are on; `song.export_wav` renders it when `use_loop` is true.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `from_bar` | integer | with `to_bar` | | First bar of the loop, counted from 0 |
| `to_bar` | integer | with `from_bar` | | Bar where the loop ends. It is not part of the loop: `from_bar` 1 and `to_bar` 3 loop the bars numbered 1 and 2 (counted from 0) |

Give both numbers to set the loop, or neither (or `null`) to clear it. Result: `{"from_bar", "to_bar"}`, or
both `null` after a clear. Errors: ``give both `from_bar` and `to_bar`, or neither to clear the loop`` when
only one is given, `from_bar must be before to_bar`, and a `from_bar` or `to_bar` that is a fraction, a
negative number or past the song's limit of 1000 bars is refused with ``must be a whole number of bars from
0 to 1000``. A refused value changes nothing.

```sh
beatcraft-cli run beat.json transport.set_loop '{"from_bar": 0, "to_bar": 4}'
```

```json
{
  "from_bar": 0,
  "to_bar": 4
}
```

### marker.add

Adds a named time marker at the start of a bar. Markers are kept sorted by bar, so indexes can shift
when one is added or moved; a new marker goes after any marker already at its bar. The playlist draws
them as flags on the ruler, and their right-click menu sets the loop from one marker to the next.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `bar` | integer | yes | | Bar counted from 0. 1000 is taken as 999, the song's last bar |
| `name` | string | no | `Marker N` | Trimmed and cut to 48 characters |

Result: `{"marker", "bar", "name", "markers"}`, where `marker` is the new marker's index and `markers` the
count. Errors: ``missing `bar` ``, ``must be a whole number of bars from 0 to 1000``, ``the marker name
can't be empty``, ``name` must be text``, and `a project holds at most 999 markers`.

```sh
beatcraft-cli run beat.json marker.add '{"bar": 8, "name": "Chorus"}'
```

```json
{
  "bar": 8,
  "marker": 0,
  "markers": 1,
  "name": "Chorus"
}
```

### marker.rename

Renames a time marker.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | integer | yes | | The marker, as listed by `project.info` |
| `name` | string | yes | | Trimmed and cut to 48 characters |

Result: `{"marker", "bar", "name"}`. Errors: `marker N doesn't exist`, ``missing `name` `` and `the marker
name can't be empty`.

```sh
beatcraft-cli run beat.json marker.rename '{"index": 0, "name": "Drop"}'
```

```json
{
  "bar": 8,
  "marker": 0,
  "name": "Drop"
}
```

### marker.move

Moves a time marker to another bar. The list is sorted again, and the result gives the marker's new index.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | integer | yes | | The marker, as listed by `project.info` |
| `bar` | integer | yes | | Bar counted from 0. 1000 is taken as 999 |

Result: `{"marker", "bar", "name"}`. Errors: `marker N doesn't exist`, ``missing `bar` `` and ``must be a
whole number of bars from 0 to 1000``.

```sh
beatcraft-cli run beat.json marker.move '{"index": 0, "bar": 16}'
```

```json
{
  "bar": 16,
  "marker": 0,
  "name": "Drop"
}
```

### marker.remove

Removes a time marker.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `index` | integer | yes | | The marker, as listed by `project.info` |

Result: `{"removed", "markers"}`: the removed marker's name and the count left. Error: `marker N doesn't
exist (there are M)`.

```sh
beatcraft-cli run beat.json marker.remove '{"index": 0}'
```

```json
{
  "markers": 0,
  "removed": "Drop"
}
```

### song.export_wav

Renders the song to a stereo WAV file, playing the arrangement once from the start and adding a
2-second tail. An existing file is overwritten. By default it renders the whole song at 44.1 kHz, 16-bit.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `path` | string | yes | | Where to write the file. The folder must exist |
| `from_bar` | integer | no | 0 | First bar to render. Can be given alone |
| `to_bar` | integer | no | the song's end | Bar where the render stops (exclusive). Can be given alone |
| `use_loop` | boolean | no | `false` | `true` renders the loop range from `transport.set_loop` instead of the whole song |
| `sample_rate` | integer | no | 44100 | `44100` or `48000` |
| `bits` | integer | no | 16 | `16` or `24`: 24-bit PCM, three bytes per sample, little-endian |

A range keeps everything the song sounds inside it, including notes that started before the range and
their tails, so the file is the same sound as the whole export, cut to the range. A range end past the
song's last bar is cut at the song's end. `use_loop` cannot be combined with `from_bar` or `to_bar`.

Result: `{"path", "seconds": length including the tail, "measured_bpm", "from_bar", "to_bar", "sample_rate", "bits"}`.
`from_bar` and `to_bar` are the rendered range (`to_bar` after the cut at the song's end). `measured_bpm` is the
project's tempo measured from the rendered length, rounded to a whole number, or `null` when it
falls outside 20 to 400 (the tempo range). Errors: `the playlist is empty: add clips first`, ``missing `path` ``,
``use either `use_loop` or `from_bar`/`to_bar`, not both``, ``there is no loop range: set one with transport.set_loop first``,
`from_bar must be before to_bar`, ``` `sample_rate` must be 44100 or 48000 ```, ``` `bits` must be 16 or 24 ```, the
operating system's message if the file cannot be written (for example
`No such file or directory (os error 2)`) and `the song is too long for a WAV file`.

```sh
beatcraft-cli run beat.json song.export_wav '{"path": "beat.wav"}'
beatcraft-cli run beat.json song.export_wav '{"path": "loop-48k-24.wav", "use_loop": true, "sample_rate": 48000, "bits": 24}'
```

```json
{
  "bits": 16,
  "from_bar": 0.0,
  "measured_bpm": 140.0,
  "path": "beat.wav",
  "sample_rate": 44100,
  "seconds": 3.7142856121063232,
  "to_bar": 1.0
}
```

### song.export_midi

Writes the song, or one pattern, as a type 1 Standard MIDI File at 96 ticks per quarter note (the
project's own timebase, so no position is rounded). An existing file is overwritten.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `path` | string | yes | | Where to write the file. The folder must exist |
| `pattern` | integer | no | | Write this pattern once from its start instead of the song |

The file holds a first track with the project name, a 4/4 time signature and the tempo, then one
track per channel, in channel order and named after the channel. For the song, tempo automation (clips
and lanes on `tempo`) is written as tempo changes: the curve is read every 1/32 note and a new tempo
event is written wherever it moves. A pattern export plays no automation, as pattern playback doesn't,
so it keeps the project tempo. Piano-roll notes keep their key, start, length and velocity (velocity
0..1 becomes 1..127). Lit steps are written as the sequencer plays them, one step long with the step's
velocity: on key 60 (C5) plus the step's own pitch, and delayed by the step's own shift (never past the
pattern's last tick). On a drum channel the key stays 60, since on MIDI channel 10 the key picks the
drum. Drum channels are written on MIDI channel 10, the others in turn on channels 1 to 16 without 10.
For the song, every clip is written as the playlist plays it (a clip longer than its pattern repeats
it, starting at the clip's offset). What playback doesn't hear is left out: muted notes and clips,
muted playlist tracks, every track that is not soloed while any is, muted channels, and every channel
that is not soloed while any is. A channel left out keeps its empty track. Swing is a playback setting
and is not written.

Result: `{"path", "pattern", "tracks", "ppq": 96, "bytes"}`. Errors: ``missing `path` ``,
``the playlist is empty: add clips first, or export one pattern`` (song export without clips),
`pattern N doesn't exist (there are M)`, `could not write <path>: <reason>` and
`a note is too far into the song for a MIDI file`.

```sh
beatcraft-cli run beat.json song.export_midi '{"path": "beat.mid"}'
beatcraft-cli run beat.json song.export_midi '{"path": "pattern1.mid", "pattern": 0}'
```

### song.import_midi

Reads a type 0 or type 1 Standard MIDI File into one new pattern, named `MIDI <n>`. Every track and
MIDI channel that holds notes becomes a new channel, named after the track when it has a name. The file's
division is converted to 96 ticks per quarter note, rounding each start and end to the nearest tick;
nothing is snapped to steps. A note keeps its key and velocity (1..127 becomes 0..1, at least 0.05) and is at
least one tick long. A note with no note-off ends where its track ends.

| Parameter | Type | Required | Default | Notes |
|---|---|---|---|---|
| `path` | string | yes | | The file to read |
| `set_tempo` | boolean | no | `false` | `true` also sets the project tempo from the file's first tempo, rounded to 0.01 BPM and clamped to 20..400 BPM |

Only notes (and, with `set_tempo`, the first tempo) are read: program changes, controllers, pitch bend
and other events are ignored. The instrument of a new channel: on MIDI channel 10, the drum named by its
most common key in the General MIDI percussion map (35/36 Kick, 38/40 Snare, 39 Clap, 42/44 Hi-hat,
46 Open hat, 41 to 50 Tom, anything else Kick); on other channels Bass when the middle key is below 48,
otherwise Keys. Notes past the 1000-bar limit are dropped.

Result: `{"pattern", "name", "channels": [new channel indexes], "notes", "division": the file's ticks per
quarter note, "file_tempo": BPM or null, "tempo", "tempo_set", "pattern_bars"}`. Errors: ``missing `path` ``,
`could not read <path>: <reason>`, `not a MIDI file: <reason>`, `the file has no notes`,
`type 2 MIDI files (separate songs in one file) are not supported`, `files timed in SMPTE frames are not supported; ...`,
``` `set_tempo` must be true or false ```, `the file is larger than 16 MB`, `a project holds at most 999 patterns` and
`the file has N parts; at most 64 can be imported at once`. A refused import changes nothing.

```sh
beatcraft-cli run beat.json song.import_midi '{"path": "melody.mid", "set_tempo": true}'
```

## The beatcraft-cli program

```
beatcraft-cli list                                   list every command and its parameters
beatcraft-cli run <project.json> <command> [json]    run one command (the file is created if missing)
beatcraft-cli info <project.json>                    print a project summary
beatcraft-cli render <project.json> <out.wav>        render the song to a WAV file
beatcraft-cli mcp [--automation-read-root DIR]... [--automation-write-root DIR]...
                                                     serve the commands as an MCP server on stdio,
                                                     optionally confined to folders
beatcraft-cli --version
```

- **`list`** prints a JSON array of `{"id", "params", "help"}` objects, one per command, in the
  order of this page. The ids are the 43 headings above.
- **`run`** loads the project file, runs one command, and saves the file again, pretty-printed,
  after every command that succeeds. If the file does not exist `run` starts from an empty
  project and creates the file. The JSON parameters are optional (`{}` is used) and must be one
  argument, so quote them. The result is printed as JSON. A command that fails prints an error
  and leaves the file as it was.
- **`info`** prints the `project.info` summary. It does not create files: a missing file is an
  error.
- **`render`** is `song.export_wav` for a project file. It does not create the project and does
  not change it: a missing file is an error.
- **`mcp`** serves the commands as an MCP server (see [MCP Setup](MCP-Setup)), optionally confined to folders with `--automation-read-root` and `--automation-write-root`.
- **`--version`** prints `beatcraft-cli 0.2.0` (the crate version).

Files are repaired when they load (see [Project File Format](Project-File-Format)). A file that is
not a BeatCraft project gives `not a BeatCraft project: …` with the reason from the parser.

Exit codes:

| Code | Meaning |
|---|---|
| 0 | Success (the result is on stdout) |
| 1 | The command, the parameters or the file failed. The message is on stderr after `error: ` |
| 2 | The arguments were not understood; the usage text is on stderr |

```sh
$ beatcraft-cli info nope.json
error: no such project file: nope.json
$ beatcraft-cli run beat.json project.rename '{bad'
error: bad JSON parameters: key must be a string at line 1 column 2
$ beatcraft-cli run beat.json no.such
error: unknown command `no.such` (list them with `list`)
```
