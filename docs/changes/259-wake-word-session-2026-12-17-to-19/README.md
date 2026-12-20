# 259: Wake word session, 2026-12-17 to 2026-12-19, every change file by file

This folder records everything one working session changed, one document per changed file. The session's goal was
the wake word: stop NEXUS waking when nobody called it, and stop it ignoring the owner when they did call. Each file
document says:

- what was wrong;
- what the change does;
- the exact functions and constants;
- the tests and the deliberate breaks;
- what was not checked.

## The problem, as the owner saw it

1. **2026-12-17:** NEXUS woke on its own, and the Copilot key opened and closed a turn in one press.
2. **2026-12-18:** after Groq's free quota (100 requests a day) ran out, NEXUS ignored four calls in a row. The
   speech check moved to the local engine, which needs 2-3 s and often started cold; the room rule then refused
   every unchecked call.
3. The owner asked why the wake word still depends on Groq when a check that runs on the laptop had already been
   planned (plan 252). Steps 1, 2 and 5 of that plan were built.

## Files changed

| # | File | Document | Pull request |
| --- | --- | --- | --- |
| 1 | `src-tauri/src/hotkey.rs` | [01-hotkey.md](01-hotkey.md) | PR 1 |
| 2 | `src-tauri/src/wake_check.rs` | [02-wake_check.md](02-wake_check.md) | PR 1 |
| 3 | `src-tauri/src/lazy_stt.rs` | [03-lazy_stt.md](03-lazy_stt.md) | PR 1 |
| 4 | `src-tauri/src/wakeword_oww.rs` | [04-wakeword_oww.md](04-wakeword_oww.md) | PR 1, 2, 3 |
| 5 | `src-tauri/src/local_wake_check.rs` (new) | [05-local_wake_check.md](05-local_wake_check.md) | PR 3 |
| 6 | `src-tauri/src/voice_profile.rs` | [06-voice_profile.md](06-voice_profile.md) | PR 3 |
| 7 | `src-tauri/src/commands.rs` | [07-commands.md](07-commands.md) | PR 3 |
| 8 | `src-tauri/src/lib.rs` | [08-lib.md](08-lib.md) | PR 3 |
| 9 | `docs/changes/256-…` (new) | [09-change-256.md](09-change-256.md) | PR 1 |
| 10 | `docs/changes/257-…` (new) | [10-change-257.md](10-change-257.md) | PR 2 |
| 11 | `docs/changes/258-…` (new) | [11-change-258.md](11-change-258.md) | PR 3 |
| 12 | `docs/features/252-…` (new) | [12-plan-252.md](12-plan-252.md) | PR 2, 3 |
| 13 | `docs/testing/feature-ratings.json` and `.md` | [13-feature-ratings.md](13-feature-ratings.md) | PR 2 |

Not changed in the repository, but done in the session: see [14-operations.md](14-operations.md):

- builds;
- swapping the running copy;
- closing PRs #98 and #99;
- the branch survey.

## The three pull requests

All three are stacked on `main` as of 2026-12-19 (after PRs #107 and #108), three commits each.

1. `wake/uncalled-wakes`: stop uncalled wakes, and keep real calls when no check can run.
2. `wake/slow-check-keeps-command`: an 8 s recording buffer, and following Groq when it refuses in the middle of a
   check.
3. `wake/on-device-check`: the on-device check (scoring, wiring, docs), in shadow mode.

## How the wake path works after this session

```
mic → wake model (stage 1, threshold 0.68) → candidate (audio + the feature window it judged)
   → on-device check (shadow: log only; on: a clear yes/no decides here)
   → speech check: Groq 1.2 s, or the local engine 2.5 s (also when Groq refuses mid-check)
   → no answer? unchecked rules: 0.90 floor + quiet room, or a repeat right after a near miss
   → wake: the command capture starts from the wake word's position in the 8 s buffer
```

## What is still open

- The on-device check has never seen the owner. The owner must record the ten Voice Lock takes, run a day in
  shadow, and then the cut-offs are set from the `[WAKE-LOCAL]` log.
- Plan 252 steps 3-4: a keyword spotter and a speech engine inside NEXUS to replace Groq for the unclear middle.
  Both need model downloads, which need the owner's approval.
- The wake model itself was not retrained (the owner's choice: the check first, data later).
