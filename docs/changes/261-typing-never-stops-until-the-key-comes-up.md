# 261: Typing stops only when the key comes up, and every "type for me" reaches Ghostwriter (2026-12-20)

Owner: "it says that it can't type for me", and typing stops in the middle although the Copilot key or Ctrl+Space is
still down, also after a silence.

## What the owner's log of 2026-12-20 shows

| Time (UTC) | What happened |
|---|---|
| 10:40:48, 10:40:56 | "Type for me" was heard as "Pipe for me." and "Typed for me." No rule knew them, so the chat model answered "I cannot type for you". It can only talk. |
| 10:41:05 | A press was taken for a double count. The recording went on as a tap, so holding the key did nothing, and the next press cancelled it. |
| 10:42:06 | After 8.9 s the key came up and went down again 110 ms later (key bounce). NEXUS ended the sentence and started a new recording. The screen still showed "listening", took the new call for a second press and killed the recording 10 ms after it began. The first sentence then counted as out of date and was not typed. |

## Causes and fixes

**Typing that stopped early**

1. **Key bounce.** A release counts after the key has stayed up for 180 ms (`hotkey::pump_call_key`). Both keys go through
   one thread, so a press is never handled before the release that came first. Typing starts 180 ms later than before.
2. **The screen killed new recordings.** A call that Rust started is never cancelled by the screen
   (`stage/holdOrb.ts`), and Rust refuses any stop or takeover while the key is down (`wakeword_oww::hold_live`). Only
   the release, the ten minute limit or the user's own cancel ends it.
3. **The screen forgot the key was down.** `reset()` cleared `keyHeld`, which switched the "nobody is talking" timers
   (8 s and longer) back on during a pause. Only Rust changes `keyHeld` now.
4. **The sentence before was thrown away.** Each recording now carries its own record (typed or command, window, release time).
   A new press no longer makes the previous sentence out of date. Both are typed, in order, once the key is up.
5. **60 s limit.** Now 10 minutes. At the old limit the words also went to the command route and were not typed.
6. **Long pauses.** The loudness check averages the whole recording, so a sentence with a minute of thinking around it was
   dropped as "quiet". Long silences are now shortened and long recordings are cut in their pauses, transcribed
   in pieces and joined (`hold_audio.rs`). A failed piece is tried once more. If it still fails, nothing is typed
   and the rest stays on screen.
7. **A press that cancels, kept down.** After 700 ms NEXUS listens, so words spoken into that press are not lost. Not in
   Ghost mode.
8. **Hands-free typing** ended after 30 quiet seconds. Now after two minutes, in Ghost mode too.

**"I can't type for you"**

9. `typing_request.rs` is the one place that decides whether a sentence asks for typing: ordinary wordings, "type for me"
   by sound ("pipe", "typed", "tight") and Ghostwriter by sound ("ghost rider", "host writer"). It looks at whole sentences only.
10. A sentence no rule knows that still asks NEXUS to type starts Ghostwriter and does not go to the chat model. The
    chat model is also told never to say that NEXUS cannot type.
11. "Type hello" with no text box lost the words. They now stay on screen with Copy and Type again, in Ghost mode too.

**Also:** two sentences spoken one after the other no longer run together ("...tomorrow.Please..."), paused media stays paused for the
whole recording, and NEXUS does not start talking by itself between two hands-free sentences.

## How others do it

Wispr Flow: hold records, release submits, a very short press is an accident, an interruption submits what it has and never
drops it, and a desktop session lasts up to 20 minutes. NEXUS now follows the same rules, with a 10 minute limit.
[Hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free),
[longer sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes),
[first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation).

## Checked

**Live, in the isolated test copy** (2026-12-20, debug build, hidden desktop, `scripts/test-talk-key.mjs`). The key handling,
recording, Groq and screen code were real. Recorded synthetic speech replaced the microphone, files replaced the key, and a file
replaced the text box.

| Scenario | Result |
|---|---|
| 30 s of silence in the middle of a hold | one complete sentence, nothing typed before the release |
| The 110 ms key bounce from the log | one complete sentence |
| Released, pressed again 0.35 s later | both sentences, in order |
| 103 s hold with pauses, 12 sentences | all 12, in order, 1.1 s after the release |
| A press that cancels, kept down and talked into | typed |
| "Pipe for me", "Typed for me", "open ghost rider" and 3 more | Ghostwriter started each time |
| Hands-free, 45 quiet seconds between two sentences | both typed |

One sentence said nine times in a hold came back twice: the speech step collapses exact repeats. Not changed.

**Automatic:** Rust 4269 passed, frontend 1419 passed, the turn-end, hygiene and IPC gates pass, and the owner-laptop
build (Copilot key) compiles. 12 deliberate breaks were all caught by the tests.
The dead-code gate reports nothing new from this change; it asks to shrink its list by one item that the wake-word branch
now uses (`voice_profile.rs: acceptance_threshold`).

## Second live round, on top of the merged wake-word work (2026-12-20)

More scenarios, all passing: a tap after typing is still a spoken command that ends on silence; a second press cancels; an empty
hold types nothing; ten quick sentences in a row, none lost or doubled; a hold with no text box runs as a command only after
the release. `test-isolated-app.mjs`: 31 of 31. About 25 everyday commands (reminders, timetable, calendar, Ghost mode, Command
Hub, questions) were routed as before.

It found three faults, all fixed:

1. **"type hello" sometimes said "I can't find a text box".** Worker threads are reused, and the accessibility client's plain
   constructor refuses a thread that uses COM the other way. All callers now use `desktop_native::ui_automation()`.
2. **The cloud model sometimes answered an older question** ("who wrote hamlet" got "The capital of France is Paris"): 3 wrong in
   about 25. Old and new messages shared the label "User:". `router::new_message` sets the new one apart: 0 wrong in 40, and
   follow-ups ("who was he") still work. "What did I just ask you" still gets a useless answer.
3. **"scroll down" was told to say "type for me"**, from the typing line this change added to the cloud instructions. Narrowed.

## In the owner's NEXUS (2026-12-20, 22:05)

Release build 89c7a6c0df0f33d4 was built and swapped in, and started through the login task. The Copilot button hook and the hotkeys registered,
the microphone is live, no panics or errors. Not yet used by voice or with the real key.

Seen in the log, older than this change: the answer window after "Want the apps from earlier today back, sir?" closes after
1.5 s ("early capture not claimed by the screen"), although the screen asked for it 16 ms after it opened. The old build did the same.

## Not checked

- The real Copilot key and the owner's voice. The test copy has no keyboard, so key events came from files.
- Typing into a real window after these changes, and the joining space in WhatsApp, Gmail or Word.
- If Windows swallows the release (for example the screen locks mid-hold), the recording can now run for up to 10 minutes,
  before 60 s. The next press ends it.

Related: "open Notepad and type hello" is change 260 (separate branch, PR #112).
