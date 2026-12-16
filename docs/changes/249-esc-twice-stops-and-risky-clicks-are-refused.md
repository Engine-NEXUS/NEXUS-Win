# 249: Esc twice stops what NEXUS is doing; "click send" is refused (2026-12-16)

Source: phases P0 + P1 of `docs/features/250-skydive-parity-plan.md` (research in `docs/research/skydive/`). The code is
copied from open-source Skydive alternatives where it exists (freefall, SkydiveKit; MIT, rows in
`THIRD_PARTY_NOTICES.md`) and fixed where they were wrong.

## Change
- **`ghost_guard.rs` (new):** low-level keyboard and mouse hooks, installed only while NEXUS acts (`ghost::drill_begin`/
  `drill_end`, which every Ghost drill and `GhostDrillGuard` already call, and `run_click_element`).
  - They never swallow an event: Esc still reaches the app you are in.
  - Esc pressed twice within 1 s (a held Esc's repeat does not count) calls `hotkey::cancel_everything`. That is the
    call key's cancel, moved out of `dispatch_pressed` unchanged: it stops the voice, the request, the pending turn,
    typing, the mic, and the Ghost session if one is on. It also sets `ghost::request_stop()`, so the step, glide or
    click in flight stops.
  - Modifier keys and mouse buttons that are down but not held by the owner are released, so no Ctrl or Shift stays
    stuck.
- **Takeover, opt-in only:** settings key `ghostTakeover`, default `false`; the 2026-09-27 directive keeps the mouse free.
  When it is on, the owner's click or scroll, or a hand movement of more than 16 px, stops the action.
  - Owner input is told from NEXUS's by the injection tag (`dwExtraInfo`), not by cursor timing. That timing approach
    misfired twice live.
  - NEXUS's own moves re-anchor the 16 px measurement.
  - Typing never takes over.
- **Tagged input:** `shortcuts/exec.rs` SendInput is now tagged `NEXUS_INPUT_TAG`, so a shortcut that presses Esc never
  counts toward Esc twice. enigo (tag 100) and the Copilot hook ("NXCP") were already tagged.
- **`risk_words.rs` (new):** freefall's risk lists in 11 languages, with names normalised before matching.
  - Normalisation catches fullwidth letters, zero-width characters, Cyrillic look-alikes, `send_button` and similar.
  - `ghost_center::is_risky_target` now ORs this in, so Ghost refuses more names, never fewer.
  - Words dropped because they are common harmless targets: Format, Reply, Forward, Sent Items, Trash.
- **`run_click_element` ("click X" outside a Ghost session)** previously had no risk check at all. Now:
  - It refuses a risky name before any lookup or screenshot.
  - Before pressing, it reads the control actually under the point and up to 3 ancestors (`desktop_native::names_at`),
    and refuses if any of them is risky (freefall's floor rule). This catches a vision point or a fuzzy match landing on
    "Send".
  - The click can now be stopped (`ghost_guard::stop_requested` instead of `|| false`).
  - Each click is timed.
- **`ghost_timing.rs` (new):** one JSONL line per click (`lookup_ms`, `locate_ms`, `dispatch_ms`, `total_ms`) and per
  stop (`stop_ms` from the second Esc to everything stopped), in `<app data>/ghost-timing.jsonl` and as `[LAT]` log
  lines.
- **`ghost_ticket.rs`** (SkydiveKit's single-use action ticket and drift check) was first added here, then moved to P2
  (change 250), its first user: the CI dead-code gate rejects a module with no caller.
- **`ghost.rs` tests:** the seven tests that drive the session, drill counter and stop flag now run one at a time.
  They already raced about 1 run in 5 before this change.

## Verify
- New tests pass: `risk_words` (4), `ghost_guard` (11, including the deleted detector's failure case: a NEXUS glide
  between two hand twitches is not a takeover), `ghost_timing` (2), and 2 new
  `vision_click_gate_tests` (refuse before lookup, check under the point before the press, no unstoppable click).
- Full `cargo test --lib`: 4,145 passed, 1 failed. The failure, `open_routing::...a_slow_service_times_out...`, is a
  timing test that passes 3 of 3 runs on its own, and this change does not touch that code. `ghost::tests` passed 6
  of 6 runs.

## CI fixes (2026-12-16, before merge)
- `scripts/desktop-control-harness` compiles `ghost_center.rs` on its own: it now includes the real `risk_words.rs`
  (dependencies `regex`, `unicode-normalization`).
- Two failures that were already on `main` are fixed here too, from the owner's `fix/ci-agent-watch-harness-and-mutations`
  work:
  - **agent-watch harness:** `agent_link::due_reminders` takes today's date as a parameter (no `chrono` in the offline
    harness), and the harness gains `agent_hooks::now_ms` and an `app_dirs` stub.
  - **`contributor-mutation-check.mjs`:** the mutated copy in a temp folder points every relative import back at the real
    scripts folder (it only did so for `build-provenance.mjs`).

## Not done / not run
- **Not run live.** The P1 targets still to measure live:
  - double Esc stops a running 5-step Ghost task in under 100 ms (read `esc_twice_stop` `stop_ms`);
  - with `ghostTakeover` on, a session with the hand resting on the mouse has zero false stops.
- Settings UI for `ghostTakeover` is not added; set it in `settings.json`. The value is read each time the guard arms.
- Risky clicks are refused, not asked about. Asking by voice comes with P2 (point-then-click ring).
- The global LL hooks are installed and removed per action. If installing fails, a warning is logged and that action has
  no Esc twice. Ghost's own single-Esc session exit still works.
- macOS/Linux: the guard is a no-op there.
