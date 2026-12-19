# `src-tauri/src/wakeword_oww.rs`: the wake decision

This is the file that changed most: about 630 lines added. All three PRs touch it. The sections below follow the
order of the work.

---

## Part 1: the unchecked-call rules (PR 1)

### What was wrong

When the speech check cannot answer (a Groq timeout, an error, or the local engine too slow), `fail_open` asks
`fire_unchecked(UncheckedCall)` whether to wake anyway.

- **On 2026-12-17 NEXUS woke on its own.** A lone room sound in a "quiet" room fired at scores in the 0.80s.
  "Quiet" only meant "fewer than 2 suppressed candidates in 180 s", so talk that had just been heard did not count.
- **Once Groq refused (429), the opposite happened.** Real calls were refused, for three reasons:
  - every unheard call was counted as room noise (`note_suppressed`), which made the room "noisy";
  - the local engine got the same 1.2 s as Groq, but needs 2.0-2.9 s;
  - a second "Nexus" right after a near miss was not treated as a sign of a real call.

### What changed

**Room speech:**
- `ROOM_SPEECH_WINDOW_SECS = 900` and `ROOM_SPEECH_MIN_WORDS = 2`.
- `heard_room_speech(transcript)`: true when a speech check heard 2 or more real words (fillers like "um" don't count).
- `note_room_speech(transcript)` records when; `ROOM_SPEECH_AT` keeps the times.
- `room_not_quiet(suppression_ages, speech_ages)`: the room is not quiet if there were 2 suppressions in 180 s, or
  any room speech in the last 15 minutes. `room_is_noisy()` uses it.

**The floor:**
- `fire_unchecked` now needs `c.prob >= VERIFY_FAIL_OPEN_PROB_FLOOR` (0.90) for a lone call in a quiet room. Before,
  any score at the threshold was enough.
- The Smart-mode path now passes `!room_is_noisy()` to `wake_check::fire_without_asking` (see
  [02-wake_check.md](02-wake_check.md)).

**Fix A, an unheard call is not room noise:**
- `unheard_counts_as_room_noise(stands_alone) = !stands_alone`.
- In `fail_open`, a call that stands alone and went unheard no longer calls `note_suppressed`. A refused real call
  had been making the next real call look like noise.

**Fix B, a repeat while Groq is used up:**
- In the "speech check used up" branch of `fire_unchecked`, a new arm:
  `(c.repeat && c.alone_in_quiet).then_some("no speech check today, said again right after a near miss")`.
- Saying "Nexus" twice within the 6 s repeat window now wakes, which is what people do when ignored.

**Fix C, the local engine's wait:**
- `VERIFY_TIMEOUT_LOCAL_MS = 2500`; `verify_timeout_ms(uses_local_engine)` returns 2500 for the local engine and
  1200 for Groq.
- `local_path` is now `stt_uses_local_path(app) || cloud_stt_limited()`: while Groq refuses, the check goes straight
  to the local engine instead of trying Groq and timing out.
- `ensure_stt_running()` is also called on a SkipSuppress, so the engine is warm for the next call.

### Tests, PR 1 part (module `unchecked_call_tests`)

- `the_unchecked_floor_is_the_same_on_both_paths`;
- `the_2026_12_17_room_sound_does_not_wake`;
- `fix1_lone_unchecked_call_needs_the_floor`;
- `quiet_room_words_count_as_room_speech_fillers_do_not`;
- `quiet_room_needs_no_recent_room_speech`;
- `replay_2026_12_17_timeline_never_wakes_at_12_54`: replays the night's events in order;
- `replay_a_real_call_in_a_silent_room_still_wakes`;
- `fix_a_an_unheard_lone_call_is_not_room_noise`;
- `fix_b_second_lone_call_fires_without_the_cloud_check`;
- `fix_c_the_local_engine_gets_a_longer_wait`;
- `replay_2026_12_17_night_the_owner_gets_through`.

Deliberate breaks for A, B, C and the floor: all caught.

---

## Part 2: the 8 s recording buffer (PR 2, plan 252 step 0)

### What was wrong

`VERIFY_RING` is the always-on microphone buffer. It doubles as the source of the command recording: after a wake,
`start_stt_capture_seeded` starts the command from the wake word's position in the buffer. The buffer held 2.5 s
(`VERIFY_RING_CAP = 40000` samples).

A check on the local engine takes 2.0-2.9 s, plus the hand-over. So by the time the wake was decided, the first
words of the command had already fallen out of the buffer.

### What changed

- `VERIFY_RING_CAP = 16_000 * 8`: the buffer keeps 8 s.
- `VERIFY_CLIP_SAMPLES = 40000`: the speech check still gets only the newest 2.5 s.
- `ring_tail(ring, n)` returns the newest `n` samples. The wake candidate, the barge-in candidate and the mic
  self-test all use `ring_tail(..., VERIFY_CLIP_SAMPLES)`.

A "no" from the check starts nothing, so there is nothing to cancel and no orb flash. I chose this over starting a
real capture early, which would have switched off wake detection during the check and needed a cancel path.

### Tests, PR 2 part 1

- `the_check_still_hears_only_the_last_two_and_a_half_seconds`;
- `the_ring_outlasts_the_slowest_check`;
- `a_slow_check_keeps_every_word_said_during_it`: simulates a 2.9 s check and checks that every chunk said during it
  is still in the buffer;
- `every_candidate_clip_is_the_short_one`: a guard that every clip uses the short tail.

That guard first could never pass: its search text also matched a line in a test. So 3 of the first 5 "caught"
breaks for step 0 were invalid. I fixed the search text (`"super::VERIFY_CLIP_SAMPLES),"`, with the comma) and reran
all 5: all caught.

---

## Part 3: Groq refusing in the middle of a check (PR 2)

### What was wrong

The check picked its wait (1.2 s for Groq, 2.5 s local) once, at the start. If Groq started refusing in the middle,
the check still gave up after 1.2 s, although the local engine could have answered.

### What changed

The single `tokio::time::timeout` became a `tokio::select!` loop that looks every `CHECK_POLL_MS = 50` ms:

1. `refused_mid_check = !local_path && cloud_stt_limited()`.
2. On the first refusal it asks once whether the local engine is up (`lazy_stt::is_stt_responsive()`).
3. `check_wait_step(elapsed, started_local, refused_mid_check, local_ready) -> CheckWait` is pure:
   - **`LocalCold`:** Groq refused and the local engine is cold. Give up now with
     `fail_open("Groq refused during the check and the local STT engine is cold")`; the unchecked rules decide.
   - **`TimedOut(ms)`:** past the deadline. The deadline is the local one if the check started local or Groq refused.
   - **`Keep`:** keep waiting.
4. Failures are `CheckGaveUp::{TimedOut(u64), LocalCold}`.

### Tests, PR 2 part 2

- `fix_d_a_groq_check_keeps_its_short_wait`;
- `fix_d_a_refusal_moves_the_wait_to_the_warm_local_engine`;
- `fix_d_a_cold_local_engine_is_not_waited_for`;
- wiring needles added to `the_verifier_uses_the_smart_rules_only_in_smart_mode_and_never_for_barge_in`.

Three deliberate breaks, all caught:
- a refusal keeps the Groq wait;
- a cold engine is waited for;
- the refusal is never seen.

---

## Part 4: the on-device check's hooks (PR 3, plan 252 steps 1, 2, 5)

### What changed

**Engine fields:**
- `last_window`: the 16 × 96 feature window of the last scored chunk.
- `peak_window`, `peak_prob`, `peak_at_ms`: the window of the best chunk in the last 480 ms. They are updated through
  `local_wake_check::replaces_peak`, because a fire can land a chunk after the peak.
- All of them are reset in `reset_for_replay`.
- The window is read from the classifier's input tensor with
  `to_plain_array_view::<f32>()` → `to_slice()` → `to_vec()`. `Tensor::as_slice` and `to_array_view` do not exist on
  this tract version.

**The candidate:**
- `WakeCandidate.features: Vec<f32>`: the peak window, or the last one if there is no peak.
- It is empty for barge-in candidates, self-sends and the sustained-speech path.
- `verify_candidate` takes a fifth argument, `features`.

**Setup helpers:**
- `wake_takes_from_clips(resource_dir, clips)` uses `take_engine` (built like the live engine) and `best_window`
  (0.5 s of silence before the clip, 0.25 s after; never fires; keeps the highest-scoring window).
- Takes below `MIN_TAKE_PROB` (0.30) or with an unusable window are dropped.
- The mock-wake build returns an empty list.

**Scoring:**
- `local_scores(app, audio, features) -> (word, voice, threshold, takes)`.
- It loads the sealed voice profile, computes `local_wake_check::word_ratio` against `wake_takes`, and the
  speaker score (shared WeSpeaker model, `voice_profile::verify_speaker`, non-finite scores dropped).

**The decision in `verify_candidate`**, before any speech check and only for candidates at or above
`STAGE1_EVIDENCE_FLOOR`:
- read `wakeLocalCheck`, decide, and log one `[WAKE-LOCAL]` line;
- only in `on` mode: a "wake" fires at once, a "drop" counts as room noise (`note_suppressed`) and returns;
- "unsure" carries on as before.

**Probe:** an ignored test module `local_take_probe` runs a folder of WAVs through the real model and prints each
clip's score and word ratio (`NEXUS_TAKES_DIR`, optional `NEXUS_TAKES_DUMP` writes the windows as JSON).

### Tests, PR 3 part

The pure logic is tested in `local_wake_check.rs` (see [05-local_wake_check.md](05-local_wake_check.md)). The wiring
guard there reads this file and fails if any of these goes away:
- the mode read;
- the `Off` and evidence-floor gate;
- the `On`-only gate;
- the log line;
- the check running before `if audio.len() < 8000`.

## Not checked

- None of part 4 has run on a real call by the owner: the profile has no takes yet.
- Parts 1-3 ran on the owner's laptop on 2026-12-18. Fewer uncalled wakes, but on 2026-12-18 17:38-17:45 IST four
  calls were still refused in a "noisy" room while Groq was used up. That is why part 4 exists.
