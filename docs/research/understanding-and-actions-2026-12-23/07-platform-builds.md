# 07. Building on every platform

**Done on 2026-12-24:** [change 275](../../changes/275-linux-build.md). What follows is how it was found.

Found while trying to run the parser tests: **the current code does not compile on Linux.** `cargo test --lib` stops with 9
errors in three places.

| File | Problem | Fix |
|---|---|---|
| `src-tauri/src/hand/mod.rs` | the "not implemented here" version of `guard_now` is written twice; the one for `cursor_pos` is missing | delete one, add the other (returns nothing) |
| `src-tauri/src/screen.rs` l.378 | the branch for "not Windows" uses a module that exists only on macOS | a Linux version |
| `src-tauri/src/ghost_planner.rs` l.233, 235 | uses a window and a capture function that Linux does not have | a Linux version that returns nothing |

With these three changes in a scratch copy the tests build and run.

## Test results on Linux (scratch copy)

| Group | Passed | Failed |
|---|---|---|
| intent_parser | 270 | 0 |
| stt | 139 | 0 |
| power_ | 71 | 0 |
| watch_ | 58 | 0 |
| coder | 42 | 0 |
| session_verdict | 18 | 0 |
| typing_request | 4 | 0 |
| notify | 118 | 1 |
| agent_ | 276 | 3 |

The groups overlap: a test whose name fits two groups is counted in both. The three failing `agent_` tests are

- `agent_hooks::tests::a_codex_notify_whose_helper_was_removed_by_an_update_is_found`,
- `agent_hooks::tests::only_our_exact_old_commands_count_as_ours`,
- `agent_watching::tests::a_dev_server_run_from_a_dot_claude_worktree_is_not_claude_code`.

The failure in `notify` is the first of them again. At least the first two use Windows paths with backslashes, so the likely
reason is the test data and not the feature. This was not examined further. The full set of about 4,300 tests was not run.

## Why nobody noticed

The Rust tests in `ci.yml` run on Windows, and macOS has its own workflow. Nothing builds the app on Linux.

## What to do

1. Fix the three places.
2. Mark tests with Windows paths as Windows tests, or make them independent of the system.
3. Add a Linux job that builds and runs the tests, before any Linux feature (notifications) is written.
