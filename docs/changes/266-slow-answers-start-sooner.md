# 266: slow answers start sooner

2026-12-22. Step 3 of the speed plan (`docs/features/265-…`). Builds on change 265 (who refused is remembered).

## What was wrong

- NEXUS waited for the whole answer before it said a word. Usually that is about 0.7 s, but the slowest of 20 questions
  took 2.6 s (the first spoken sound of the same questions started after 0.97 s at worst when the answer was spoken
  while it was written; measured 2026-11-25 outside the app, `docs/changes/202-duplex-c0-barge-counters-c1-streamed-answers.md`).
- When the first service was slow, NEXUS sat and waited for it, up to 6 or 8 seconds, before it asked another one.
- "Working on it, sir" started after 0.8 s. An answer that came just after that had to wait until the line was over.

## What changed

1. **The answer is spoken while it is being written.** `streamAnswers` is now on by default. Four things had to be right
   first, because the finished-answer path did them and this one did not:
   - A long answer is spoken up to about 260 characters, always to the end of a sentence; the full text opens in the
     sidebar (`howto::SpokenLimit`). A list of steps opens in the sidebar too.
   - The owner's name becomes "sir" in every part of the answer, not only in the first.
   - An answer may not claim that NEXUS did something on this computer (`honest_reply`, from pull request 126). Each part is
     checked with everything before it, before it is spoken. When one claims an action, the honest line is said instead
     and the answer ends. "Got it." waits for what follows, so a false promise does not begin with a yes.
   - If no free service begins to answer within 8 s, NEXUS goes straight to the Worker. It used to ask all of them a
     second time.
2. **A second service is asked when the first is slow** (`router::first_answer`): nothing after 1.2 s, then one more is
   asked, from another company if there is a key for one. The first to answer is used, the other request is dropped. Only
   one answer can ever be heard. A normal turn still costs one request. The finished-answer path does the same; work in
   the background never does.
3. **"Working on it, sir" waits 1.5 s for a plain question** (`CHAT_ACK_DELAY_MS`), so most answers come without it. Other
   commands keep 0.8 s. The orb shows "thinking" meanwhile.

Off switches in `settings.json`: `"streamAnswers": false`, `"answerBackup": false`.

## Tested

- Against stand-in services on this computer: a slow model is overtaken and nothing of it is spoken; a normal turn asks
  once; a failure moves on at once; never three at a time; a cancel ends the wait at once; the off switch works.
- The length rule, the later "Working on it, sir", all 1,425 screen tests, and the IPC, turn-end and hygiene checks.
- The honesty check on answers that arrive in parts, with the false promises from the live log.
- Thirteen deliberate breaks of the new rules; each one made a test fail.
- The whole app and its tests type-check for Windows. The full Rust tests run only on GitHub's Windows machine.

## Not run live

Nothing here has been heard in the app: no real service, voice, microphone or sidebar. In particular nobody has yet
interrupted an answer that is still being written, and Gemini's streamed answers have never been tried with a real key.
The wiring in `try_stream_answer` (the cut, the sidebar, the name, the honesty check) has no test of its own; the rules it calls do.
If the connection breaks in the middle of an answer, the answer simply ends there.

## Live check (about 5 minutes)

1. Ask ten ordinary questions. Each should start within about 2 s, and nothing should be said twice or cut off.
2. Ask for something long ("tell me the history of Rome"). It should stop after a few sentences, with all of it in the
   sidebar.
3. Say "stop" in the middle of an answer. It should be quiet at once and no sidebar should open.
4. In the log, look for `is slow, also asking`. It should be rare.
