# Acceptance tests: understanding and actions

For [plan 266](../features/266-understanding-and-actions-plan.md). **None of these has been run.** Use the contributor copy, not the daily
one. Write down the version, the date, the sentence as heard, and the engine that heard it.

"5 of 5" means five tries with the normal voice at the normal distance.

## A. Speech

| # | Do | Expected |
|---|---|---|
| A1 | 60 recorded commands through each engine | table of word errors; Groq large at most 5 % on commands |
| A2 | Enter a wrong Groq key, give a command | Settings red, one spoken notice, the command is still heard locally |
| A3 | Second command within a minute | no second notice |
| A4 | Simulated daily limit on the large model | turbo is used; the wake word still works |
| A5 | Privacy mode, network watched | no audio leaves the computer |
| A6 | Setting small, then medium | the health page names the model that is loaded |

## B. Understanding (5 of 5 each)

| # | Say | Expected |
|---|---|---|
| B1 | shut down / power off / turn off the laptop | shutdown begins; say "cancel" |
| B2 | shut the laptop | a question |
| B3 | type for me; write it for me | Ghostwriter |
| B4 | do that for me, with nothing open | a question |
| B5 | how do I shut down my laptop? | the how-to card, no shutdown |
| B6 | give me a minute; tell Priya to call me; buy cloth | nothing of the above |
| B7 | 200 held-out sentences, written by someone who has not seen the grammar | 95 % right, no wrong risky action |

## C. Shut down after the agent

On a computer that may really be switched off.

| # | Do | Expected |
|---|---|---|
| C1 | Setting off, "after Claude has completed, shut down the laptop" | a question; "yes" arms it once |
| C2 | C1, Claude finishes, hands off | countdown, goodbye, **the computer is off** |
| C3 | the same with Codex and with Antigravity | the same |
| C4 | C1, answer "no" | says that it will not shut down; it stays on |
| C5 | move the mouse during the countdown | stops and says so |
| C6 | a document with unsaved text is open | stays on; the reason is said at the next start |
| C7 | terminal with three tabs, one is the agent | off, or a reason; never silence |
| C8 | the agent waits for a permission | not treated as finished |
| C9 | the next day the same sentence | asks again: the permission was for one plan |

## C2. Shut down at a set time ([change 280](../changes/280-shut-down-at-a-set-time.md))

| # | Do | Expected |
|---|---|---|
| C10 | "shut down my laptop in 3 minutes" | the time is read back, a chip counts down; at the time an announcement, the goodbye, **the computer is off** |
| C11 | the same, "cancel" during the announcement | stops; the computer stays on |
| C12 | "shut down my laptop at <time in 20 minutes>" | a warning 5 minutes before; "give me ten more minutes" moves it |
| C13 | "restart / sleep / lock my laptop in 1 minute" | each does what was said, once |
| C14 | "shut down my laptop in 5 minutes", then close the lid for 10 minutes | after waking up: a question, no shutdown |
| C15 | the time comes during a call | nothing during the call; a question afterwards |

## D. Tasks (Claude, Codex, Antigravity)

| # | Do | Expected |
|---|---|---|
| D1 | "give X this task, add a line to the readme", project in front | window within 2 seconds, the task has started, the file changes |
| D2 | the same without a project | asks for the project; nothing starts |
| D3 | the agent is not installed or not signed in | says exactly that |
| D4 | a task with quotes, `&`, `;` and a line that begins with `--` | arrives as text; nothing else is run |
| D5 | the agent wants to run a command | it asks; NEXUS does not answer for the owner |
| D6 | it finishes | one report |

## E. Panel

| # | Do | Expected |
|---|---|---|
| E1 | a PR check fails (test repository) | panel at the right, no banner |
| E2 | arrow left twice, then right | left by way of the centre, and back |
| E3 | close it, let it open again | right |
| E4 | the panel is open on the left, new content arrives | stays on the left |
| E5 | 1366 wide, 4K at 150 %, second monitor on the left | nothing leaves the screen |
| E6 | the PR cannot be identified | exactly one notification |

## F. Notifications (Windows 11, macOS, Linux with GNOME and KDE)

| # | Do | Expected |
|---|---|---|
| F1 | an alert | in the system's own style, named NEXUS, stays in its list |
| F2 | click | the right panel opens |
| F3 | three reports on one subject | one entry with the newest text |
| F4 | NEXUS closed, click on an old entry | NEXUS starts and opens it, or the entry was removed at closing |
| F5 | Do Not Disturb | the system's choice is respected |
| F6 | permission refused (macOS) | history and mark, no NEXUS box, not asked again |
