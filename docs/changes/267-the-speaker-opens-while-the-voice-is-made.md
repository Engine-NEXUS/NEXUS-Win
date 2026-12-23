# 267: the speaker opens while the voice is being made

2026-12-23. Step 5 of the speed plan (`docs/features/265-faster-responses-plan.md`).

## What was wrong

For every line NEXUS did these one after the other: get the first audio from the voice service, open the speaker, tell
the screen to get the caption ready, wait for its answer, play. The last three only began once the audio was there, so
audio that was ready had to wait. Before that, the screen loaded all settings, only to send one of them (the voice) back
to Rust, which had already read it.

## What changed

1. **The speaker and the caption are made ready first**, while the voice is still being made. The voice usually takes
   longer (first Edge audio: median 189 ms, `docs/changes/203-…`), so they should cost nothing. The screen shows no text
   until the voice is heard, as before. Setting `speechAhead`, on by default; `false` brings the old order back.
2. **A ready-made line** ("Ok sir.") opens the speaker and gets the caption ready at the same time instead of in turn.
   This has no switch.
3. **`speak()` no longer loads the settings.** It still asks whether a meeting is on, because it must know that before it
   shows the orb.
4. **A new log line** says what a line of speech lost: `[LAT-OUT] early | output 42ms | stage 61ms | held 3ms`. `held` is
   how long finished audio waited. `scripts/summarize-latency.mjs` prints the medians.

The code that plays the pieces of a line in order moved to `voice_queue.rs`, where it can be tested without a sound card.

## Different from the plan

- **The speaker is not kept open between lines.** Opening it early hides the same time and cannot leave the voice on the
  old device when headphones are plugged in between two lines.
- **The 6 s limit for the screen stays.** When it runs out, NEXUS says nothing at all, so a lower limit could only lose
  lines. The wait itself is now in the log.

## Tested

- The player: pieces that arrive late or with a gap, a line that never gets a voice, a stop before the first sound.
- The wait for the screen: no sound before it answers, asked only once per line, ended by a stop.
- The screen: it answers without a caption, shows no text early, and still notices a voice that never comes.
- All 1,427 frontend tests, the IPC, turn-end, hygiene and docs checks. The app and its tests type-check for Windows.
- Eight deliberate breaks of the new rules were each noticed by a test.

## Not run live

**The saving is not measured.** The plan's estimate for opening the speaker is 30 to 120 ms; the caption's answer takes at
least one or two frames. Nothing was heard: no speaker, no voice, no real screen. Opening the speaker, the volume and
the paused music have no test of their own.

## Live check: keep it or not

The plan keeps this change only if it saves 50 ms or more at the median.

1. Ask 20 questions as usual. Set `"speechAhead": false` in `settings.json` and ask them again. Then set it back.
2. `node scripts/summarize-latency.mjs <log>`. Compare the median `held` of "voice start (early)" and "(after)". The
   difference is the saving.
3. Listen: the first word is whole, music pauses and comes back, the volume returns, and "stop" works at once.
