# `src-tauri/src/wake_check.rs`: Smart mode no longer wakes unchecked on a weak score

PR 1, commit "Wake word: stop uncalled wakes, keep real calls when no check can run".

## What was wrong

`fire_without_asking(shape, prob, engine_is_fast)` decides, in Smart mode, whether a lone short sound may wake NEXUS
with no speech check at all. That happens when there is no fast speech engine to ask (no Groq key, or local-only
mode). It accepted any score at or above the wake threshold (`DETECTION_PROB`), and it did not look at the room. In
the owner's log of 2026-12-17, a room sound scored 0.869 and woke NEXUS with no words checked.

The non-Smart path had just been given a stricter rule in the same PR (see [04-wakeword_oww.md](04-wakeword_oww.md)):
a 0.90 floor and a quiet room. So the two paths disagreed.

## What the change does

- **New constant `SURE_WITHOUT_CHECK_PROB = 0.90`:** the score a call needs to wake with no speech check. It must
  equal `wakeword_oww::VERIFY_FAIL_OPEN_PROB_FLOOR`; a test in `wakeword_oww.rs`
  (`the_unchecked_floor_is_the_same_on_both_paths`) keeps the two equal.
- **New signature `fire_without_asking(shape, prob, engine_is_fast, quiet)`.** It wakes only when all of these hold:
  - the sound stands alone;
  - the score is finite;
  - there is no fast engine;
  - the room is quiet;
  - the score is at least 0.90.

  Below that, the candidate goes on to the slow local check instead of being dropped.
- **The caller** (`verify_candidate` in `wakeword_oww.rs`) passes `!room_is_noisy()`.

## Tests

`without_a_fast_engine_a_lone_call_wakes_and_talk_does_not` was rewritten with 11 cases:

| Case | Result |
| --- | --- |
| 0.92, quiet room, no fast engine | wakes |
| 0.70 | asks the local engine instead |
| 0.869, the 2026-12-17 room sound | does not wake |
| 0.99 in a noisy room | does not wake |
| a fast engine is available | always asks |
| talk (not a lone sound) | never wakes |
| a score of 0 | does not wake |
| NaN | does not wake |
| exactly 0.90 | wakes |

Deliberate break: I lowered the floor back to the wake threshold, and the 0.869 case failed. Caught.

## Not checked

Smart mode is not the owner's setting (`wakeVerifyMode` is empty, which means "always ask"). This path was fixed
for consistency and for users without a Groq key; it was not seen live.
