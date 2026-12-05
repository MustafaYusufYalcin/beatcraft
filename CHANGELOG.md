# Changelog

## Unreleased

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
