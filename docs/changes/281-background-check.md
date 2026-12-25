# 281: Background check, phase 0 of plan 267

2026-12-25. A small program the owner runs once. It answers what Spotify and WhatsApp allow while they are behind another
window, before phases 2 and 3 are built. How to run it, and what it does and does not record:
[README](../../src-tauri/dev_tools/background_check/README.md).

It is separate from NEXUS (`src-tauri/dev_tools/background_check/`, own `Cargo.toml`), builds in about a minute, and does not
touch the daily copy. GitHub builds it, runs its self-test on real Windows, and keeps the finished program for 30 days
(workflow "Background check tool").

## What GitHub's Windows machine showed

A page in Edge stood in for the chat app, behind a full-size Notepad. Measured there, not in WhatsApp or Spotify:

| Question | Answer |
|---|---|
| Page opened by a link and covered at once: can it be read? | No, not in 10 s (30 s in two earlier runs) |
| The same with a 4-pixel strip of the window showing at the screen edge, on top of the others | Yes, after 0.3 s: 24 of 24 runs. The strip must be taken out of the topmost windows and put back once; without that 14 of 24 |
| The user's full-size window comes over the strip again (one click does it) | The page stops updating again, so the strip stays on top: with that, Send was confirmed every time the text was found, without it 2 of 5 |
| Press Send without the mouse or the keyboard | Works; the text left the box after 0.2 s |
| Page that was visible once, then covered or minimised | Its controls stay readable |
| Fill the box directly through accessibility | Do not use. The box shows the text, but the page did not notice it: Send sent nothing, and in an earlier run the text that was there before |
| Does the keyboard leave the user's window? | Yes: about 0.1 s for the link, and for direct filling and pressing until it is given back |

So a link that carries the text, a strip, and named buttons is the way to try first. "The box shows the text" proves nothing when
NEXUS put it there itself.

## Tested

- 6 unit tests of the decisions: which box, which Send button, is it the owner's own chat (the chat list never counts), what may
  stand in the report.
- The self-test on GitHub's Windows machine, and the owner's way through the questions with neither app installed.

## Not tested

- WhatsApp and Spotify themselves. That is what the owner's run is for.
- More than one screen, and a WhatsApp set to another language: then the header or button is not recognised and nothing is sent.
