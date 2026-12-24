# 03. "When Claude has finished, shut down the laptop"

## What the owner sees

NEXUS says that it will. Later it even says that Claude has finished. The laptop stays on. A plain "shut down the laptop"
usually works.

## The chain, and each place where it can break

```
sentence → plan → is it allowed? → is the agent watched? → has it finished? → 15 s quiet
        → 30 s countdown → goodbye → close the apps → Windows shuts down
```

| # | Link | What stops it | Evidence |
|---|---|---|---|
| 1 | Sentence | "after **cloth** has completed ..." reaches the chat model. Before pull request 126 (2026-12-22) that model could promise a shutdown it cannot do | probe; PR 126 |
| 2 | **Allowed?** | `watchPower` is **`off` by default** (`commands.rs::default_watch_power`). The watcher then never starts | code |
| 3 | Practice mode | `dry` says what it would do and never shuts down | code |
| 4 | Watched? | The agent's hook is missing. Codex additionally runs a new hook only after the owner approves it once with `/hooks` inside Codex | code and Codex documentation |
| 5 | Finished? | "**if** Claude is completed ..." counts as a condition: the result must look perfect. "After Claude ..." does not | probe |
| 6 | Countdown | any key, mouse movement, a meeting, or an unreadable idle time cancels it | code |
| 7 | Close the apps | one app that asks "save?" stops everything after 8 seconds | `power_close.rs` |
| 8 | Waiting time | after 3 hours the plan is dropped | code |
| 9 | Windows | `shutdown /s /t 0` returning without an error counts as success; another program can still block it | code |

## The most likely cause

Link 2. With `off`, NEXUS answers in one breath:

> I understood: ... then shut down your laptop. Unattended shutdown is off, so your laptop will stay on. Say allow unattended
> shutdown to switch it on.

It does say that nothing will happen, but in the middle of a long sentence that begins with "I understood". Later a different
part of NEXUS announces that Claude has finished. For the owner this is one feature that promises and does not deliver.

**To confirm:** Command Hub, Agents, "Shut down when an agent finishes". Not checked on the laptop.

## A second likely cause, not proven

Link 7. The agent usually runs in a terminal. A terminal with several tabs, or a running program, can ask before it closes.
NEXUS would read that as "asking to save", stop the shutdown and say so to an empty room. This needs a test on Windows.

## Design

1. **The spoken sentence is the permission, for that one plan.** When the setting is off, NEXUS asks one short question:
   "Unattended shutdown is off. Allow it this once, sir?" After "yes", this one plan is armed. The setting stays off. The
   owner's rule for destructive actions (a confirmation) is met.
2. **Say what matters first.** Armed: "I'll shut down when Claude finishes, sir." Not armed: "I won't shut down: ..." Never
   start with "I understood" when nothing will happen.
3. **Check the chain when the plan is made**, not at three in the morning: hook present, last report seen, Codex approval,
   permission, windows that may ask. Name the one thing to fix.
4. **Show the plan** in the agent card: waiting for Claude, allowed, will shut down, with a cancel button.
5. **The plan's own windows.** The terminal of the agent that has just finished may be closed without asking, if nothing else
   runs in it. Documents with unsaved work still stop the shutdown.
6. **Afterwards.** Write why a plan ended (one line, with the link number from the table). Tell the owner at the next start:
   "I didn't shut down last night: Word was asking to save."
7. **"If" and "after".** Read back the condition when there is one: "only if it ends without errors".

## What must stay

- 30 seconds of countdown; "cancel", a key or the mouse stops it.
- Never close unsaved work by force. The forced close of Windows is not used, and a waiting time above zero in the Windows
  command also forces apps to close, so `/t 0` stays.
- A stop that cannot be explained is not a finish.

## Tests that exist

`watch_` (58), `power_` (71) and `session_verdict` (18) unit tests pass. They test the parts with a simulated clock. No test
goes from the spoken sentence to the shutdown call, and that is the gap this problem lived in.
