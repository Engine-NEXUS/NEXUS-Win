# 212 - Fast screen analysis and optional Gemini Live (plan)

**Status:** Part A (fast screen analysis) built and unit-tested 2026-12-03 (change 228), NOT yet measured live. Part B (Gemini Live, B1-B7) built and unit-tested 2026-12-03 (change 229), NOT run against Google or measured live; the owner must confirm the Live model id (default `gemini-4-live`, Google's recommended Live model per the AI Studio docs read 2026-12-03) in AI Studio.

## Context
The owner studied EricTechPro/jarvis and wants two things from it in NEXUS:
1. **Screen analysis with no 2-second wait.** Today "analyse my screen" takes about **5–12 s** from end of speech to
   the first word of the answer (only the "On it, sir" ack comes at ~1 s). Cause (from the code): one **non-streamed**
   Gemini call that must write a big JSON tour (up to 5 items, boxes, summaries, `maxOutputTokens` 8192,
   `screen_tour.rs:1103`), with 4–5 serial UIA probes, a second capture for OCR (full-res PNG round trip), a YouTube
   fetch, an 80 ms sleep, crops and a logo fetch (up to 2.5 s) all **before** narration starts (`orchestrator.rs:5492–5770`).
   Jarvis is fast because it captures one window (≤1568 px JPEG q85), sends it **with** the question, streams the
   reply and speaks sentence by sentence, with an instant filler line.
2. **Gemini Live as an optional conversation mode** (speech in, speech out over one websocket), like Jarvis's Live mode.
   The owner chose: **Live may run commands, but only by handing them to NEXUS's own command centre** (same gates and
   confirmations), and for screen analysis **a spoken answer first, the visual tour after**.

This brings forward phase C6 of `docs/features/195-natural-conversation-and-interruption-plan.md` (which said "after
C1–C5"); the owner has decided to do it now, still off by default and never the only path.

Rules kept: owner controls builds/runtime (I only edit and run tests); Jarvis is **AGPL-3.0**, so ideas are ported,
no code is copied.

---

## Part A — Fast screen analysis (do first; Part B reuses it)

**Target:** first spoken word of the answer p50 ≤ 1.5 s, p95 ≤ 2.5 s after end of speech (screen intents only).

**A0. Measure first.** Add a `[SCREEN]` line per run in `latency.rs` style: probe, capture, encode, request sent,
first token, first clause, first audio, tour ready. `[LAT]` currently stops at the ack and hides all of this.

**A1. New fast path `src-tauri/src/screen_quick.rs`** (called from `run_screen_analysis`, `orchestrator.rs:9112`,
before the tour branch at :5492):
- One capture of the chosen region (reuse `screen_context::choose_region` :231 and `vision::capture_region_pair`
  :289), resized to **1280 px long side, JPEG q80** (between today's 768/q70, too small for text, and Jarvis's 1568/q85;
  tune with A0 numbers).
- `streamGenerateContent?alt=sse` with the existing pooled client and model ladder (`vision.rs:45–63`, `tour_model_ladder`
  :2395), `thinkingBudget: 0`, short prompt ("answer the user's question about this screen in 2–3 spoken sentences"),
  `maxOutputTokens` ~256. Count usage with the existing quota ledger (`record_use` :644, `exhausted` :779).
- Feed the SSE text into the existing clause splitter `clause_stream.rs` and `tts::open_answer_stream` (as
  `try_stream_answer`, `orchestrator.rs:3847`, does), so the first clause is spoken while the rest is generated.

**A2. Take everything else off the critical path.**
- Capture starts right after the single `collect_target` probe, in parallel with the ack; drop the two back-to-back
  probes in `enrich_target` and the extra probe before capture (`orchestrator.rs:5578`).
- OCR clues, YouTube metadata and logo fetch no longer block the fast answer. OCR (if kept) reads the **same native
  frame** instead of a second BitBlt + PNG encode (`ocr.rs:38–68`).
- Replace the fixed 80 ms sleep (:5599) with a one-frame wait after `set_capture_excluded`; move crop/JPEG work into
  `spawn_blocking`.
- Ack: skip the 800 ms deferral (`frontend/src/net/ackDefer.ts:7`) for screen intents, or use a pre-made line.

**A3. Tour after the answer.** Run `screen_tour::analyze_tour_script` (:1141) in the background on the **same frame**,
also streamed; when ready it draws the boxes/sidebar **silently** (its overview is no longer spoken, since A1 already
answered). Item lines are spoken only if the user asks ("show me" / "walk me through it").

**A4. Warm before you ask (Jarvis trick).** On wake fire, pre-open the TLS connection to Gemini, and optionally grab a
speculative frame into a 10 s memory-only slot (setting, default on, off in privacy mode). If the turn is a screen
intent, it uses that frame: the screen as it was when you started talking, with no NEXUS orb in it.

---

## Part B — Gemini Live conversation mode (optional, off by default)

**B1. Settings.** `voiceMode` = `"classic"` (default) | `"live"`, plus `liveModel`, `liveVoice` (strings, so no
feature-registry row needed; add a reader like `read_stream_answers`, `commands.rs:3226`). UI: a "Conversation engine"
select in `SettingsSidebarApp.tsx` → `AudioTab` (:745). Disabled when `localSttOnly` is on or there is no Gemini key
(`read_api_key(app,"gemini")`, `commands.rs:3126`). Check the current Live model name and endpoint against Google's
docs at implementation time (they are previews and change).

**B2. `src-tauri/src/gemini_live.rs`: the socket.** `tokio-tungstenite` (already in Cargo.toml, rustls) to the Live
`BidiGenerateContent` endpoint. Setup: AUDIO responses, voice, system instruction (NEXUS persona + "short spoken
sentences, no markdown"), tools (B6), input/output transcription, sliding-window context compression, session
resumption. Handles: audio parts (24 kHz PCM16), `interrupted`, `turnComplete`, `toolCall` / `toolCallCancellation`,
`goAway` + resumption handle reconnect (max 3 tries), error → reason `key|quota|network|dropped`. Emits a small
`LiveEvent` enum over an mpsc channel. Pure message handling is in testable functions with an injected socket.

**B3. Mic tap.** In the 80 ms chunk loop of `wakeword_oww.rs` (:1631–1654), when a call is open send the post-AEC
chunk as PCM16 (`stt_stream::to_i16`, :109) to the call; skip wake detection and normal STT capture while open
(same `continue` pattern as :1858); respect `MIC_BATON_PASSED`.

**B4. Playback.** A streaming 24 kHz player modelled on `tts::play_audio_streamed` (:1869): `rodio` sink, echo
reference via `barge_gate::push_render_audio`, volume lease `ensure_live_speech_lease` + `heartbeat` (`volume.rs`:479,
:497), media hold, captions from output transcription via `speech_sync`. Cut-in: server `interrupted` **and** a local
check (mic RMS above a threshold for ~150 ms while she speaks → stop the sink at once); thresholds logged for tuning.

**B5. Call lifecycle and UI.** With `voiceMode = live`, a wake or a Ctrl+Space tap opens the call; another tap,
"goodbye", or 60 s of silence hangs up. Orb states via `OrchestratorEvent::State`; your words to `SpeechPill`
(`stt:partial` / `stt:transcript`), hers as captions. Log `[LIVE]` per call: setup ms, first-audio ms per turn,
cut-ins, tool calls, errors.

**B6. Commands through NEXUS (owner's choice).** Declare a few tools to Gemini:
- `run_nexus_command(text)`: calls the existing `process_transcript` path (`orchestrator.rs:959`) with a
  `source: live` flag, so every parser, `center::prepare_action` gate and confirmation stays as today. The Result
  text goes back to Gemini as the tool answer, and the frontend skips its own `speak()` for `source: live` results
  (`frontend/src/net/orchestrator.ts:779`). A confirmation returns "NEXUS is asking the user to confirm on screen".
- `look_at_screen(question?)`: the Part A capture, pushed into the call as an image (realtime video input), so Live
  answers about the screen with no extra round trip.
- Slow tools are declared non-blocking so she keeps talking ("one sec") while they run.

**B7. Fallback.** Any key/quota/network/drop error: hang up, say one line, and that turn (and later ones) use the
normal pipeline until the user re-opens Live. Never in privacy mode.

---

## Files
- New: `src-tauri/src/screen_quick.rs`, `src-tauri/src/gemini_live.rs`, `src-tauri/src/live_player.rs` (or inside
  `gemini_live.rs`).
- Changed: `orchestrator.rs` (screen fast path, tour in background, `source: live`), `screen_context.rs`, `ocr.rs`,
  `vision.rs` (SSE helper), `screen_tour.rs` (silent tour), `wakeword_oww.rs` (tap), `hotkey.rs` (open/hang up),
  `commands.rs` (settings readers), `lib.rs` (register commands), `latency.rs` (`[SCREEN]`), frontend
  `net/orchestrator.ts`, `net/ackDefer.ts`, `settings-sidebar/.../SettingsSidebarApp.tsx`.
- Docs (repo convention): `docs/features/2xx-fast-screen-and-gemini-live-plan.md`, a `docs/changes/` record, an
  AGENTS.md entry; note in plan 195 that C6 was brought forward by the owner.

## Verification
- **Rust unit tests:** SSE parse → clauses; quick prompt/body shape; Live message handling with a fake socket
  (audio, interrupted, turnComplete, toolCall/cancel, goAway → resume, errors → reason); local cut-in rule; tool bridge
  returns gated results (a forged "send/delete" still asks to confirm); mic tap off when the call is closed.
  Run: `cargo test --lib -- --test-threads=1` and `cargo test --tests --features custom-protocol,admin-brain -- --test-threads=1`.
- **Mock-server tests** for `streamGenerateContent` like the existing 3 in the C1 work.
- **Frontend:** `npm --prefix frontend test` (no double speech for `source: live`, settings select).
- **Gates:** `check-ipc-contract`, `dead-code-audit`, `check-turn-ends`, `check-feature-registry`, hygiene, colors.
- **Owner live proof (owner builds and runs):** 20 "analyse my screen" turns and 20 Live turns; read `[SCREEN]` and
  `[LIVE]` lines. Pass: screen first word p50 ≤ 1.5 s / p95 ≤ 2.5 s; Live first audio clearly below today's 0.9–1.3 s;
  zero commands run without the normal confirmation.

## Order
A0 → A1 → A2 → A3 → A4, then B1 → B2 → B3/B4 → B5 → B6 → B7. Part A is useful on its own even if Live is never turned on.
