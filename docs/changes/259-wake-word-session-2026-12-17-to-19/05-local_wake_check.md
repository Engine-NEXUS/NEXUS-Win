# `src-tauri/src/local_wake_check.rs` (new): the on-device second check

PR 3: commit "on-device check scoring" (pure functions), then "wire the on-device check in" (adds the wiring guard).

## Why it exists

Apple's "Hey Siri" re-checks a possible call on the phone itself in a few milliseconds, instead of asking a server.
NEXUS asked Groq, which has a daily cap, or a local engine that needs 2-3 s. This module answers on the laptop in
about a millisecond, using only what NEXUS already has. Nothing is trained and nothing is downloaded.

## The two questions it asks

1. **Does it sound like your "Nexus"?** Each setup take keeps the 16 × 96 window the wake model scored highest. A
   candidate's window is compared with every take.
2. **Does it sound like you?** This is the existing Voice Lock speaker score (WeSpeaker ResNet34) against the
   profile.

## Functions and constants

| Item | What it is |
| --- | --- |
| `WINDOW_FRAMES = 16`, `FRAME_DIM = 96` | the wake model's input: 16 frames of 80 ms, 96 numbers each |
| `PEAK_WINDOW_MS = 480` | how long the best recent window is kept |
| `MIN_TAKE_PROB = 0.30` | a setup take is kept only if the wake model heard a call in it |
| `MIN_TAKES = 3` | fewer takes give no word score |
| `TAKE_YES = 1.0` | word ratio at or below which the word "sounds like your Nexus" |
| `TAKE_NO = 2.5` | word ratio at or above which it "clearly does not" |
| `VOICE_YES_MARGIN = 0.10`, `VOICE_NO_MARGIN = 0.15` | how far above or below the profile's own threshold the voice must be |
| `replaces_peak(prob, peak_prob, since_ms)` | keep the new window if it scored higher, or the old peak is older than 480 ms |
| `valid_window(w)` | the right size, all numbers finite, no frame all zeros |
| `normalised(w)` | each of the 96 numbers scaled to mean 0 and spread 1 across the 16 frames |
| `take_distance(a, b)` | dynamic time warping over normalised windows, cosine distance per frame, mean along the cheapest path |
| `nearest_take(candidate, takes)` | the distance to the closest take |
| `take_spread(takes)` | for each take, the distance to its nearest other take; the largest of those |
| `word_ratio(candidate, takes)` | `nearest_take / take_spread` |
| `Mode` / `Mode::parse` | `off`, `shadow`, `on`; anything else is `shadow` |
| `Verdict` / `decide(word, voice, threshold)` | `Wake`, `Drop` or `Unsure` |
| `log_line(...)` | `[WAKE-LOCAL] mode=… prob=… takes=… word=… voice=… verdict=…` |

## The decision table

| Word ratio | Voice | Verdict |
| --- | --- | --- |
| ≤ 1.0 | ≥ threshold + 0.10 | Wake |
| ≥ 2.5 | ≤ threshold − 0.15 | Drop |
| anything else, or a missing or non-finite score | | Unsure: the speech check decides |

## How the design changed after measuring

I made 48 clips with the two Windows voices (David and Zira) at three speeds: "Nexus", "Hey Nexus", Next, Texas,
Lexus, Necklace, "Hello there" and "Play music". I ran them through the real wake model.

1. **Plain cosine distance on raw windows did not work.** Every clip landed between 0.012 and 0.049, calls and other
   words alike, and "Necklace" was the closest of all. The wake model's features share a large common part in every
   frame.
2. **Normalising each window first** (`normalised`) separated most words. With one voice's calls as the takes:
   - Zira's other words never came as close as her calls;
   - for David, 3 of 36 other words did.
3. **Fixed cut-offs could not work across voices**, so the distance is divided by the takes' own spread.
4. **With one voice's calls as the takes:**
   - other words landed at 0.64-2.4 times the spread, half of them at 2.3 or more;
   - the other voice's real calls landed at 0.96-2.10;
   - same-voice sound-alikes ("Texas" 0.64, "Necklace" 0.72) can look like a call.

   So the word never decides alone, and the drop cut-off (2.5) sits above every real call measured (2.10).

The analysis script and the numbers are in the session's scratch folder and in the research note in NEXUS-PAPERS.

## Tests (12)

1. `the_same_word_is_close_and_a_different_one_is_far`
2. `a_slower_take_of_the_same_word_still_matches`: the first sounds held longer; DTW lines them up
3. `broken_windows_give_no_score`: empty, silent, NaN, short, no takes
4. `the_word_ratio_is_measured_against_the_takes_own_spread`
5. `a_shared_part_in_every_frame_does_not_hide_the_word`: rebuilds the real problem (a large common part added to
   every frame) and checks the distance itself
6. `the_nearest_take_counts`
7. `both_checks_must_agree_for_a_clear_answer`: includes "another voice's real call at 2.10 is not dropped"
8. `the_cut_offs_are_exact_at_their_edges`
9. `the_peak_window_is_the_best_recent_chunk`
10. `the_setting_defaults_to_shadow`
11. `the_check_is_wired_in_shadow_by_default`: reads `wakeword_oww.rs` and `commands.rs`
12. `the_log_line_names_every_score`

The test sounds are made-up 96-number vectors, one per "sound" id. A word is a sequence of ids.

## Deliberate breaks: 10 of 10 caught

1. Wake on the word alone.
2. Drop on the word alone.
3. The drop cut-off at 2.0.
4. Normalising removed.
5. A spread from 2 takes.
6. A peak window that never expires.
7. Shadow mode acting.
8. Barge-in candidates scored.
9. `on` as the default.
10. Takes not stored at setup.

Break 4 survived the first run. The made-up sounds lacked the shared part, and dividing by the spread hides a
constant offset anyway. Test 5 was added; it checks the raw distance and now catches it.

## Not checked

- A real person, the real microphone, a TV.
- The voice half on real wake candidates: the profile is not enrolled on this laptop.
- The cut-offs on the owner's voice: they are starting values until a day of shadow log.
