# 256 — Uncalled wakes: a floor for unchecked calls, a stricter quiet room, the Copilot key's double press

Date: 2026-12-17. Owner report: "NEXUS is waking up uncalled."

## What the logs showed

Daily copy logs of 2026-12-17 (`nexus.old.log` 04:25-11:43, `nexus.log` 12:40-18:25):

- The stage-1 wake model raised 196 candidates in the morning on room and TV speech ("Alexa on the TV",
  "What is this?", "I'm going to put it in the water."), many at 0.7-0.94. The speech check rejected all of them.
- One real false wake, 12:54:08: stage-1 0.869, the speech check timed out after 1200 ms, and the rule
  "the call stands alone in a quiet room" fired it. The room counted as quiet only because the last two suppressions
  (12:41, 12:45) were older than three minutes; at 12:41 the check had heard the TV ("Evening time is expensive").
- The Copilot key: every "CALLING agent" was followed 0.4-0.76 s later by "CANCELING calling agent" with nothing
  said (log lines 957/980, 1001/1020, 3026/3058). One press counted twice.

Opus 5.5 reviewed the code and corrected two of my first claims: the quiet-room check never used the microphone
level, and the Copilot presses were real presses, not a phantom key.

## Changes

1. **Floor for unchecked calls** (`wakeword_oww::fire_unchecked`). A lone call whose speech check failed or timed out
   now also needs stage-1 >= 0.90 (`VERIFY_FAIL_OPEN_PROB_FLOOR`). Below it the call is suppressed and a near miss is
   noted, so saying "Nexus" again within the repeat window still wakes (the `repeat` branch). Evidence: false unchecked
   wakes scored 0.869 (today) and 0.69-0.84 (2026-12-15); real calls lost to timeouts scored 0.80 and 0.92 (2026-12-14).
   So 0.92 still wakes and 0.80 needs a second "Nexus".
2. **Quiet room needs evidence** (`heard_room_speech`, `room_not_quiet`, `note_room_speech`). A rejected transcript
   with at least two words proves someone (or a TV) is talking; for 15 minutes after one
   (`ROOM_SPEECH_WINDOW_SECS = 900`) the room is not quiet and no call fires unchecked. Fillers ("hmm", "You.") and
   timeouts do not count, so the retry after a near miss keeps working. The old rule (two suppressions in 180 s) stays.
3. **Copilot double press** (`hotkey::ignore_cancel_after_call`, `LAST_CALL`, `CANCEL_AFTER_CALL_MS = 800`). A cancel
   from the call key within 800 ms of its own call, while NEXUS is only capturing (not speaking, no request) and no
   speech was captured, is ignored and logged as "the same press counted twice". The key stays on by default.

4. **Smart mode's no-check path** (`wake_check::fire_without_asking`, owner asked 2026-12-18). With `wakeVerifyMode =
   smart` and no fast speech engine (privacy mode or no Groq key), a lone call woke NEXUS at 0.68 with no words checked.
   It now needs the same as change 1: stage-1 >= 0.90 (`SURE_WITHOUT_CHECK_PROB`, kept equal to
   `VERIFY_FAIL_OPEN_PROB_FLOOR` by a test) and a quiet room (`!room_is_noisy()`). Below that it is not dropped: it goes
   on to the slow local check, which falls back to the floored rule if it times out. The owner's settings have
   `wakeVerifyMode` empty (not Smart), so this path did not cause the 12:54 wake; it was the same hole on the other path.
   Not changed: the Smart `overrule` rule (the check heard words that sound like "Nexus" at >= 0.72), because it has
   heard words to judge.

## Tests (each fix alone, then the log replayed)

- `fix1_lone_unchecked_call_needs_the_floor`: 0.68-0.899 never fire unchecked, 0.90+ do.
- `quiet_room_words_count_as_room_speech_fillers_do_not`, `quiet_room_needs_no_recent_room_speech`: words vs fillers,
  window edges, the old rule kept, a near miss alone stays quiet.
- `replay_2026_12_17_timeline_never_wakes_at_12_54`: the three rejected transcripts before 12:54 with their real ages;
  the old rule called the room quiet (the bug), the new rule does not, and the floor alone also stops 0.869.
- `replay_a_real_call_in_a_silent_room_still_wakes`: 0.92 wakes; 0.80 needs and gets its second try.
- `a_cancel_right_after_its_own_call_with_no_speech_is_the_same_press`: 440 ms ignored, 800 ms boundary, speech heard
  means a real cancel.
- Wiring needle: `note_room_speech(&text);` must stay in `verify_candidate`.
- `without_a_fast_engine_a_lone_call_wakes_and_talk_does_not` (Smart path): 0.92 quiet wakes, 0.70 and 0.869 do not,
  a noisy room never, the 0.90 boundary, NaN; `the_unchecked_floor_is_the_same_on_both_paths`; wiring needle for
  `fire_without_asking(shape, prob, engine_is_fast, !room_is_noisy())`.
- Mutation checks: see the run record in the final message of the session (each fix removed on purpose must fail a test).

## Follow-up 2026-12-18: real calls refused while the cloud check was used up

**What the log showed (2026-12-17 00:45-00:51 IST, 19:15-19:21 UTC).** The owner said "Nexus" about 11 times; every
candidate scored 0.69-0.88 and none woke. At 19:16:00 Groq refused ("requests per day (RPD): Limit 100, Used 100"). From
then on every check ran on the local engine, which was cold (started 19:16:01, ready 19:16:05, killed after 60 s idle at
19:17:03, started again at 19:17:11), so every check timed out at 1200 ms. Each timeout was counted as a suppression,
two suppressions made the room "full of speech", and a room full of speech refuses everything, the "say it again" rule
included. The owner's own calls kept the room "noisy" for the whole run. Warm local checks on 2026-12-17 13:28-13:35
answered in 0.04-1.0 s.

**This morning (2026-12-18 10:29 IST)** is a different fault: every microphone delivered pure silence from startup ("ALL
devices produced silence"), the Intel driver problem; only the Copilot key woke NEXUS.

**Changes.**

- A. A call nobody heard counts as room noise only when its shape says so (speech running into it). A lone call that
  timed out is not room noise (`unheard_counts_as_room_noise`). Rejected transcripts with words still count (change 2).
- B. While Groq's cap is used up, a second lone call inside the 6 s repeat window fires (`fire_unchecked`, "no speech
  check today, said again right after a near miss"). One lone call still needs 0.90; a room full of speech still
  never fires; a repeat inside running speech still waits.
- C. While Groq refuses, the check counts as using the local engine: a cold engine is started at once and the call is
  decided by the unchecked rules instead of waiting 1.2 s for nothing; a warm engine gets 2.5 s
  (`verify_timeout_ms`, `VERIFY_TIMEOUT_LOCAL_MS`; Groq keeps 1.2 s). The local engine is no longer killed after 60 s
  idle while Groq refuses (`lazy_stt::idle_kill_due`, about 300 MB stays in memory until Groq answers again).

**Tests.** `fix_a_an_unheard_lone_call_is_not_room_noise`, `fix_b_second_lone_call_fires_without_the_cloud_check`,
`fix_c_the_local_engine_gets_a_longer_wait`, `the_local_engine_stays_warm_while_the_cloud_check_is_used_up`, and
`replay_2026_12_17_night_the_owner_gets_through`: the 10 candidates with their real times and scores; the old rules wake
0 times, the new rules wake twice (19:15:57, the second call 3 s after the first, and 19:17:24, 6 s after 19:17:18).
Four wiring needles pin the new calls inside `verify_candidate`. Each change was broken on purpose (see the session's
final message for the run).

**Accepted risk.** A single lone call below 0.90 still needs a second "Nexus" while Groq is used up and the local engine
cannot answer. A TV that says one lone word twice within 6 s in an otherwise quiet room could wake NEXUS while the cloud
check is used up.

## Not done / not verified

- **Not run live.** Needs a rebuild of the daily copy; nothing was heard in the app.
- The Copilot guard's conditions in `dispatch_pressed` (capturing, not speaking, no request) are not unit-tested, only
  the pure timing rule.
- Raw F23 down/up logging (to see whether the hardware sends two presses) was not added.
- Risk accepted: a real call at 0.68-0.90 whose check times out needs a second "Nexus"; within 15 minutes of TV
  speech an unchecked call never fires (the hotkey still works, and a normal transcript still confirms "Nexus").
- Next log check: count "stands alone" fires, "second try" fires and "same press counted twice" lines.
