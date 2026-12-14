# 244: A follow-up capture keeps the words said right after NEXUS stops speaking (2026-12-14)

Source: R1 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`; plan
`docs/features/242-voice-duplex-listening-and-barge-in-plan.md`. This record covers the first half (the seed); the second half
(Rust opens the capture itself) is added to this record by its own commit.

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

## Verify
- `cargo test --lib -- followup_seed`: 2 tests (the pure rule at its edges; the start goes through the one capture start and the
  command never seeds the hot-mic loop). Frontend `tsc --noEmit` clean.

## Not done / risks
- **Not run live.** The recovered audio starts at the `tts_playing` falling edge, which is after the 200 ms (question) or 500 ms
  tail, but may still hold the last echo of NEXUS's voice. `directed::evaluate` drops verbatim replays of its own line and the
  echo filter in `stt.rs` still applies. Watch the log line `stt-capture: follow-up seeded with Nms recovered since the reply ended`
  and any transcript that starts with NEXUS's own words.
- A follow-up started by a wake word or the hotkey is not seeded (they have their own seeding by the wake point).
