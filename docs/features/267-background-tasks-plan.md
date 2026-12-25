# 267: Tasks in the background

Status: 2026-12-25, the phase 0 tool is built and waits for the owner's run; the rest is a plan. Research: [background tasks](../research/background-tasks-2026-12-25/README.md).

**Goal.** You say it, you keep working, it is done. No window jumps up, the mouse does not move, no letter you type is lost.
A small chip on the stage shows what runs, and "stop" ends it.

## The rule: a ladder

For every task NEXUS takes the first step that works, and never goes further down without saying so.

| Step | Way | You see | Used for |
|---|---|---|---|
| 1 | The app's own door (API, link, command line) | nothing | mail, calendar, GitHub, files, coding agents, reminders, volume (built) |
| 2 | Windows media controls | nothing | pause, next, resume (built) |
| 3 | Named buttons and boxes in an app that is behind | nothing, or a flicker | Spotify (built), WhatsApp, other open apps |
| 4 | NEXUS's own invisible browser | nothing | websites |
| 5 | In front, as Ghost mode does now | everything | the rest, after asking: "I need the screen for this, sir. Now?" |

## Safety rules

1. Sending, deleting, buying and shutting down keep their question. The question names the person and the text.
2. Check the target right before the last step, and look at the result after it. Not seen means "I couldn't confirm it".
3. If you are using that same app, NEXUS does not touch it: it asks or waits.
4. One background task per app at a time. The mouse moving does not stop a task that does not use the mouse.
5. No code inside other apps, no modified apps, no second WhatsApp connection.
6. One message at a time, only when asked. Never in bulk, never on a timer.

## Phases

### 0. Measure on the laptop (first, small)

A read-only tool, run once with your permission, that writes a table: for each app you use, can its buttons, boxes and headers be
read while it is open, behind another window, and minimised? It records control kinds and yes or no, not chat names or messages.
For WhatsApp also, in your own "message yourself" chat: does the link fill in the text, and can Send be pressed from behind?

**Why first:** phases 2 and 3 depend on the answers, and they cannot be found in the cloud.

**Built:** [the check and how to run it](../../src-tauri/dev_tools/background_check/README.md). Tried on a stand-in page in Edge,
[it already showed](../changes/281-background-check.md): a page covered from the start cannot be read, a 4-pixel strip at the
screen edge is enough, and a box filled directly can send nothing or the old text.

### 1. The quiet runner

Take the focus keeper out of `media_player.rs` so that every task can use it. Today `desktop_native::perform` refuses any window
that is not in front; it gets a background variant that uses named controls only and never falls back to the mouse. Add the chip,
"stop", and a log line per task: focus changes, time in front, mouse moves.

### 2. Music, unseen

- Spotify stays invisible during the search and only the mini player appears. Spotify closed: start it behind.
- The accessibility way becomes the normal way. The Web API way is switched off before 7 January 2027 unless you decide otherwise.
- YouTube: play in a small window instead of a tab over your work (to be tried).

### 3. WhatsApp through your own app

"Send Mummy: on my way" → "To Mummy: on my way. Send it?" → "yes" → the link fills in the text, NEXUS checks that the header is
Mummy and the box holds exactly that text, presses Send by name, checks that the box is empty, and gives the focus back.

- Works with and without Ghost mode. The separate bridge is no longer used for sending.
- Header or box unreadable: nothing is sent, and NEXUS offers to do it in front.
- This also ends the risk that text lands in the chat that was open before.

### 4. Your other apps

"In the background, press ... in ..." for apps that phase 0 marks as readable. Start with the three you use most.

### 5. Websites

An invisible browser that belongs to NEXUS, with its own sign-ins, which you do once per site. Not your Chrome profile: it cannot
be open twice, and opening it to other programs would expose everything you are signed in to. Reading first; forms later.

### 6. Look again at Windows

When Windows Agent Workspace is open to other makers' apps, compare it with step 4. Until then no second Windows session: apps
you already have open do not work well there.

## When it is good enough

Measured on the laptop, 20 runs per task, while someone types in another window:

| Measure | Goal |
|---|---|
| Lost or misplaced letters | 0 |
| Mouse moved by NEXUS | 0 |
| Another window in front | never for steps 1, 2 and 4; under 100 ms for step 3 |
| Message to a wrong person | 0; one is enough to stop the phase |
| "Done" said when it was not | 0 |
| Task finished | 19 of 20 |

## What will not be possible

"Every task" is not a promise anyone can keep. Games, drawing apps, administrator windows and apps with unnamed buttons need the
screen. App updates can break step 3; then NEXUS says so and asks for the screen.

## Decisions for the owner

1. May the phase 0 tool look at Spotify and WhatsApp on the laptop? Yes (2026-12-25), for this tool only.
2. Spotify Web API: switch it off before 7 January 2027 (recommended), or keep it at your own risk?
3. WhatsApp: accept the small account risk of confirmed single messages?
4. After phase 3, which three apps come next?
