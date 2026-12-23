# 264: The end-of-turn model works, and every stage of a turn is timed (2026-12-22)

Steps 0 and 1 of [plan 265](../features/265-faster-responses-plan.md).

## What was wrong

NEXUS has a small model (Smart Turn v3.2) that listens for whether you have finished your sentence. It had no useful
effect on a normal turn, for two reasons:

1. **Asked too late.** It was first asked after 400 ms of silence, the moment the fixed rule stops the recording anyway.
2. **Fed the wrong way.** Audio shorter than 8 s has to be filled up with silence **in front** (the model's own README
   and `audio_utils.py`). NEXUS put it behind. The prototype note of 2026-10-04 had seen that this makes the model say
   "finished" to anything, but took it for the official way.

## What changed

- `turn_detect::log_mel` puts the silence in front and normalises over the whole window, like the reference.
- `TurnPolicy` has separate values: ask after 160 ms; stop from 240 ms if the model is at least 70 % sure you finished;
  hold the recording open, up to 1.2 s, if it is less than 50 % sure. In between, the 400 ms rule decides.
- Ghost mode is left alone: it already stops after 240 ms and is never held open. After a pause, its longer limit can
  now end sooner or be held.
- `[LAT]` and `[LAT-ACT]` lines have a new stage `hop` (text to the screen and back). Each wake prints
  `[LAT-WAKE] checked|direct | total ..ms`.
- `node scripts/summarize-latency.mjs <log>` now reads all three kinds of line and prints median, p90 and p95.

To switch it off: `"smartTurn": false` in `settings.json`, then restart. That brings back the fixed 400 ms rule.

## Measured

On the model publisher's test set (`pipecat-ai/smart-turn-data-v3.2-test`, CC BY 4.0, first of ten files): 538 real
English recordings and 132 synthetic Hindi ones. Reference Python code, silence added after the last sound.

| Real English | Before | After |
|---|---:|---:|
| Wait after a finished sentence, median | 400 ms | 240 ms (320 ms if the model answers too late for the next step) |
| The same, mean | 400 ms | 269 ms (346 ms) |
| Finished sentences that wait 1.2 s | 0 % | 1.4 % |
| Recording ended by a 0.6 s pause in mid-sentence | 100 % | 15 % |
| Recording ended by a 0.3 s pause in mid-sentence | 0 % | 5 % |

Synthetic Hindi: the same 240 ms, and 19 % instead of 100 % ended by a 0.6 s pause. "Before" does not count the later
three-second hold for sentences whose words are clearly incomplete; that hold still exists.

The Rust code gave the same verdict as the reference on 99 of 100 of these recordings (largest difference 0.04).
One answer took 33 ms at the median on the Linux build machine; the owner's laptop is not measured.

## Not run live

- No real microphone, no owner's voice, no Windows laptop. The recordings are other people's voices.
- Room noise, television and very short commands ("stop") were not tested.
- The `hop` and `[LAT-WAKE]` numbers have never been read from a real log.

## Live check for the owner (about 15 minutes)

1. Say 20 questions and 20 "open ..." commands as usual, then
   `node scripts/summarize-latency.mjs <log file>`.
2. Say five sentences with a pause of about half a second in the middle ("remind me to call ... my brother at five").
   They should arrive whole.
