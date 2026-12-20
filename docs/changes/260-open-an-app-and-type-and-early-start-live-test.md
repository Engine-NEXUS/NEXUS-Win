# 260: "Open X and type Y" works in two steps, and early start was tested live (2026-12-19)

Source: the live test of `docs/features/250-skydive-parity-plan.md`, stage 2 (phase P5, "act while the owner speaks",
change 252). Test copy: debug build, contributor profile, hidden desktop, recorded speech through the fake microphone
(`scripts/test-early-start-e2e.mjs`), laptop on battery.

## Result: early start did not pass

Keep `actWhileSpeaking` off (it is off by default).

| Run | Passed | What happened |
|---|---|---|
| 1 | 0 of 19 | Live words were off: another NEXUS was taken for a call (fault 5 below) |
| 2 | 6 of 19 | 0 of 10 early starts. Live words came up to 3.7 s late and were often wrong ("Open camera") |

- Nothing opened early for the 9 phrases that must not start early. This is weak evidence, because early start never fired.
- Speech engine alone: 5.5 to 6.7 s for 5 s of audio, on battery. Not measured on mains power.
- **Known, not fixed:** `server/stt_server.py` does not pass the chosen model size, so the medium model always loads.
  Fixing it makes NEXUS download the small model, so it waits for the owner's decision.

## Faults fixed

1. **"Open notepad and type hello" was read as one app name.** `early_turn::open_then` splits it, unless the whole name is
   an installed app.
2. **"Open notepad then type hello" was refused.** `orchestrator::run_open_then_type` opens the app, then types.
3. **After an early start, NEXUS would have asked for a repeat.** The misheard-action check compared the words heard with
   the sentence NEXUS itself had shortened. It now compares what was heard. The same applies to saved routines.
4. **Typing did not wait for the new window.** `type_into` types only once the opened app is verified in front, and waits
   up to 3 s for its text box. Otherwise it types nothing and says so. Text to type keeps its capitals and commas.
5. **After a rebuild, the old running NEXUS was taken for a call**, which turned off live words, the wake word and speech.
   `meeting_detect` now ignores `nexus.exe.old-<time>`.

**Test tool:** with `NEXUS_FAKE_MIC_DIR` set, the real microphone is now silenced for the whole run (`debug_mic.rs`). In
run 2 the test copy had transcribed people talking in the room.

## Checked

- Rust tests for the touched areas pass (209 passed, 1 ignored); new tests cover the split, the renamed exe and the
  silenced microphone.
- Seen in the test copy: faults 1 and 5 fixed; fault 4 refusing to type when the window was not in front.

## Not checked

- The typing itself, on a real screen (the hidden desktop has no window in front).
- Fault 3 after a real early start, and a saved routine by voice.
- The silenced microphone in a running app; a rerun on mains power.
- "open X and press enter" and "open X and write a note" still get a spoken refusal outside Ghost mode.
