# 245: The echo canceller keeps its converged filter and the whole reply reference (2026-12-14)

Source: R2 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`.

## Problems found in `barge_gate.rs` / `wakeword_oww.rs`
1. `reset_aec()` runs on every idle 80 ms mic chunk and rebuilt the AEC3 processor each time: every reply started with an unconverged filter (and a heavy allocation per idle chunk).
2. The reference ring dropped its OLDEST samples beyond 8 s, so a longer reply was compared against audio from the wrong moment.
3. The AEC-based onset (Silero + RMS, 2 chunks) had no warm-up; the `EchoGate` fallback did.
4. Nothing said how much echo the canceller removed.

## Change
- `reset()` keeps the filter; a filter idle for more than 120 s is rebuilt (room, volume or device may have changed).
- Reference cap 60 s; beyond it the newest samples are refused so the start stays aligned.
- `aec_warmed_up()`: the AEC onset is ignored for the first 40 frames (400 ms) of a reply (`wakeword_oww.rs` onset).
- Per-reply log `[AEC] reply: N frames, mic rms a -> b, erle X dB` (also notes a refused over-cap reference). Only meaningful while the owner is quiet.

## Verify
4 new tests in `barge_gate::tests` (filter kept across 50 idle resets, stale rebuild, cap/refusal, ERLE maths, counters and warm-up); the 19 `barge_gate` tests pass.

## Not done / not run
- **Not run live.** Nobody has measured whether a kept filter helps or hurts on this laptop; read the `[AEC]` lines (an ERLE near 0 dB means it cancels nothing). The reference is still timed by the mic, not by playback, and the Windows 11 OS echo-cancellation alternative is not tried.
- The warm-up delays a barge-in in the first 400 ms of a reply.
- R3 (pause instead of duck) must not ship before these `[AEC]` numbers look good.
