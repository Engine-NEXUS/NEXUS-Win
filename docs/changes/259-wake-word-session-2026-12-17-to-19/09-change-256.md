# `docs/changes/256-uncalled-wakes-floor-quiet-room-and-copilot-double-press.md` (new)

PR 1, commit "Docs: change 256".

## What the document holds

It is the change record for the first round of fixes (2026-12-17), plus a follow-up section dated 2026-12-18:

- **The diagnosis:** the uncalled wakes of 2026-12-17, taken from the owner's daily-copy log. They were room sounds
  scoring in the 0.80s, waking with no words checked, in a room the old rule called quiet.
- **The fixes Opus 5.5 ranked:**
  - the 0.90 floor for unchecked calls;
  - the Copilot double press;
  - the stricter quiet-room rule (room speech within 15 minutes);
  - the same rule on the Smart-mode path.
- **The tests and the replay of the night's timeline.**
- **Follow-up 2026-12-18:** after Groq's 429, real calls were refused. Fixes A (an unheard lone call is not room
  noise), B (a repeat right after a near miss wakes), C (2.5 s for the local engine, the engine kept warm) and their
  tests and breaks.

## Why it matters

It is the record that ties the numbers (0.90, 900 s, 800 ms, 2.5 s) to the logs they came from, so anyone changing
them later can see why they are what they are.
