# Change 228: fast screen analysis (plan 212, Part A)

Date: 2026-12-03. Working tree, not committed, not built or run (the owner builds). Plan:
`docs/features/212-fast-screen-and-gemini-live-plan.md`.

## What changed

"Analyse my screen" / "what is on my screen" used to wait 5-12 s for one non-streamed JSON tour. Now a plain request
takes a fast path: one capture, a 1280 px JPEG q80, a STREAMED Gemini call (`streamGenerateContent?alt=sse`,
`thinkingBudget 0`, 256 tokens, the user's own words and the foreground app/title/URL in the prompt) whose clauses go
straight into the existing answer-stream speaker (same pattern as `try_stream_answer`: the first clause is the
`Result` with `stream: true`, then `answer:final`). The visual tour is built afterwards, in the background, from the
SAME frame and shown silently (callouts on the timed schedule, then the sidebar).

- **A0** `[SCREEN]` line (`screen_quick::ScreenTimings`): probe, capture, encode, request, first_token, first_clause,
  first_audio (hooked into `latency::first_audio`), tour_ready, frame (fresh or prefetch), model, ms after end of
  speech, outcome. Printed when the background tour ends (or at once on a fallback or cancel).
- **A1** `src-tauri/src/screen_quick.rs`: prompt, body, model ladder (the tour's ladder; the next model is tried only
  before any text arrived; a 400 about thinking is retried once without `thinkingConfig`), quota via `record_use` and
  `apply_rate_limit`, cancel polled every 80 ms, `clause_stream` splitter reused. Orchestrator `run_screen_quick`;
  a failure before the first word returns to the old narrated tour.
- **A2** no enrich/OCR/YouTube/extra probe/logo/crops before the answer; the 80 ms sleep is 20 ms; JPEG and crop work
  run in `spawn_blocking`; no spoken ack (spinner and wave only; "One moment, sir." after 5 s of silence). Because no
  ack is emitted, `ackDefer.ts` needed no change (the old tour path keeps its 800 ms deferral).
- **A3** `narrate_tour_script_opts(..., silent)`; `screen:tour_start` carries `silent`; `screenTour.ts` leaves the orb
  and speech state alone for a silent tour. `build_tour_payload` (crops, logos, lens) is shared with the old tour.
  Routing (`screen_quick::route`): plain prompts go fast; "walk me through", "show me each", "step by step", "one by
  one", "point out", "tour" keep the narrated tour. Setting `screenQuick` (default true) turns the fast path off.
- **A4** on wake (`wakeword_oww.rs`, `hotkey.rs`): `router::warm_connections` also opens the vision client's
  connection (GET of the model list, no generation quota; the existing 20 s spacing), and
  `screen_quick::prefetch_on_wake` stores a full-monitor frame in a memory-only slot (10 s, single use, same
  foreground window handle required). Setting `screenPrefetch` (default true; off with `localSttOnly`, in meetings, or
  without a Gemini key). Both settings are JSON flags read with defaults, no struct field, so no feature-registry row.

## Tests

See the AGENTS.md entry and the session report for counts. Rust (`cargo test --lib screen_quick -- --test-threads=1`):
routing, request body (image, 256 tokens, thinkingBudget 0), prompt, SSE to clauses, size cap, prefetch expiry and
single use, the `[SCREEN]` line, and five mock-server tests (streamed clauses and request shape, next model only
before text, thinking retry, rejected key, cancel). Frontend: a silent-tour test in `screenTour.test.ts`.

## NOT verified

Nothing ran inside the app. Not measured: the real first-word time (target p50 <= 1.5 s), whether the live Gemini
models accept `thinkingBudget: 0` (a 400 is retried without it), the silent callouts on the real overlay, the
speculative frame with a real wake word, the wave and spinner without the ack. Known limits: the prefetched frame is
matched by window handle only (a tab switch inside the same window gives the old tab); the active request stays set
until the background tour ends (up to about 30 s), which keeps proactive announcers quiet; conversation memory does
not record the spoken screen answer (the old tour did not either). Owner proof: 20 "analyse my screen" turns, read
the `[SCREEN]` lines.

## Cross-check fixes (2026-12-03)

- "Walk me through my screen" (no analyse verb) now reaches the narrated tour: `run_screen_analysis` uses the computed `ScreenRoute` instead of `wants_narrated_tour` alone (it fell through to OCR before).
- When the fast path fails with quota, a rejected key or no network, the tour's Gemini ladder is skipped (it would fail the same way after up to 25 s) and the local OCR answer is spoken at once, with the existing key/quota guidance or an "offline" line.
- Tests after the fixes: `cargo test --lib -- --test-threads=1` 3951 passed, 0 failed, 52 ignored; frontend 1402 passed; ipc, dead-code and turn-end gates pass; feature-registry still fails only on `pauseMediaWhileSpeaking` (pause-media work).

## Live measurements and fixes (2026-12-04, owner's free Gemini key, contributor profile)

Run with `--features contributor`, `NEXUS_REAL_KEYRING=1` and the contributor TAURI_CONFIG / NEXUS_MANAGED_PYTHON (`scripts/contributor-cli.mjs`); the key is in Windows Credential Manager as `nexus-apikey-gemini.com.nexus.assistant.contributor`. Ignored tests in `screen_quick.rs`: `screen_quick_smoke_real_ladder`, `_model_status`, `_image_matrix`, `screen_quick_encode_bench`.

**Bugs found and fixed**
- Every model failed (no text, ~7 s). The lite models answer `thinkingBudget: 0` with a bare HTTP 400 ("Request contains an invalid argument", no mention of thinking), so the old retry never ran. Now `thinkingLevel: minimal` -> `thinkingBudget: 0` -> no thinkingConfig, stepping down on any 400; a 400 `API_KEY_INVALID` is not retried (`is_key_error`).
- The fast path reused the tour ladder (slowest model first). It now has its own: `QUICK_MODELS` = `gemini-flash-lite-latest`, `gemini-3.1-flash-lite`, `gemini-3.5-flash`, `gemini-3.5-flash-lite`; `screenQuickModel` puts a chosen model first. `gemini-2.5-flash-lite` answers 404 for new users.
- Same model, same request: first token 1.7-4.3 s (5-7 s on 2026-12-03). New backup request: if the model has sent nothing after `HEDGE_AFTER` (2.5 s) the next model is asked too and the first to send data wins (`stream_ladder`); no new model after `LADDER_BUDGET` (9 s), which counts as busy. Busy now goes to the OCR answer ("Screen vision is slow right now, sir, so I read the text instead.") instead of the slow tour.
- The fast path now emits the stock screen ack ("On it, sir."); the frontend holds it 800 ms and drops it when the answer is first.

**Measured (1440x900 screen)**

| Step | Debug build | Release build |
|---|---|---|
| Capture | 110-300 ms | 16-56 ms |
| 1280 px q80 JPEG | 1.3-2.8 s | 57-101 ms |

First token with the image, `gemini-flash-lite-latest` 1.3-3.0 s (median ~2.2 s), `gemini-3.1-flash-lite` 1.8-4.3 s; `gemini-3.5-flash` 18-192 s on images (not used first). End to end with the backup: 1.3, 1.6, 3.8, 4.2 s to the first clause (4 runs). Expected in the app: ack at ~0.8 s, answer usually ~2.3 s.

Tests: `cargo test --lib -- --test-threads=1` 3956 passed, 0 failed (4 new mock-server tests for the backup race, 1 for the bad-key 400, the thinking step-down test rewritten for a bare 400); ipc, dead-code, turn-end and hygiene gates pass; feature-registry still fails only on `pauseMediaWhileSpeaking`. Not yet heard inside the app.

## Analyse wave follows the answer (2026-12-04)

The owner's wave (one ring, strength 80, design review 2026-11-22) ran on a fixed 5.6 s clock, while the fast path answers in 1.3-4.3 s (up to 9 s before the OCR fallback): it was still crossing the screen while NEXUS spoke, a silent tour's `screen:tour_end` cut it mid-way, and a slow answer could outlast it. Same look, new clock (`syncedFrame`, `SYNC_WAVE` in `stage/analyseWaveModel.ts`):

- waiting: the ring leaves fast and keeps creeping outward toward 82% of the way to the far corner, never finishing on its own, strength never below 40% of the ring's;
- `screen:analyse_done` (new; `orchestrator::wave_done`, sent when the first clause is ready and whenever the fast path gives up or is cancelled): it sweeps from where it is to the edge and fades out in 450 ms, so it ends as the voice starts;
- `screen:tour_start` / `screen:tour_end` now finish it the same way instead of cutting it; `orb:cancel` still clears it at once; with no answer it finishes after 12 s; reduced motion keeps the single wash.

Tests: 7 new vitest cases (`analyseWaveModel.test.ts`, 16 total); frontend 1409 passed, tsc clean; ipc, dead-code, turn-end, colours and hygiene gates pass. Not yet seen in the app.
