# 280: Shut down at a set time

2026-12-25. "Shut down my laptop at 10 pm" was refused ("I can't do that at a set time"). Now it works, for shutting down,
restarting, sleep, the lock and signing out.

## What can be said

| Said | What happens |
|---|---|
| "shut down my laptop at 10 pm", "... in half an hour", "tonight at 11 restart the pc", "set a shutdown timer for 20 minutes", "wait ten minutes and shut down the laptop" | the time is read back, and a countdown chip shows on the stage |
| "make it 11 pm", "cancel that", "give me ten more minutes" | changes or ends the plan, for one minute after NEXUS spoke of it |
| "move the shutdown to 11", "postpone the shutdown by half an hour", "don't shut down before 11 pm" | the same at any time |
| "cancel the shutdown", "cancel the 10 pm shutdown", "don't shut down my laptop" | ends it. If a plan for a coding agent is held as well, both end |
| "when will the laptop shut down?", "is the shutdown still planned?" | the time and how long that is |
| "shut down my laptop later", "... tomorrow" | NEXUS asks for the time; nothing is planned |
| "turn it off in ten minutes" | may mean the music: NEXUS says so; nothing is planned |
| "... every day at 10 pm", "... on Friday" | refused: one plan, at most 24 hours ahead |

A bare "at 10" is the next 10 o'clock, and the answer says which one.

## What happens at the time

1. Five minutes before (only if the plan was made at least 15 minutes ahead, and not for the lock): "please save your work".
2. Thirty seconds before: the announcement. It names coding agents that are still working. "Cancel" stops it.
3. Then the same steps as for a spoken "shut down": the goodbye, apps are closed the way their X button does it, unsaved work
   stops it, and "cancel" still counts until the end.

It **asks** instead of acting when the laptop was asleep at that moment, or when a meeting or a task of NEXUS was in the way.

- Using the keyboard does not stop it, unlike the shutdown after an agent: here the owner named the time.
- The plan is kept in memory only. If NEXUS is closed or restarted, the plan is gone and the laptop stays on.
- For the last three hours before a shutdown Windows is asked not to fall asleep by itself. The screen may still go dark.
- The setting "power commands" switches this off too. "Unattended shutdown" has nothing to do with it.

## Where

`power_timer.rs` (new): the grammar, the plan, `Engine::step` (what happens each second, pure) and the loop. The times are
read by the grammar of the reminders (`voice_reminders.rs`). The agent card shows the plan that will really happen, and its
cancel button drops the one it shows.

## Fixed on the way

- "Cancel" during one countdown now says so if another shutdown still stands.
- "Remind me in half hour" was not understood, only "half an hour".

## Tested

- All Rust tests on Linux, among them about 200 sentences: which ones plan, which ask, and which stay what they were (music,
  reminders, WhatsApp messages, questions, stories about yesterday). Type check for Windows without warnings.
- In the running app on Linux, sentences given as text: plan, change, ask, cancel, cancel during the countdown, the countdown
  to its end. Linux refuses the power call, so nothing went off there, and NEXUS said so ("I couldn't shut the laptop down").
  Found and fixed this way: a second countdown before the lock ("Locking in 1 seconds"), silence when the lock failed, and
  "tomorrow at 12 AM" where people say "at midnight".
- The countdown chip and the card, seen on screen.

## Not tested live

- Nothing was spoken into a microphone, and no Windows laptop was shut down, restarted, locked or put to sleep by this.
- Keeping Windows awake in the last hours, and the question after waking up, are checked by tests of the rules only.
- To try: rows C10 to C15 in the [acceptance tests](../testing/understanding-and-actions-acceptance.md).
