# `docs/changes/258-on-device-wake-check-in-shadow.md` (new)

PR 3, commit "Docs: change 258 and plan 252 status…".

## What the document holds

- **Why:** four ignored calls on 2026-12-18, and the owner's question about Groq.
- **What was built:**
  - the window kept by the engine;
  - takes saved at setup;
  - scoring;
  - the decision table;
  - the `wakeLocalCheck` setting and its `[WAKE-LOCAL]` log line.
- **What was measured:** 48 Windows-voice clips. It records that the first design failed (raw distances all
  0.012-0.049), what fixed it, and why the word never decides alone.
- **Checks:** the 11 new tests at that time (12 after the extra test), and the 10 deliberate breaks with the one that
  survived first.
- **The owner's next steps:**
  1. Record ten takes.
  2. Run a day in shadow.
  3. Set the cut-offs, then switch the check on.

## Why it matters

It is the only place that says plainly that the check has never seen the owner, so nobody switches it on early.
