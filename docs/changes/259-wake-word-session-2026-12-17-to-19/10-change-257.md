# `docs/changes/257-the-command-survives-a-slow-wake-check.md` (new)

PR 2, written with the commits "Keep 8 s of mic audio…" and "Wake check: follow Groq refusing mid-check…".

## What the document holds

- **Step 0 of plan 252.** The recording buffer grew from 2.5 s to 8 s, so a command said during a slow check is not
  cut. It explains why this was chosen over starting a real capture early.
- **The broken guard.** The test `every_candidate_clip_is_the_short_one` could never pass at first, so 3 of the first
  5 deliberate breaks were not real catches. It records the fix and the rerun.
- **The mid-check follow-up:**
  - `check_wait_step`;
  - polling every 50 ms;
  - a cold local engine is not waited for.
- **The owner's decision on the Copilot key:** a press while listening, before any speech, still cancels ("Cancel,
  as now").

## Why it matters

It is honest about a test that was wrong for a day. Anyone reading the earlier claim "5 of 5 caught" can see it was
corrected.
