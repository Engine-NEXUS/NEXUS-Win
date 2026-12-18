# 257 — The command survives a slow wake check (plan 252, step 0), 2026-12-18

## Problem

After a wake candidate passes the speech check, the command capture is taken from the mic ring starting at the wake
word (`start_stt_capture_seeded`, change 87), so words said during the check are kept. The ring held 2.5 s. A check on
the local engine takes 2.0-2.9 s on this laptop (measured 2026-12-18, warm Moonshine, a 1.4 s "Nexus" and a 2.6 s
sentence), its wait is 2.5 s (change 256), the second opinion adds up to 0.7 s, and the hand-over to the capture adds
a little more. Anything said in the first part of that time had already left the ring when the capture started, so a
command spoken straight after "Nexus" lost its first words whenever the local engine did the check (Groq's daily cap
used up, privacy mode, no key).

## Change

- `VERIFY_RING_CAP` 40,000 -> 128,000 samples (8 s, 0.5 MB).
- New `VERIFY_CLIP_SAMPLES` (40,000 = 2.5 s) and pure `ring_tail`: every clip that is judged (the wake candidate, the
  barge-in candidate, the mic self-test) is still the newest 2.5 s, so the check hears exactly what it heard before.
- Nothing else changes: the command seed still starts at the wake word and never includes it; a rejected candidate
  still starts nothing.

Starting a real capture before the check (plan 252's first wording of step 0) was not built: it would switch off wake
detection during the check and need a cancel path. The longer ring gives the same result.

## Tests

- `a_slow_check_keeps_every_word_said_during_it`: 3.2 s of command after the wake word is all in the seed; with the
  old 2.5 s ring the start was lost.
- `the_ring_outlasts_the_slowest_check`: ring >= local wait + second opinion + 1.5 s hand-over; ring <= 10 s.
- `the_check_still_hears_only_the_last_two_and_a_half_seconds`: `ring_tail` gives the newest 2.5 s, or all of a
  shorter ring.
- `every_candidate_clip_is_the_short_one`: each of the three clip readers uses `ring_tail`.
- Each rule broken on purpose (see the session's final message).

## Not verified

Not run live. The next log check: a command said straight after "Nexus" while Groq is used up should arrive whole.
