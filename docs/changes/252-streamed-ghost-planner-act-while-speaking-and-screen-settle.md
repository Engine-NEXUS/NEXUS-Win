# 252: Streamed Ghost planner, acting while the owner speaks, and waiting for the screen to settle (2026-12-16)

Source: phases P4, P5 and P6 of `docs/features/250-skydive-parity-plan.md`. Builds on change 251. Commit `be5ca62` on
`feat/skydive-p4`. Code is adapted from freefall (MIT), and logic from Valen-Team/open-skydive and openskydive
(Apache-2.0); rows are in `THIRD_PARTY_NOTICES.md`.

## Change

### P4: Ghost planner (`ghostPlanner`, default off)
- **When it runs:** in a Ghost session, for a desktop request that no local rule parses and that starts with an action
  verb (`ghost_planner::wants_planner`).
- **What it does:** `orchestrator::run_ghost_planner` asks the cloud model for action lines and streams them.
  - The lines: `click "<name>"`, `press <shortcut_id> [n]`, `type "<text>"`, `open "<app>"`, `wait <ms>` and
    `done "<summary>"`.
  - The streaming comes from a new raw mode in `router::stream_raw`, which uses the same provider cascade as spoken
    answers and never switches provider once anything has run.
  - Each line runs the moment its newline arrives.
- **`ghost_lines.rs`:**
  - The line grammar uses freefall's cleaning rules (bullets, numbering, fences, smart quotes, the `verb(args)` form,
    escapes).
  - `LineParser` parses each line as its newline arrives.
  - freefall's `StreamGuard` is ported in full, so a chunk delivered twice, out of order, or by a restarted attempt
    never runs twice, and an attempt that disagrees with lines that already ran stops the plan.
  - These lines are rejected while parsing: a click on a Send/Delete/Pay control (through `is_risky_target`, including
    disguised names), typed text that would run a destructive shell command, an unknown shortcut, or a wait longer than
    3 s.
- **What runs each line (`ghost_planner::RealExec`):** only Ghost's existing paths.
  - Clicks go through `ghost_center` (accessible name, the P2 screen fallback, the click gate).
  - Shortcuts go through the shortcut router.
  - Typing goes through `dictation::type_kept`, with its refusals.
  - Opening goes through `command_executor::resolve_and_open_app`.
- **When the plan stops:**
  - at the first line it won't run;
  - at a failed step, or an unconfirmed click or open;
  - on a stop (Esc twice, "stop", the call key);
  - after 8 actions;
  - at `done`.

  An unconfirmed typed line does not stop the plan, because many fields can't be read back. What NEXUS says comes from
  `ghost_planner::spoken`.
- **The prompt:** it includes the window name and up to 60 control names, marked as data, never instructions. A
  sensitive window is refused before anything is sent.
- **Timing:** `ghost_plan` lines in `ghost-timing.jsonl` record `first_action_ms`, `plan_done_ms` and
  `first_before_plan_done`.

### P5: Act while speaking (`actWhileSpeaking`, default off)
- **`early_turn.rs`** applies Valen's stable-clause rule (re-implemented, no code copied):
  - The first clause counts only once the speaker has moved past it: "then", or "and" followed by another action verb.
  - It must read the same in two partial transcripts at least 140 ms apart.
  - A hedge word anywhere in the turn ("if", "not", "actually", "wait", "or", "no", "before" and others) blocks the
    early start for the whole turn.
- **Only `open <app>` may start early,** and never for a protected app (`live::safety::is_target_blocked`).
- **It never starts early:**
  - with Voice Lock on (the owner check runs on the final capture);
  - in a Ghost session;
  - in a meeting, where live partials are already off.
- **Wiring:**
  - `stt_stream` feeds every partial to `early_turn::on_partial`.
  - `process_transcript_inner` asks `early_turn::take_for_final` first:
    - if the final transcript starts with the clause that already ran, only the rest runs;
    - if that clause was the whole request, NEXUS says the opener's result;
    - otherwise the whole sentence runs (the opener refuses a repeat launch within 8 s).
- **It needs live captions** (`sttLiveCaptions`), because the partials come from there.

### P6: Screen change and settle
- **`screen_change.rs`** ports openskydive's `ScreenDiffDetector`:
  - a 64x40 grayscale signature and a 16x10 tile grid, with the same thresholds;
  - connected change regions;
  - the states initial, changing, settling, ready (2 stable frames).
  - NEXUS additions: BGRA or RGBA input, and starting over when the window size changes.
- **The planner waits for the window in front to settle after each acting step** (`RealExec::settle`; up to 3 s after
  `open`, 1.5 s otherwise), so "type" never lands in the window that was there before "open".
- **Gemini Live's `look_at_screen`** uses a `FrameGate`. A screen that has not changed since this call's last upload is
  not uploaded again; the model is told to answer from the last screenshot. The gate resets when a call opens, and
  re-sends after 60 s.

### Also in this commit
- **Settings:** `ghostTakeover`, `localPointer`, `localPointerModel`, `localPointerUrl`, `ghostPlanner` and
  `actWhileSpeaking` are now fields of `NexusSettings`. P1 and P3 had read keys that `save_settings` would have dropped
  on the next save.
- **Dead code:** SkydiveKit's unused ticket methods (`current`, `cancel_if_current`, `dispatch`) and their tests are
  removed. The dead-code baseline shrank by 2, because `ghost::point_at_target` and `point_off` are used since P2.

## Verify
- New tests:
  - `ghost_lines` (7): every verb and form; unsafe and malformed rejections; parse-on-newline; the StreamGuard cases.
  - `ghost_planner` (8): the planner trigger; the prompt keeping a window title to one line; order; `done`; the stops;
    the 8-action cap. Also P4's target, offline: the first action starts about 150 ms in, while a 600 ms plan is still
    streaming.
  - `router::raw_mode_hands_over_every_piece_unsplit`, through a local SSE server.
  - `early_turn` (9) and `screen_change` (5).
- The dead-code gate passes.
- Full `cargo test --lib`: 4,188 passed, 0 failed.

## Not done / not run
- **Not run live.** The planner needs a real Ghost session and a cloud key; act-while-speaking needs live captions and a
  microphone. Neither was spoken to in the app.
- P4 runs only lines that Ghost can already do. Coordinates, drag and scrolling by amount are not in the grammar.
- P5 starts only `open <app>` early.
- P6 does not stream continuous frames to Gemini Live: a realtime video frame never got an answer in the 2026-12-04
  live test, so frames stay on demand (`look_at_screen`).
- Router streams are single-attempt, so `StreamGuard`'s restart handling runs only in tests. The planner still feeds
  it positioned chunks, so a repeated chunk can never run a line twice.
