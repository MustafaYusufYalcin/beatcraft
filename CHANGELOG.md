# Changelog

## Unreleased

- No more colour strips at the panel edges while the window is resized: the glass backdrop now follows the panels of the
  same frame instead of the previous one.
- Editing a large project no longer makes the audio wait: the window and the audio callback no longer share a lock. Edits,
  transport changes and notes travel through a lock-free queue, the callback publishes the playhead and meters as plain
  numbers, and the old project is freed on the window's side, never inside the callback.
- System glass on macOS 26 and later: the glass surfaces (top strip, transport, browser, mixer, floating windows,
  menus and tooltips) are now the operating system's own glass material instead of BeatCraft's imitation, with the
  playlist showing through it. Appearance still has the Clear to Tinted slider (Clear is the system's clear style, the
  rest the regular style, with the picture behind the glass getting darker toward Tinted); with "Follow system setting" the system's own slider decides. The window's title bar sits
  under the top strip, which also drags the window and maximises on a double click. Everywhere else (the browser,
  Windows, Linux, older macOS) and for `--screenshot` the BeatCraft look is used; `--glass-backend shader` picks it for
  one run.
- Glass look: the toolbar, browser, mixer and every floating window are now translucent glass that blurs and tints
  what is behind it (bright content is toned down, dark content shows through), with the playlist and piano-roll grids staying solid. VIEW, Appearance… opens a slider
  from Clear to Tinted (live) with a Glass on/off switch, a Reset button and, on macOS, "Follow system setting",
  which starts from the system's own glass setting (and Reduce transparency). The settings are saved apart from
  projects. `BeatCraft --glass off` (or a number from 0 to 1) overrides them for one run. With Glass off the app looks
  as it did before. If the graphics driver cannot do the blur, the panels fall back to a flat tinted fill.
- Automation curve shapes: shift-click a point in an automation clip's curve editor or an automation lane to
  cycle the segment that starts there between Line, Hold (the value jumps at the next point) and Smooth (an
  ease-in, ease-out curve). Hold points are drawn as squares and smooth ones as larger circles, and the curves
  are drawn with their real shape. `automation.set_points` takes an optional `shape` (`linear`, `hold` or
  `smooth`) on each `{tick, value}` point and reports it. Older projects load as lines.
- Three new insert effects: a phaser (four all-pass stages swept by a slow LFO), a flanger (a short swept delay
  with feedback) and a noise gate (a threshold in dB with 6 dB of hysteresis and a short hold), with PHS, FLG and
  GATE knobs on the mixer strip. Each sounds only while it is loaded in a slot. `mixer.load_fx` takes `phaser`,
  `flanger` and `gate`; `mixer.set` takes `phaser`, `flanger` (0 to 1) and `gate_threshold` (-80 to 0 dB).
- Polarity invert: the new Ø button next to the stereo separation knob flips the polarity of a mixer track's
  output, with or without effects loaded; `mixer.set` takes `invert`.
- Piano roll tools: Glue joins touching notes on a key into one, Flam adds a quiet grace note before each note,
  Velocity +10% and -10% scale the velocity, and a Select submenu can invert the selection, select muted notes or
  select every note on the same key as the selected ones.
- Follow playhead: the FOLLOW button (Ctrl/Cmd+Shift+F) pages the playlist and piano roll to keep the playhead in view while playing; a hand scroll pauses it until the next play.
- Compressor sidechain: an SC picker next to the compressor knobs lets another insert's output drive the
  compressor (a kick ducking a pad or bass). Sources that would make a routing loop are not offered, and
  `mixer.set` takes `comp_sidechain` (an insert or `null`) and refuses a looping one. Older projects have none.
- Time markers on the playlist ruler: right-click the ruler to add one, double-click to rename, drag to move, click to
  jump there, and right-click a marker to delete it or loop to the next marker. Saved with the project; new commands
  `marker.add`, `marker.rename`, `marker.move` and `marker.remove`, and `project.info` lists them.
- MIDI export and import: FILE, Export MIDI… writes the song or the current pattern as a type 1 MIDI file at 96 PPQ
  (one track per channel, with the tempo); FILE, Import MIDI… reads a type 0 or 1 file into a new pattern with new
  channels. Commands `song.export_midi` and `song.import_midi`. Desktop only.
- Sampler channels: `channel.load_sample` (or "Load sample…" in Channel settings, or dropping a WAV on that window)
  plays a WAV file pitched by key from a root key (default C5), through the channel's envelope, filter, volume and
  pan. The project saves the path, not the audio; a missing file leaves the channel silent and says why. Every
  channel also has an LFO (rate, amount, pitch or cutoff), off by default; `channel.set` takes `lfo_rate`,
  `lfo_amount`, `lfo_target` and `root_key`.
- Every step in the channel rack has its own pitch (-12 to 12 semitones), pan and shift (a start delay of up to
  95% of a step). The Graph button opens a graph editor under the rack that draws velocity, pitch, pan or shift as
  bars; right-click resets a bar. New command `step.set_param`. Older projects open with every step neutral.
- Automation clips: a curve on a playlist track that moves the master volume, the tempo, a channel's volume, pan or
  filter cutoff, or a mixer track's volume while the song plays. Make one from a control's right-click menu ("Create
  automation clip") or the playlist's "+ Auto clip" menu, and edit its points in the curve editor. Commands:
  `automation.add`, `automation.set_points`, `automation.remove`.
- The compressor has five settings per mixer track (threshold, ratio, attack, release, makeup gain), shown as small
  knobs under the core effect knobs when it is loaded. Older projects keep their sound: the single CMP amount is
  turned into these settings when the project is opened. `mixer.set` takes `comp_threshold`, `comp_ratio`,
  `comp_attack`, `comp_release` and `comp_makeup`, and rejects values out of range.
- Channel rack step selection: Shift+drag (or ⌘/Ctrl+drag) selects a rectangle of steps. Copy, Cut, Paste and Delete
  act on it (Paste lands at the selection's top-left or the last clicked step, clipped to the pattern).
- Autosave once a minute when the project has changed, and a "Recover autosaved project?" offer at start when
  the autosave is newer than your last save. In the browser, Save and Open use this browser's storage.
  Closing the recovery window with its X keeps the offer for this session, so the autosave is not overwritten.
- New, the demo song and Open ask first when the project has unsaved changes: Save, Discard or Cancel.
- Two more instruments: 808 bass (`Sub808`) and FM bell (`Bell`); both work in `channel.add`.
- New insert effects: a 3-band EQ, a soft clipper (drive) and a stereo chorus, in any slot. Each slot can be
  switched off and has its own mix. `mixer.set` takes `eq_low`, `eq_mid`, `eq_high`, `drive`, `chorus`,
  `stereo_sep`, `route_to`, `send_to` and `send_amount`.
- Mute and solo for single notes, clips, channels and playlist tracks.
- Channel clone (settings and mixer track, no notes) and reorder (drag a name, or Move up/down), keeping steps,
  notes and automation lanes with their channel. New commands `channel.clone`, `channel.move`, `clip.set {muted}`
  and `track.set {mute, solo, name}`; `channel.set` takes `solo`, and `project.info` reports solo, muted clips and tracks.
- The bus OUT and SEND pickers no longer offer a bus that would close a loop back to the track, and
  `mixer.set` refuses such a route with an error. Project files with a loop are repaired on load.
- The compressor's gain follows an attack/release envelope of the level, so attack and release shape the
  reduction on bass and kick instead of rippling with each waveform cycle.
- Fixed the piano-roll note resize panicking when a note sits in the last few ticks of the song.
- Fixed a held piano key never releasing its note when a text field took focus first.
- Fixed Cmd/Ctrl+M and Cmd/Ctrl+P toggling the metronome and count-in while a name was being typed.
- Fixed keys pressed during the count-in being recorded on the downbeat with a whole-pattern length.
- Fixed a channel-rack step selection surviving a project switch, where Delete would clear those steps.
- Fixed track and pattern rename fields not taking keyboard focus, so typing went to the piano and transport.
- Fixed audio-thread allocation for every automated insert in each audio chunk.
- The metronome (MET, ⌘M / Ctrl+M) and a new count-in (CNT, ⌘P / Ctrl+P; right-click to pick 1, 2 or 4 bars)
  are saved with the project. Count-in clicks sound before live playback starts and never in an export.
- New commands `transport.metronome`, `transport.count_in` and `transport.set_loop` (loop range in bars).
- Export (⌘R, FILE, Export song to WAV...) opens a window to pick the whole song or the loop range, 44.1 or
  48 kHz and 16 or 24-bit. `song.export_wav` takes the same choices, plus a range of bars (`from_bar`, `to_bar`).
- New commands for the CLI and MCP server that match the app: `clip.move`, `clip.resize`, `clip.duplicate`,
  `pattern.clone`, `pattern.rename` and `pattern.remove`.
- Piano-roll tools switch with Alt+D (Draw), Alt+P (Paint), Alt+C (Slice), Alt+T (Mute) and Alt+E (Select).
  Holding Alt, Ctrl or ⌘ with a note key no longer plays a note.
- Shift+Space and the Play sel button audition the selected piano-roll notes once.
- ⌘N starts a new project, ⌘O opens the list of saved projects and ⌘R exports the song to WAV. The browser
  build saves and opens projects in its own storage; only the WAV export is left out there.
- Undo and redo for every edit in the app (⌘Z / ⌘⇧Z, or Ctrl on Windows and Linux), from an Edit menu
  too. A drag or a typed name is one step.
- Select notes in the piano roll and clips in the playlist: click, ⇧-click to add, ⌘-drag for an
  area. Drag a selected item to move the whole selection.
- Cut, copy, paste, duplicate and delete the selection; ← → move it along the grid, ↑ ↓ transpose
  notes (⇧ for an octave) or move clips between tracks.
- A snap grid picker in the piano roll and the playlist (bar, beat, 1/8, 1/16, 1/16 triplet, 1/32 or
  none); Quantize uses it and only touches the selected notes when there is a selection.
- Fixed fast drags in the piano roll and playlist placing a new note or clip instead of moving the one
  under the pointer.
- Fixed the app freezing (in the browser) or crashing when the channel rack's step count is lowered,
  for example from 32 to 16 steps.

## 0.2.0 - 2026-11-24

- Fixed `note.add` and `clip.add` crashing the CLI and MCP server on huge positions; both now return an
  error past bar 1000.
- Fixed `pattern.add` renaming an existing pattern when the 999-pattern limit is reached; it now errors.
- Fixed exported WAV files ending with a repeat of the song's first notes in the tail.
- Pattern lengths in `project.info` and `note.add` results are now exact (for example 1.25 bars).
- `info` and `render` now report a missing project file instead of using an empty project.
- Project files are repaired on load (out-of-range or missing values), so a hand-edited file cannot crash
  the app, the CLI or the MCP server.
- Every instrument label works as a `channel.add` kind, including "E-keys".
- Space and the play button now pause and resume at the same position; Stop rewinds.
- Exporting from the app with an empty playlist now says so instead of writing a silent file.
- Projects are saved under `%USERPROFILE%` on Windows.
- Added a test suite, CI (format, lints, tests, browser build check) and a wiki in `docs/wiki/`.
- Packaging: asset names are lowercase (`beatcraft-<version>-<os>-<arch>…`), Windows ships a portable zip,
  Linux ships an AppImage and a tarball with `bin/` and `share/`, and the app id is
  `io.github.mustafayusufyalcin.beatcraft`.
- Yusuf Arslan is listed as co-author and maintainer.

### Added

- `beatcraft-cli mcp` accepts `--automation-read-root` and `--automation-write-root` to confine the files the MCP server may read and write (unconfined without them).

### Changed

- The volume taper, default channel level, swing steps, tempo range (now 20 to 400 BPM) and tap tempo follow BeatCraft's own rules, described in the wiki's Sound Engine page. Projects saved with 0.1.0 still open; their levels differ slightly.
- Before 0.2.0, BeatCraft used a volume-curve formula, several parameter and timing values, and a
  tap-tempo error message obtained by inspecting a commercial DAW's binary and bundled project templates.
  In 0.2.0, we replaced the formula, values and message with our own. Details:
  [docs/PROVENANCE.md](docs/PROVENANCE.md).
- Levels: a project saved with 0.1.0 plays about 1 dB quieter at default channel settings, and more
  at low channel volumes, because of the new taper.

## 0.1.0 - 2026-11-08

First release: step sequencer, piano roll, playlist, mixer, eleven built-in instruments,
WAV export, the `beatcraft-cli` command line and MCP server, and a browser build.
