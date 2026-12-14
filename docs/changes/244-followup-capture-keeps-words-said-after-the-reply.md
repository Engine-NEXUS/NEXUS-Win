# 244: A follow-up capture keeps the words said right after NEXUS stops speaking (2026-12-14)

Source: R1 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`; plan
`docs/features/242-voice-duplex-listening-and-barge-in-plan.md`. This record covers both halves: the seed (above), and Rust opening the capture itself at the end of a question (below).

## Problem
When NEXUS asks a question the answer window opened only after the frontend's chain of calls (tail wait, two reads, wake handler,
`start_stt_capture`). The capture started with no audio (`start_stt_capture_inner(origin, None)`), so words said in that gap were
lost although the mic ring (`VERIFY_RING`) held them. The owner then had to repeat the answer. Before the 2026-12-12 fix the gap
was 675 ms in the owner's log; afterwards it was never measured.

## Change
- `src-tauri/src/wakeword_oww.rs`
  - `start_stt_capture_after_reply(origin)` seeds the capture with the ring audio since NEXUS's voice ended
    (`MeetingState::ms_since_tts_ended`). It takes the ring lock first, like the other seeded starts (`start_stt_capture_seeded`,
    `start_stt_capture_barge`), so no chunk can fall between the seed and the first live chunk, and it goes through
    `start_stt_capture_inner` (lifecycle bookkeeping, `SEED_UPTO`, captions get the seed too).
  - Pure `followup_seed_samples(since_tts_end_ms, since_capture_start_ms, ring_len)` decides how much to recover: nothing when
    NEXUS never spoke or its voice ended more than `FOLLOWUP_SEED_MAX_MS` (2 s) ago; never audio older than the previous capture's
    start (that audio belongs to that turn); never more than the ring holds; 16 samples per millisecond.
  - mock-wake stub.
- `src-tauri/src/commands.rs`: `start_stt_capture` takes `seed_from_reply_end`; it applies only to `Origin::Direct`. The Ghost
  hot-mic loop is never seeded (its audio is gated as open-mic speech and must start fresh).
- `frontend/src/stage/orbRuntime.ts`: `triggerFollowupListen` sends `seedFromReplyEnd: true` for every non-hot-mic follow-up.

## Second half: Rust opens the answer capture itself
- `tts.rs`: after a line's voice AND tail end (all four speaking paths), `maybe_preopen_follow_up` asks
  `wakeword_oww::preopen_follow_up` to open the capture instead of waiting for the screen's chain of calls.
- `preopen_allowed` (pure): only a successful line that asks something, with a request id, switch `followUpRustOpen` on (hidden,
  default on), follow-up window > 0, no Ghost session, no meeting or pause, no capture already running, mic not held by the frontend,
  voice not stopped or replaced meanwhile.
- **Claim-or-abort handshake**, so the mic never listens without the screen knowing: the screen's follow-up start calls
  `claim_preopened()` and adopts the live capture (no restart, nothing cleared); a capture not claimed within 1500 ms
  (`PREOPEN_CLAIM_MS`) is aborted. A wake, hotkey or abort in between changes the session id and ends the hand-over. Offers, errors and
  long-running replies, which the screen still decides, therefore cost at most 1.5 s of an unseen open mic.
- `asks_for_answer` (last sentence ends in "?", or contains a phrase such as "shall i", "let me know", "which one"; mirrors
  `frontend/src/net/replyNeedsInput.ts`) is added to `tts.rs` as a pure function. The owner's local working tree already carries the same
  function (with a shorter 200 ms tail for such lines); the text is identical so the two merge cleanly. The base commit still waits 500 ms
  after every line.
- The base has no Gemini Live call, so that input of the rule is not part of this change.

## Verify
- `cargo test --lib -- followup_seed early_open a_reply_that_asks`: 5 tests (early-open conditions, the claim-or-abort handshake in source, the question rule) plus `followup_seed`: 2 tests (the pure rule at its edges; the start goes through the one capture start and the
  command never seeds the hot-mic loop). Frontend `tsc --noEmit` clean.

## Not done / risks
- **Not run live.** The recovered audio starts at the `tts_playing` falling edge, which is after the 200 ms (question) or 500 ms
  tail, but may still hold the last echo of NEXUS's voice. `directed::evaluate` drops verbatim replays of its own line and the
  echo filter in `stt.rs` still applies. Watch the log line `stt-capture: follow-up seeded with Nms recovered since the reply ended`
  and any transcript that starts with NEXUS's own words.
- A follow-up started by a wake word or the hotkey is not seeded (they have their own seeding by the wake point).
- The second half gains little over the first (the screen's steps are milliseconds and the first half already recovers the words); it mainly
  starts endpointing, captions and the echo guard at the true end of the voice. Watch for `early capture not claimed by the screen` in the log:
  if it appears on real follow-ups, raise `PREOPEN_CLAIM_MS`.
