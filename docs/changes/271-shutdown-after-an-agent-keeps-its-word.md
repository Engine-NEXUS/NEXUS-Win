# 271. "Shut down when Claude finishes" asks, or does it

Plan 266, phase 3, except step 3.5.

## What was wrong

- Unattended shutdown is off by default. NEXUS answered "I understood: ... then shut down your laptop", and only at the end of
  that long sentence that the laptop would stay on.
- A missing hook, a silent agent or switched-off power commands were mentioned late or not at all.
- When the shutdown stopped at night (an app stayed open, the time ran out), NEXUS said so to an empty room. The next
  morning it could even say "Before the laptop went off, ...".
- A plan whose shutdown was never allowed was kept. Switching the setting on hours later could make it count an old finish.

## What changed

- **A question instead of a refusal.** With the setting off: "Unattended shutdown is off, sir. Shall I shut down your laptop this
  once when Claude Code finishes?" A yes allows that one plan; the setting stays off. A new plan, a restart of NEXUS, the
  time limit, or "turn off unattended shutdown" ends it. After a no, NEXUS only tells when the agent finishes. A yes to "Did you
  want me to shut down your laptop once Claude finishes?" (misheard sentence) counts as this permission too.
- **First words** (`watch_start.rs`): "I'll shut down ...", "I won't shut down: ..." or a question. The first broken link is named
  when the plan is made: power commands off, agent unknown, hook missing. For a missing hook NEXUS offers to add it and goes
  on with the plan. It also says when an agent has never reported (Codex: approve the hooks with `/hooks`) or does not seem
  to be working. The condition and the waiting time are read back.
- **An agent without a hook (Trae) never powers the laptop off.** "Went quiet" is no finish.
- **Agent card:** "Shuts down when Claude Code finishes" with a cancel button, in the opened Agent Island. Like the island
  itself it is hidden while the agent's own window is in front.
- **Why it stayed on** is written to the log and said at the next start, for up to 36 hours: an app still open, time ran out,
  errors, a meeting, the agent went on working, Windows refused. Endings the owner caused are not repeated.
- **Windows is not believed blindly.** If NEXUS still runs 90 seconds after Windows took the shutdown, it says so.
- A terminal that stays open is called "Windows Terminal wouldn't close", not "asking to save".
- Old plans are dropped after their time limit.

Unchanged: 30 seconds of countdown, a key or the mouse or "cancel" stops it, no app is closed by force, practice mode.

## Tested

- All Rust unit tests on Linux, in a copy with the three compile fixes that Linux needs. The same 7 tests fail as in changes
  269 and 270; everything else passes.
- New: the whole chain in one test, with a simulated clock and simulated windows: sentence, question, "yes", the agent stops,
  30 seconds, apps closed, one call to Windows. Four sentences, setting off and on. Also every way it must stay on: "no", a key
  during the countdown, Word or the terminal staying open, errors when the sentence said "if it is perfect", and a second
  plan without a new yes. The hook state, the speech and the call to Windows are stand-ins in this test.
- All 1,434 front-end tests, TypeScript, and the gates for settings, commands, turn ends, colours, documents and stray files.
  The card was looked at in a browser with test data.
- Unused code: no new finding in a Linux build. The gate itself compares a Windows build and was not run.

## Not tested

- Nothing was compiled or run on Windows. No laptop was shut down, no real agent was watched, nothing was spoken aloud.
- **Step 3.5 is open.** What Windows Terminal does with several tabs when it is asked to close is not known. If it asks, the
  shutdown still stops; the log line `[POWER] shutdown stopped: ... still open:` and the next start name it. Only after
  that test may NEXUS ignore the finished agent's own terminal.
- Windows are not checked for unsaved work when the plan is made; that shows only when they are closed.
