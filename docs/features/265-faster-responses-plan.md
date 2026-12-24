# 265: Faster responses (plan, 2026-12-22)

**Status:** steps 0, 1, 2, 3, 5 and 7 are built (records `docs/changes/264-…` to `267-…` and `279-…`), none of them run live; steps 4 and 6 are a plan. Checked against `main` at `f3217ec`. It replaces PR 111 and uses the numbers in
`docs/testing/runs/` and `docs/testing/dictation/stt-owner-bench-2026-12-04.md`.

**Goal:** NEXUS starts to answer about **1.2 s** after you stop talking (about 1.5 s today), rarely takes longer than
2 s, and stops getting slower during the day.

## Where the time goes today

Cloud question, from the end of your speech to the first sound. Medians.

| Stage | Today | After this plan | How sure is "today" |
|---|---:|---:|---|
| Waiting to be sure you finished | 400 ms | 240 to 320 ms | fixed in the code |
| Speech to text (Groq large-v3) | 314 ms | 314 ms | measured on the owner's voice, outside the app |
| Understanding the sentence | 14 to 49 ms, once 440 ms | same, measured | few turns only |
| Answer and first sound | 744 ms | 704 ms | measured outside the app, 20 questions |
| **Total** | **about 1.5 s** | **1.3 to 1.4 s** | sum of the above, not one measurement |

The rest of the way to the goal has to come from steps 5 and 6, whose gains are not measured yet. A simple command skips
the answer stage: about 0.75 s before NEXUS acts today, 0.6 to 0.7 s after step 1.

The wake word adds its own check before that: median 470 ms in one log, up to 1.9 s with the second try.

**The slow cases matter more than the median.** One answer in 20 took 2.6 s, and once a provider refuses, a turn can
be seconds slower.

## What the code check found

1. **The "are you finished?" model does nothing in a normal turn.** Smart Turn is on, but at the default setting it is
   first asked after 400 ms of silence. The fixed rule stops the recording at exactly 400 ms, before the model can
   reply. It only helps after you have paused twice. (`turn_detect::policy_for`, `smart_turn_poll`,
   `should_stop_capture_with_limit`.)
2. **Groq's daily limit is per model, and NEXUS uses two.** Commands use `whisper-large-v3`, the wake check
   `whisper-large-v3-turbo`. Both share one "Groq is refusing" note, so one model's limit marks the other as well.
3. **Streamed answers help the slow cases, not the usual one.** With Edge audio streaming already on:

   | | Median | 95th percentile | Slowest of 20 |
   |---|---:|---:|---:|
   | Whole answer first (today) | 744 ms | 1,095 ms | 2,564 ms |
   | Answer streamed | 704 ms | 932 ms | 968 ms |

4. **A slow provider is waited for too long:** 6 s for a normal spoken answer and 8 s for a streamed one, before the
   next provider is asked.

5. **The end-of-turn model was fed the wrong way** (found while building step 1). Short recordings must have the filler
   silence in front; NEXUS put it behind. The model then answered "finished" to nearly everything short.

## Steps

Each step is one pull request with its own setting to switch it off.

### Step 0: measure one real turn from end to end

- Add the missing parts to the `[LAT]` line: the wake check, and the trip from Rust to the screen and back.
- Extend `scripts/summarize-latency.mjs`, which reads only `[LAT-ACT]` today, to print median and 95th percentile per
  stage for `[LAT]`.
- **Baseline:** 20 questions and 20 "open X" commands, spoken by the owner, on the current build. About 15 minutes.

Every later step repeats the same 40 sentences. Without this, no gain can be claimed.

### Step 1: stop waiting once you have clearly finished (80 to 160 ms on most turns)

- Ask Smart Turn after 160 ms of silence. The first check was measured at 129 ms (optimised build); later
  ones should be quicker but were not measured. Sound arrives in steps of 80 ms, so the stop comes at 240 or 320 ms.
- "Finished": stop at once, never before 240 ms. "Not finished": wait longer, as the setting already intends. No
  answer: stop at 400 ms, as today.
- Keep "when to ask" and "when it may stop" as two separate values in `TurnPolicy`; today they are one.
- **Risk:** cutting people off. The existing three-second hold for unfinished sentences stays as a safety net.
- **Pass:** the waiting stage drops to 320 ms or less at the median, and `stt_eval --simulate-endpoint` shows no more
  sentences cut off than today.

This is the largest certain gain, needs no network and costs nothing.

### Step 2: remember who refused

Step 3 of [plan 264](264-stability-first-plan.md), corrected to keep the note **per model**. It removes a wasted round trip from every
turn once a limit is reached.

**Pass:** no request goes to a refusing model until its time is up, and a refused wake check no longer affects
commands.

### Step 3: shorten the slow cases

- Turn on streamed answers after a live check.
- Ask a second provider when the first has produced nothing after about 1.2 s; the first to answer is used, the other
  is cancelled. Screen analysis already works this way. Only slow turns cost an extra request.
- Drop the filler line ("Working on it, sir") as soon as answer text arrives. Today it plays after 800 ms, and the
  answer then waits up to 1.1 s for it to finish.
- **Pass:** 95th percentile to the first sound at most 2.0 s, nothing repeated or cut, and "stop" still works at once.

### Step 4: decide the wake word on the laptop

Step 4 of plan 264. A clear call then wakes NEXUS without the 0.5 s cloud check. It needs the ten recordings and a day
of normal use.

**Pass:** 95th percentile from the call to listening at most 300 ms for clear calls, with no more false wakes than
before.

### Step 5: remove small waits around speech

- Keep the audio output open between lines; today it is opened for each one. Earlier estimate: 30 to 120 ms.
- `speak()` in the frontend asks Rust two questions before it sends the text. Send the text at once and check in Rust.
- Speech waits for the screen to confirm that the caption is ready, for up to 6 s. Measure it and lower the limit.
- **Pass:** 50 ms or more saved at the median in step 0's numbers. If not, the change is not kept.
- **Built differently** (`docs/changes/267-…`): the speaker is opened early instead of kept open, and the 6 s limit stays.

### Step 6: skip the trip through the screen

Today Rust hears the sentence, sends it to the web page, and the page sends it back to Rust. Let Rust start the turn
itself and only inform the page.

**Do this only if step 0 shows more than 50 ms there.** It touches the most sensitive part of the app: corrections,
follow-up questions and Ghost mode all pass through the page today.

### Step 7: faster desktop actions

Replace fixed waits in the WhatsApp, app-launch and browser steps with "continue as soon as it is ready"; today's
wait stays as the maximum. Expected: 1 to 3 s per workflow.

**Built for WhatsApp and app launch** (`docs/changes/279-…`): at most about 0.8 s. The browser waits are not on a spoken path or
cannot be checked.

## Order

0, 1, 2, 3 can all be built without the owner; each needs a short live check. Step 4 waits for the recordings. Steps 5
and 6 depend on what step 0 shows. Step 7 is independent.

## Not in this plan

- **Starting a command while you are still speaking:** 0 of 10 in the live test of 2026-12-19.
- **Sending the audio early, before the silence is over:** saves about 80 ms more after step 1, but wastes one of the
  100 daily requests whenever you go on talking. Worth another look with a paid Groq plan.
- **A cloud speech-to-speech model:** published times to first audio are 0.6 to 1.2 s, and it sends all speech to the cloud.

## Decision for the owner

A paid Groq plan would remove the daily limits. That costs money, so it is not assumed anywhere here.
