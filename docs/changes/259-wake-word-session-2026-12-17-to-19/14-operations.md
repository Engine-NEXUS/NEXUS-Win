# Session operations (no file in the repository changed)

These things happened during the session without touching a source file. They are recorded so the state of the
laptop and of GitHub can be explained later.

## Pull requests closed

- **#98 and #99** ("Voice duplex 1/2" and "2/2") were closed at the owner's request on 2026-12-18. Their content was
  already in `main` through PR #101 and the 2026-12-15 fixes, so they conflicted and had nothing new to merge.

## Branch and PR survey (2026-12-18)

The owner asked whether anything had been missed:

- **Open PRs:** #108 (app packs) and #107 (Ghost planner sentence case) went into the daily build and have since
  been merged to `main`. #94, #93 and #89 were left out because they conflict.
- **Branches with real work and no PR:** `fix/hand-click-ripple-at-cursor`, `fix/voice-typing-gaps`, `record`,
  `claude/nexus-dexter-comparison`.

## Daily builds of the owner's copy

All builds are the personal profile with the admin brain, swapped in through the build tool, which asks the running
copy to finish its turn and restarts NEXUS through the `NEXUS` login task.

| Build | What it added |
| --- | --- |
| `06681cc7` | fixes A/B/C, PRs #107 and #108 |
| `beb3bed9` | step 0, the 8 s buffer |
| `b820a764` | Groq refusing mid-check |
| `135c05226f9e89f8` (2026-12-19 21:05 IST) | the on-device check, in shadow |

On 2026-12-19 a first rebuild failed. Another session, working in `A:\NEXUS\wt-daily-build`, installed and started
its own daily copy (main + the earlier wake fixes) while mine was compiling, so Windows refused to replace
`nexus.exe`. The owner approved the swap, and the rebuild replaced it with a copy that contains everything it had,
plus the on-device check and the Ghost planner fix.

## Microphone

On 2026-12-18 the Intel SST microphone driver locked to silence again. The owner restarted Windows Audio as admin
(`Restart-Service -Name Audiosrv -Force`), and the mic came back (peak 0.11, then 1.4).

## Branches used

- **`fix/uncalled-wakes`:** the working branch, with five commits.
- **`build/daily-2026-12-18`:** local only. `main` plus the wake branch, app packs and the Ghost planner fix. It is
  what the daily copy is built from.
- **`wake/uncalled-wakes`, `wake/slow-check-keeps-command`, `wake/on-device-check`:** the same work reshaped into
  three PRs of three commits each, on top of the current `main`.

## What CI found while the PRs were raised

- The first CI run of PR 1 failed at `Cargo check (mock-wake)`: `cannot find value VERIFY_TIMEOUT_MS in this scope`.
  The constant was compiled out with the `mock-wake` feature, but the new `verify_timeout_ms` always needs it. The
  local tests never built with that feature. Fix: the constant is no longer behind the feature switch. The three
  branches were then checked with `cargo check --features mock-wake` before pushing.
- PR 3 uses `SpeakerVerifier::acceptance_threshold`, which was listed as unused. Its line was removed from
  `scripts/baselines/dead-code.txt` (129 → 128 known findings).
