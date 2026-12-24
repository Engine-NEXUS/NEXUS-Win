# 275: NEXUS builds, tests and starts on Linux

2026-12-24. Phase 7 of [plan 266](../features/266-understanding-and-actions-plan.md); findings in
[07](../research/understanding-and-actions-2026-12-23/07-platform-builds.md).

## What was wrong

- The code did not compile on Linux, in three places.
- Seven tests failed there. Six were test data with Windows paths or commands; the seventh found an agent only when its
  command line used the separator of the system NEXUS runs on.
- **The app ended itself at start.** On Linux the window library (`tao` 0.35.3) stops the process when a window that was never on
  screen is made click-through. No test shows this; it was found by starting the app.
- **CI had been red since phase 4** (change 272), unnoticed: one test used a path that is not absolute on Windows, and the
  offline desktop-control harness did not know the `coder` module.

## What changed

- `hand/mod.rs`, `screen.rs` and `ghost_planner.rs` have Linux versions. They return nothing: hand mouse, screen size and
  window pictures are **not** implemented there.
- `dyn_windows::pass_clicks` is the one way to make a window click-through with `tao`. On Linux it waits until the window is on
  screen; the loops of the stage and the Agent Island ask again on every tick.
- The tests use paths that hold on every system. One is marked Windows-only: only the Windows Codex app writes that line.
- New CI job `rust-check-linux`: compiles the app and runs all Rust tests on Ubuntu 24.04.
- Both CI failures are repaired.

## Tested

- All Rust tests on Linux from the real source folder: 4,387 listed, none failed, 52 are skipped on purpose. The integration
  tests pass as well.
- The app itself in a container with a virtual screen, D-Bus and `dunst`: it starts and stays up, shows the setup window,
  `--notify-test pr-failed` brings one system notification, a click opens the panel at the right, and a start through the
  `nexus://` link of a closed NEXUS opens that alert.

## Not tested

- A real Linux desktop (GNOME, KDE, Wayland), microphone, speech, wake word, hotkeys and the installer package.
- The container had no sound device and no Secret Service, so keys could not be stored.
- macOS: its own workflow runs only by hand or for one old branch. It was not started.
