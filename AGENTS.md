# Notes for agents working on BeatCraft

- Layout: one crate, two binaries (`BeatCraft` GUI in `src/main.rs`, `beatcraft-cli` in `src/bin/`), sharing
  `model.rs`, `synth.rs`, `engine.rs` and `commands.rs` through `#[path]` includes. See `docs/wiki/Architecture.md`.
- Checks before calling a change done (CI runs the same, `.github/workflows/ci.yml`):
  `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`,
  `cargo check --target wasm32-unknown-unknown --bin BeatCraft`.
  On macOS also run `cargo clippy --target wasm32-unknown-unknown --bin BeatCraft -- -D warnings`: it sees the
  code that is compiled out on macOS, where CI's Linux clippy has failed before (an unused variable).
- Unit tests live at the bottom of the shared modules and run through the `beatcraft-cli` bin
  (the GUI bin has `test = false`); CLI and MCP tests are in `tests/cli.rs`. See `docs/wiki/Testing.md`.
- GUI smoke check: `target/debug/BeatCraft --screenshot out.png` opens the window, saves a picture and exits.
- A new or changed command needs a test in `src/commands.rs` and its section in `docs/wiki/Command-Reference.md`;
  the command count is asserted in `tests/cli.rs` and stated in `README.md`.
- CI uses the newest stable Rust, which can be newer than the local toolchain: a clippy lint may fail there
  that passes here. Run `rustup update` before trusting a local clippy run, and watch the CI run after a push.
- Releasing: push a `v*` tag; `release.yml` builds, checks and attaches the packages and `SHA256SUMS.txt`.
  The web build deploys from `main` only (`pages.yml`). Asset names follow the ArtCraft Launcher's
  `beatcraft-<version>-<os>-<arch>[-portable].<ext>`; see `PACKAGING.md` before renaming anything.
- Design numbers in the code are our own or come from public documentation. Nothing taken from another
  program's files (values, text, assets) goes into this repository; `docs/PROVENANCE.md` says so publicly.
  Record the source of any new shared convention there.
