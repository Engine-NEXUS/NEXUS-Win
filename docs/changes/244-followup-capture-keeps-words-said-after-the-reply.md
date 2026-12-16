# 244: A follow-up capture keeps the words said right after NEXUS stops speaking (2026-12-14)

Source: R1 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`.

## Problem
When NEXUS asks a question, the answer window opened only after the frontend's IPC calls (tail wait, two reads,
wake handler, `start_stt_capture`). The capture started with no audio (`start_stt_capture_inner(origin, None)`), so
words said in that gap were lost although the mic ring (`VERIFY_RING`) held them. The owner then had to repeat the answer.

## Change
- `wakeword_oww.rs`: `start_stt_capture_after_reply(origin)` seeds the capture with the ring audio since NEXUS's voice
  ended (`MeetingState::ms_since_tts_ended`). Pure `followup_seed_samples`: nothing if NEXUS never spoke or the reply
  ended more than 2 s ago (`FOLLOWUP_SEED_MAX_MS`); never older than the previous capture's start (that audio belongs to
  that turn); never more than the ring holds. Same ring-lock order as the other seeded starts, goes through
  `start_stt_capture_inner` (lifecycle bookkeeping, `SEED_UPTO`, captions).
- `commands.rs`: `start_stt_capture` takes `seed_from_reply_end`; used only for `Origin::Direct`. The ghost hot-mic loop is never seeded.
- `orbRuntime.ts`: `triggerFollowupListen` sends `seedFromReplyEnd: true` for every non-hot-mic follow-up.

## Second half: Rust opens the answer capture itself (same day)
- `tts.rs`: after a line's voice AND tail end (all four speaking paths), `maybe_preopen_follow_up` asks
  `wakeword_oww::preopen_follow_up` to open the capture, instead of waiting for the screen's chain (tail, two reads, wake
  handler, `start_stt_capture`).
- `preopen_allowed` (pure): only a successful line that `asks_for_answer`, with a request id, switch `followUpRustOpen`
  on (hidden, default on), follow-up window > 0, no Ghost session, no meeting/pause, no Gemini Live call, no capture
  already running, mic not held by the frontend, voice not stopped or replaced meanwhile.
- **Claim-or-abort handshake** (so the mic never listens without the screen knowing): the screen's follow-up start calls
  `claim_preopened()` and adopts the live capture (no restart, nothing cleared); a capture not claimed within 1500 ms is
  aborted. A wake, hotkey or abort in between changes the session id and ends the hand-over. Offers, errors and long-running
  replies, which the screen still decides, therefore cost at most 1.5 s of an unseen open mic.
- The first half's seeding still applies when the screen starts the capture itself.

## Verify
Rust: 2 new tests (`followup_seed_*`). Frontend `tsc` clean.

## Not done / risks
- **Not run live.** The recovered audio starts at the `tts_playing` falling edge, which is after the 200/500 ms tail,
  but may still hold the last echo of NEXUS's voice; `directed::evaluate` drops verbatim replays and the echo filter in
  `stt.rs` still applies. Watch the `stt-capture: follow-up seeded with Nms` log line and any transcript that starts with NEXUS's own words.
- The gain of the second half over the first is small (the screen's IPC steps are milliseconds; the first half already
  recovers the words). It mainly starts the endpointing, captions and echo guard at the true end of the voice.
- Not run live: whether the screen's follow-up start always arrives inside the 1500 ms claim window (watch for
  `early capture not claimed by the screen` in the log; if it appears on real follow-ups, raise `PREOPEN_CLAIM_MS`),
  and whether an early capture fights a screen that later decides not to open a window (offer, error).
