# Architecture

BeatCraft is one Rust crate with two programs and no library target.

| Program | Entry | What it is |
|---|---|---|
| `BeatCraft` | `src/main.rs` | The app: an `eframe` / `egui` window on macOS, Windows and Linux, and the same code compiled to WebAssembly for the browser |
| `beatcraft-cli` | `src/bin/beatcraft-cli.rs` | The command-line program and MCP server. It has no window |

## How the binaries share code

There is no library crate. Each binary lists the modules it needs, and the CLI pulls the shared
files in by path:

```rust
#[path = "../model.rs"]    mod model;
#[path = "../synth.rs"]    mod synth;
#[path = "../engine.rs"]   mod engine;
#[path = "../sample.rs"]   mod sample;
#[path = "../commands.rs"] mod commands;
```

So `model.rs`, `sample.rs`, `synth.rs` and `engine.rs` are compiled once into each binary. `commands.rs` is
compiled only into `beatcraft-cli`; the app does not use it. Shared modules must therefore compile
in both, and the unit tests run once, through the CLI binary (see [Testing](Testing)).

## Modules

| File | What it holds |
|---|---|
| `src/model.rs` | Project data (channels, patterns, notes, clips, mixer), the timing and gain rules, `Project::demo`, `sanitize` and `from_json` |
| `src/synth.rs` | The instrument voices (`Voice`, including the sampler and the channel LFO), the random source, the filter and the insert effects (`InsertFx`) |
| `src/sample.rs` | Reading a WAV file (with `hound`) into shared, immutable audio (`SampleAudio`) for sampler channels |
| `src/engine.rs` | `Shared` (state shared with the audio thread), `Engine` (sequencer and mixer), audio output, `render_song` and `export_wav` |
| `src/commands.rs` | The 43 commands (`COMMANDS`, `run`, `info`) |
| `src/midi.rs` | Standard MIDI File export and import, on bytes (`export_bytes`, `import_bytes`), built on the `midly` crate. Not built for the browser |
| `src/bin/beatcraft-cli.rs` | The CLI arguments, loading and saving files, the MCP server |
| `src/main.rs` | Start-up arguments, window options, and the WebAssembly entry point |
| `src/app.rs` | The `App` state, top bar and transport, keyboard, browser panel, save, load and export, tap tempo |
| `src/rack.rs` | The channel rack and channel settings window |
| `src/piano.rs` | The piano roll and velocity lane |
| `src/playlist.rs` | The playlist, and the plain copy of it (`paint_backdrop`) that the glass panels blur |
| `src/mixer.rs` | The mixer strips and the effect slots |
| `src/widgets.rs` | Knobs, faders, meters, buttons and the colour palette (`col::panel()`, `dark()`, `text()` and the others change with the glass setting) |
| `src/glass_native.rs` | macOS 26 and later only: the system's glass. Three layers in one window, bottom to top: a plain-view copy of the playlist (the backdrop), one `NSGlassEffectView` per glass surface, and egui's own GL view, made transparent, which cuts a hole (`glass::hole`) wherever a surface is so the glass below shows through. The views are pooled and only touched when their frame changed |
| `src/look.rs` | The glass settings (`GlassPrefs`) and the recipe from the Clear to Tinted amount to the renderer's numbers (`GlassLook::at`), with the contrast checks. Pure, so its tests run through the CLI binary |
| `src/glass.rs` | The glass renderer: two egui paint callbacks per surface, one that copies the pixels under it and blurs them on the GPU and one that draws them back (after the surface's shadow) with the brightness cap, the tint, the rim and the sheen. The frame helpers for glass windows and panels. Falls back to a flat fill if any GL step fails |
| `src/icon.rs` | The app icon, drawn in code (not built for the browser) |
| `build.rs` | Embeds the icon in the Windows `.exe`; does nothing elsewhere |
| `tests/cli.rs` | Integration tests that drive the `beatcraft-cli` binary |

## How the window and the audio talk

The window thread and the audio thread share no memory that either of them locks. The callback owns
the engine state (`Shared`, inside an `AudioSide`) outright; the window holds the other end, an
`AudioLink`. Both come from `audio_link` in `engine.rs`.

```
   App (egui thread)                                 audio callback (cpal thread)
   -----------------                                 ----------------------------
   project (edited)                                  AudioSide { Shared, Engine }
   AudioLink:  send / flush  --- ToAudio queue --->  take_messages (at most 256 per buffer)
               collect       <-- retired projects--  hands the old project back
               status()      <-- Status (atomics) -  publish after every buffer
```

- The `App` owns the project being edited. Every change sets a `dirty` flag. Once per frame
  `push_to_engine` sends a copy of the project (`ToAudio::Project`) if it is dirty, and a
  `ToAudio::Transport` (`playing`, `song_mode`, `current_pattern`) when one of them changed.
- The callback swaps the new project in and pushes the old one onto a second queue; the window
  frees it in `sync_from_engine` (`AudioLink::collect`). The callback never frees a project and never
  takes a lock.
- Once per frame `sync_from_engine` reads the `Status` the callback publishes after every buffer:
  the playhead, meters, scope samples, CPU load and voice count. A seek (`set_position`) is echoed in
  the status, so the window does not show the old playhead for a frame after it.
- One-off events go through the same queue as `ToAudio::Cmd` (`Cmd::NoteOn`, `NoteOff`, `Preview`,
  `Panic`), pushed by `App::send`. Typing on the computer keyboard, clicking a channel name and
  previewing piano-roll notes use it.
- The queue holds 256 messages. When it is full, messages wait in a small backlog on the window's side:
  a newer project, transport or seek replaces an older one, and past 1024 waiting messages new notes are
  dropped (so a browser tab whose audio has not started cannot grow without bound).
- **Not real-time safe yet:** `Engine::render` itself still allocates (the list of triggers it builds
  for each buffer, voice growth and the audition notes), so a buffer can still be late. Only the hand-off
  between the window and the callback is lock-free and allocation-free.

### Audio output and the fallback

`start_audio` opens the default output device with `cpal`, but only if its sample format is 32-bit
float. If there is no device, or it cannot be opened, a plain thread is started instead (not in the
browser) that renders 441 frames every 10 ms into a buffer that is thrown away. The app then still
runs, the playhead moves and the meters work, but nothing is heard; the transport shows
"NO AUDIO". The same `Engine` renders in both cases.

### The browser build

`src/main.rs` has a second `main` for `wasm32` that finds the `<canvas id="beatcraft">` from
`index.html`, starts `eframe::WebRunner` and removes the loading text. Sound goes through `cpal`
with its `wasm-bindgen` feature; browsers keep it suspended until the user clicks, and the app calls
`AudioOut::resume` when playback starts. There is no filesystem in the browser, so saving and WAV
export do not work there.

### The command layer

`commands.rs` is how the CLI and MCP change a project. **The app does not go through it yet**: its
buttons edit `App::project` directly. Routing every button through `commands.rs`, plus a control
channel for the running window, is roadmap item 1 in the README.

## Where to add things

These match [CONTRIBUTING.md](https://github.com/MustafaYusufYalcin/beatcraft/blob/main/CONTRIBUTING.md).

- **An instrument:** add a variant to `InstKind` in `model.rs` (add it to `ALL`, `label`, `is_drum`,
  `default_params` and `default_color`) and its sound to `Voice::sample` in `synth.rs`. `channel.add`
  and the browser pick it up from `InstKind::ALL`.
- **An effect:** add a variant to `FxKind` in `model.rs`, its processing to `InsertFx` in
  `synth.rs`, the way the engine reads it in `engine.rs` (`effective_fx`), the choices in
  `mixer.load_fx` in `commands.rs`, and the lists in `mixer.rs` and the browser in `app.rs`.
- **A command:** add a `CommandSpec` to `COMMANDS` and a match arm in `run` in `commands.rs`. The
  CLI and MCP pick it up. Add a test in `src/commands.rs` and a section in the
  [Command Reference](Command-Reference), and update the command count in `tests/cli.rs`.
