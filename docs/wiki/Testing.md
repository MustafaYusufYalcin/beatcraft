# Testing

## Running the tests

```sh
cargo test
```

This runs 246 tests and takes a few seconds. They need no audio device, no network and no window.
Tests that write files use names like `beatcraft-test-<process id>-<name>` in your temporary folder
and remove them when they finish.

Before you open a pull request run the same checks CI runs:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo check --target wasm32-unknown-unknown --bin BeatCraft
```

The formatting rules are in `rustfmt.toml` at the repository root.

## Why the unit tests run through `beatcraft-cli`

`model.rs`, `synth.rs`, `engine.rs`, `commands.rs`, `edit.rs`, `midi.rs` and `sample.rs` are compiled
into the `beatcraft-cli` binary (see [Architecture](Architecture)). The `BeatCraft` app binary also
compiles them (all but `commands.rs`), so its entry in `Cargo.toml` has `test = false`: that way each
shared module's tests run once, in the CLI binary, instead of twice. Unit tests live in a
`#[cfg(test)] mod tests` at the bottom of each file. Integration tests are in `tests/cli.rs` and run the
real binary through `env!("CARGO_BIN_EXE_beatcraft-cli")`.

## What the 246 tests cover

233 unit tests in the CLI binary and 13 integration tests.

| File | Tests | Covers |
|---|---|---|
| `src/model.rs` | 59 | The volume taper, the pan law, timing constants and conversions, swing snapping, pattern length rounding, adding, removing, cloning and moving channels and patterns (with their pattern data and automation following), the tempo-from-audio window, key names, that `sanitize` leaves good projects unchanged, is idempotent and repairs broken projects (non-finite numbers, missing channels and patterns, bus, send and sidechain loops, broken automation clips), rejecting garbage JSON, JSON round trips, that projects saved before the LFO and sampler, transport settings, markers, step values, solo/mute fields, sidechain and automation clips still load, markers staying sorted and the marker loop, step values clamped on set and load, count-in lengths, the save fingerprint, autosave timing and recovery, the old compressor amount, automation clip values, which instruments are offered without file access, that a drum's cutoff can't get an automation clip, and what a control reports as automating it |
| `src/synth.rs` | 27 | Every instrument makes finite sound and ends, the sampler's pitch by key and root key, its stereo, its silence without a file, and no click when its cutoff moves through fully open; that an LFO at amount 0 changes nothing and that it moves pitch and cutoff, note pitch, the random source, the echo's delay time, the low-pass filter, the reverb tail, slot bypass and mix, the EQ response, and the compressor (ratio, threshold, makeup, attack, a steady gain, a sidechain key, and an envelope that decays to exactly 0) |
| `src/engine.rs` | 42 | Silence for an empty song, steps on the grid, swing, step shift, pan and pitch, mute and solo of channels and tracks, no re-triggering after the song ends, WAV headers and 24-bit/48 kHz output, export ranges and refused options, clip looping, cutting and offsets, a deterministic demo render, effects only working when loaded, pattern mode looping, a repaired broken project, metronome and count-in, sidechain ducking and processing order (also when a send goes to the route's own target), bus routing and sends, automation of the master, inserts, channels and tempo, clips winning over lanes, and the audition, the lock-free link to the audio callback (messages in order, no allocation or freeing on the audio side when a project is swapped in, a full queue keeping order and only the newest project, a seek pending until the audio side publishes it, the command queue keeping its capacity) |
| `src/commands.rs` | 47 | Every command id is known, the list output, project, channel, pattern, step, `step.set_param`, note, clip, track, mixer, effect, routing, compressor and sidechain commands (a sidechain is checked against a route or send in the same call, and must be a number or null), clone and move, the limit and overflow errors, transport and loop, markers, WAV export and its options, the MIDI export and import, `channel.load_sample`, the LFO fields of `channel.set` (a refused call changes nothing), automation clips and their targets, and that only the commands in `PATH_COMMANDS` take a path (the MCP file-access check relies on it) |
| `src/edit.rs` | 36 | Undo history, snap grids, selections, copy, paste, duplicate, nudge, transpose and the other note and clip transforms, step-rectangle copy, paste and clear, the playlist's follow-the-playhead paging, flags of markers on the same bar sitting side by side, and the playlist drawn past its last marker |
| `src/look.rs` | 9 | The glass look: the three anchors are exact, quarter amounts are midpoints, bad amounts clamp, tint and blur never fall as the amount rises, text stays readable (contrast) over white and over the brightest clip at every amount, the system amount is read from the two `defaults` outputs, the system glass follows the slider or the system, and the saved settings default, round-trip and clamp |
| `src/midi.rs` | 9 | Velocity mapping, the instrument picked for imported parts, MIDI channel assignment, song export looping clips, steps written as notes with their own pitch and shift, solo of tracks and channels, tempo automation written as tempo changes, and notes left without a note-off |
| `src/sample.rs` | 4 | Reading 8, 16, 24 and 32-bit PCM and float WAV files, mono and stereo; missing and garbage files are errors; interpolation and the end of the audio; reading faster than the file without folding high partials down |
| `tests/cli.rs` | 13 | `list` prints 43 commands, `run` creates and `info` reads a project, `info` and `render` refuse a missing file, bad input and exit codes, the trap-beat example script renders a WAV (Unix only), a hand-broken project file still works, a full MCP session over stdio, and the confined MCP server (roots, `..` and symlink escapes, read-only roots, bad arguments, the paths of the MIDI commands, samples read only inside the read roots) |

## CI

`.github/workflows/ci.yml` runs on every push to `main` and every pull request, on Ubuntu 22.04
with the stable Rust toolchain. It installs the Linux build libraries and then runs the four checks
above in order: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and
`cargo check --target wasm32-unknown-unknown --bin BeatCraft`. A warning from clippy fails the build.

## Writing an audio test

Tests render a project to samples and look at them; they never use a sound card. The tools are
in `src/engine.rs`:

- `render_song(&project)` plays the arrangement once from tick 0 with looping off, then a
  2-second tail, and returns `RenderedSong { pcm, play_frames }`. `pcm` is interleaved stereo in
  -1 to 1; `play_frames` is the length of the song without the tail.
- Build the project from `Project::empty()` (channels 0 to 3 are Kick, Clap, Hat, Snare) and add a
  clip so there is a song.
- Use the **hat** for timing tests: it decays in a few milliseconds, so its first non-zero sample
  is a clean onset.
- Find the onset as the first non-zero sample of the left channel (`pcm[i * 2]`).
- Compare with a **tolerance of 64 frames**, because the sequencer works in 64-frame chunks and
  starts a sound at the beginning of the chunk. At 140 BPM and 44.1 kHz one bar is 75600 frames and
  a step is 4725.

```rust
#[test]
fn hat_on_step_8_lands_mid_bar() {
    let mut p = Project::empty();
    p.patterns[0].data[2].steps[8] = 1.0; // channel 2 is the hat
    p.clips.push(Clip { track: 0, pattern: 0, start: 0, len: BAR_TICKS });
    let song = render_song(&p);
    let onset = (0..song.pcm.len() / 2).find(|i| song.pcm[i * 2] != 0.0).unwrap();
    assert!(onset.abs_diff(75600 / 2) <= 64);
}
```

For a command test, call `run(&mut project, "command.id", &json!({...}))` and assert on the `Ok`
value or the `Err` text, as the tests in `src/commands.rs` do. A new command needs a test there and
a section in the [Command Reference](Command-Reference).

## What is not tested

- The window (`app.rs`, `rack.rs`, `piano.rs`, `playlist.rs`, `mixer.rs`, `widgets.rs`): there are
  no UI tests. Check UI changes by hand and attach a screenshot (`BeatCraft --screenshot shot.png`).
  `--screenshot` always draws BeatCraft's own glass; to capture the system glass on macOS, start with
  `BEATCRAFT_DEBUG_WINDOW_ID=1` (prints the window number for `screencapture -l`) and
  `BEATCRAFT_DEBUG_NO_ACTIVATE=1` (the window opens behind the active app and takes no focus).
- Real audio devices and the audio callback: tests use the offline renderer.
- The Windows and Linux packages and the macOS bundle: CI does not build them.
- The browser build beyond `cargo check --target wasm32-unknown-unknown`: it is not run in a
  browser.
- Sound quality: the tests check timing, levels and that the output is finite, not how it sounds.
  If you change a sound, render something and listen to it.
