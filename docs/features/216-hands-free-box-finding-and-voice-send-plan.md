# Plan 216: hands-free typing without clicking, sending by voice, and Hex's speech model on the owner's voice

**Status (2026-12-04):** H1 (find the box), H2 (give the foreground back) and H3 (send by voice, with the check) built and unit-tested, change 230; **not yet run in the app**. H4 (Parakeet vs Groq on the owner's voice) proposed as its own session, not started.

## Context

The owner can't dictate hands-free: NEXUS keeps saying "Click into a text box, sir." They also want to say "send it" and
have the message go, and to know whether Hex's speech model (Parakeet TDT 0.6B v3) is as accurate as NEXUS's current
engine (Groq Whisper large-v3-turbo) **on their own voice**.

Plan 214 (2026-12-04, the single dictation plan) does not cover the first two problems, and its bench phase F6 is the
right home for the third. This plan fills those gaps; it does not repeat 214.

**Owner decisions (2026-12-04):**
- A bare "send it" said on its own while typing asks "Send it?" once, then sends on "yes". "Nexus, send" still sends at
  once. Inside a longer sentence ("please send it by Friday") it stays text.
- Accuracy test on the owner's real voice: download Parakeet (~650 MB, CC-BY-4.0) and record ~30 sentences once.

## What the code does today (verified)

1. **Why it asks for a click.** `typing.rs` `text_box_now()` → `read_field` (`typing.rs:78-95`) + `is_text_box`
   (:51-59) looks **only at the control that has keyboard focus**. If that isn't an editable Edit/Document, it says
   "Click into a text box, sir." (`typing.rs:489`) or "I can't see a text box…" (:651). Nothing ever *searches* for a
   box. The "finding the box" step (03 plan §3, T4) was never built.
2. **NEXUS steals the focus itself.** The sidebar takes the foreground (`dyn_windows.rs:65-72` `focus: true`,
   `commands.rs:1198-1212` `set_focus` + `SetForegroundWindow`, `UnifiedSidebar.tsx:125` `window.focus()`). After any
   sidebar answer, "type for me" sees a NEXUS control → refusal (`dictation.rs:43` "The focus is on NEXUS itself").
   Nothing remembers or restores the app the user was in.
3. **Sending.** Inside a typing session only "Nexus, send" works (`typing.rs:366-383`, `press_send` :676: Enter, or
   Ctrl+Enter for Gmail/Outlook); nothing checks that the message actually left. Outside a session "send it" becomes
   `confirm_send` (`intent_parser.rs:8310`), which is not a supported label (`center.rs:96-102`), so NEXUS answers
   "I can't perform that action yet". The WhatsApp ghost drill stops at "Draft ready, say send" (`ghost_drill.rs:199`)
   and the following "send" hits the same refusal.
4. **Accuracy was never measured on real NEXUS audio.** The harness exists (`src-tauri/examples/stt_eval.rs`,
   `voice_eval.rs` engines Groq/GroqLarge/Local, `scripts/voice_eval_set.py` recorder, `scripts/voice_scorecard.py`),
   but there are no recordings on this PC (`eval_set/` absent, no D: drive). Published numbers only: Parakeet TDT
   0.6B v3 averages 6.3 % WER vs 7.8 % for Whisper large-v3-turbo on the Open ASR set (model cards). Parakeet is
   **English + 24 European languages, no Hindi**; Whisper covers Hindi.

## H1 — Find the text box instead of asking for a click (the main fix)

New `src-tauri/src/text_target.rs`, used by `typing.rs` in place of the focused-only check
(`text_box_now` at :483 and :644, `box_at_press` :192):

1. **The focused control**, if editable (today's `is_text_box`, kept).
2. **The last app the user was in**, when the foreground is a NEXUS window: remember the last non-NEXUS foreground
   window (a small `WinEvent EVENT_SYSTEM_FOREGROUND` hook, or a sample on wake before any NEXUS window shows) and bring
   it back before looking (`SetForegroundWindow` with the usual `AllowSetForegroundWindow` dance already used in
   `desktop_native`). Ends today's "The focus is on NEXUS itself" refusal.
3. **The editable control under the mouse** (`ElementFromPoint`), if it is in that window.
4. **The app's one message box**: walk the foreground window's UIA tree for editable controls (reuse
   `desktop_native::candidates()` :206, extended to Edit / editable Document / Group-Custom with an editable
   ValuePattern or TextPattern). Rank by: known compose boxes (WhatsApp "Type a message", Gmail "Message Body",
   Outlook, Teams, Slack, Telegram, Discord, Chrome/Edge web inputs by name/automation id), then bottom-most
   visible multi-line box, then largest. **If exactly one wins clearly, focus it** (UIA `SetFocus`, else a click at its
   centre through the existing input path) and type.
5. **Several equal candidates** → show numbered labels on the overlay (reuse the `desktop_choices.rs` sidebar/voice
   choices) and ask "Which box? Say one, two…". **None** → today's line, said once.

Rules kept: every safety refusal in `dictation::refusal` (password, elevated, protected, NEXUS) still applies to the
*chosen* box; `insert_text_checked` (`desktop_native.rs:465`) still verifies. The pure ranking function takes a list
of control descriptors so it is unit-tested without Windows.

## H2 — NEXUS stops taking the focus from your app

- Sidebar answers shown during or just before typing: open it without activation (`SWP_NOACTIVATE` like the stage,
  `stage.rs:357-365`) unless the user clicked it or it needs keyboard input (forms, settings).
- `start_dictation_session` (`orchestrator.rs:238`) / `typing::start_stream`: if a NEXUS window is in front, hand the
  foreground back to the remembered app first (H1 step 2).
- Keep `focus: true` for Settings/Setup windows (they need typing).

## H3 — Sending by voice

1. **Bare "send it" while typing** (owner's choice): `typing.rs` `classify` gets a `SendAsk` result for "send" /
   "send it" / "send the message" said as a **whole segment** (nothing else in it). NEXUS asks "Send it?" (earcon +
   chip; one short spoken line is allowed here because the session pauses); "yes / yeah / send" → `press_send`; anything
   else → cancel and keep typing. Inside a longer sentence it stays text (tests from `typing.rs:719-731` kept).
2. **"send it" right after a typing session or a ghost WhatsApp draft**: make `confirm_send` a supported label
   (`center.rs:96-102`) routed to a new handler that sends in the **last typed-into window** if it is still open,
   the box still holds what NEXUS typed, and that was < 2 min ago; otherwise "There's nothing ready to send, sir."
   The WhatsApp ghost draft (`ghost_drill.rs:199`) records the same "ready to send" state, so "send" after
   "Draft ready" works.
3. **Check it went** (03 plan T5): after Enter / Ctrl+Enter, read the box again (`insert_text_checked`'s reader);
   empty or changed → "Sent, sir."; still holding the text → try the app's "Send" button by name (UIA Invoke) once,
   then report honestly. Never press twice.
4. Confirmations: sending stays behind `center::prepare_action` (a send is a message on the user's behalf); the
   "Send it?" question is that confirmation, so there is no second prompt.

## H4 — Parakeet (Hex's model) vs Groq on the owner's voice (214 F6, first slice)

1. **Record once** (~10 min): `scripts/voice_eval_set.py` with a 30-sentence script: 10 messages with names
   (Rahul, Priya, mummy, app names), 8 with numbers/times/e-mails, 6 commands ("open WhatsApp", "send it"),
   6 longer dictation sentences; Indian English as the owner speaks. Stored in git-ignored `eval_set/`, never committed.
2. **Engines:** Groq whisper-large-v3-turbo (today), Groq whisper-large-v3, local Moonshine small (today's fallback):
   all already in `stt_eval.rs`. **Parakeet TDT 0.6B v3 int8 ONNX**: a small Python runner in
   `scripts/dictation-bench/` using an isolated venv (`onnx-asr` or `sherpa-onnx`, CPU), model downloaded once from
   Hugging Face into `%LOCALAPPDATA%\NEXUS-bench\models` (not the repo). Same clips, same WER code.
3. **Measure:** word error rate, names right, numbers right, end-of-audio → text latency, peak RAM of the engine.
4. **Output:** `docs/testing/dictation/stt-owner-bench-<date>.md` with the table and a recommendation for 214 F8/F13
   (local engine choice). Decision rule from 213: Parakeet is offered only if names ≥ Groq and ≤ 900 MB.

## Order and size

H1 + H2 first (they fix the complaint, ~3-4 days), then H3 (~2 days), H4 in parallel (needs the owner's 10-minute
recording; ~1 day of work). H1/H2 touch `typing.rs`, `dictation.rs`, new `text_target.rs`, `commands.rs`,
`dyn_windows.rs`, `orchestrator.rs`; H3 touches `typing.rs`, `center.rs`, `orchestrator.rs`, `ghost_drill.rs`;
H4 touches only `scripts/dictation-bench/` and docs, so it can run in its own session.

## Verification

- **Unit (Rust):** candidate ranking (focused wins; NEXUS foreground → last app; one compose box chosen; two equal →
  ask; password box never chosen); `classify` table for bare "send it" vs "please send it by Friday"; the
  send-state expiry (2 min, window gone, text changed); `confirm_send` routing.
- **End to end** (WebView2 debug port, as `scripts/e2e-media-hold/`): with focus deliberately elsewhere (chat list,
  NEXUS sidebar), inject "type for me" + two sentences + "send it" + "yes" into Notepad, WhatsApp Desktop and Gmail in
  Chrome; read results back over UI Automation; check no Enter in a box NEXUS did not type into.
- **Gates:** `cargo test --lib -- --test-threads=1`, `npm --prefix frontend test`, ipc / dead-code / turn-end /
  hygiene scripts.
- **Owner live script:** WhatsApp open on the chat list, say "type for me", "hi Rahul, reaching in ten minutes",
  "send it", "yes" — no click at any point; then the same with the NEXUS sidebar open.
- **H4:** the bench table on the owner's 30 clips.

Docs: `docs/features/216-hands-free-box-finding-and-voice-send-plan.md` (this plan), a note in 214 that 216 adds
H1-H3 and the first F6 slice, change records per phase, AGENTS.md entry.
