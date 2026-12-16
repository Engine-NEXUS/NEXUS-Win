# Live re-test checklist (2026-12-06)

Goal: move every "tests only" feature to live evidence, then re-rank. After each batch, say "done" and the
assistant reads the log and records the result with `node scripts/feature-ratings.mjs set ...`.
Daily copy build `e2b3d51e67361fdd` (includes the interruption changes).

## Batch 1: voice basics (about 5 min)
| # | Say / do | Passes if | Feature |
|---|----------|-----------|---------|
| 1 | "Nexus, explain how a rainbow forms in four sentences", then 2 s in: "Nexus, stop" | Speech stops within about 1.5 s | Orb UI, Wake word, Endpointing |
| 2 | Say "Nexus" 10 times, a few seconds apart | At least 9 wake | Wake word |
| 3 | Play a video / TV for 2 min, say nothing | No wake | Wake word, Directed-speech gate |
| 4 | "Nexus, open notepad", then "Nexus, close notepad" | Opens, then closes without asking | Open / close apps |
| 5 | Hold the Copilot key, speak a sentence, release | Words appear in the box | Dictation, Captions |

## Batch 2: memory and reminders
| # | Say / do | Passes if | Feature |
|---|----------|-----------|---------|
| 6 | "Nexus, remember that my locker number is 42" then "what is my locker number" | Says 42 | Memory core |
| 7 | "Nexus, forget my locker number" | Confirms, later question fails | Memory, forget |
| 8 | "Nexus, remind me in two minutes to stretch" | Speaks the reminder on time | Proactive speech |
| 9 | "Where did I leave off" | Spoken or sidebar summary | Boot briefing, resume points |

## Batch 3: PC control
| # | Say / do | Passes if | Feature |
|---|----------|-----------|---------|
| 10 | "Nexus, ghost mode", then "open notepad", then "exit ghost mode" | Each step runs, Esc cancels | Ghost mode |
| 11 | "Nexus, hand mode", palm-fist-palm-fist, move hand, pinch | Cursor follows, click works | Hand mode |
| 12 | "Nexus, analyse my screen" | Spoken overview, pointers in step | Screen analysis |
| 13 | "Nexus, play music" / "next song" / "pause" | Player obeys | Music control |
| 14 | "Nexus, tidy up my windows" | Windows tile | Window tiling |
| 15 | "Nexus, directions to <place>" | Spoken distance and time | Maps |

## Batch 4: files (safe test folder only)
| # | Say / do | Passes if | Feature |
|---|----------|-----------|---------|
| 16 | Make `Downloads\nexus-test` with 3 .txt files. "delete the text files in nexus-test" | Reads back, asks yes | Action Kernel |
| 17 | "yes", then "undo that" | Files go to .nexus-trash, then return | Action Kernel |

## Batch 5: needs setup (say if you want these)
Google calendar and mail (connect an account), WhatsApp (bridge is offline), GitHub by voice (token),
agent hooks and watch-then-power-off (a real Claude Code run), speaker check (needs enrolment),
installer (clean machine).

## Not testable by voice
Cloud STT/TTS speed, CI gates, keep-awake, Worker: already live-rated.
