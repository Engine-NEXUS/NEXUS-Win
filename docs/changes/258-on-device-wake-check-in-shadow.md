# 258 — The on-device wake check, in shadow (2026-12-19)

Plan `docs/features/252-on-device-wake-checker-plan.md`, steps 1, 2 and 5. Branch `fix/uncalled-wakes`.

## Why

On 2026-12-18 the owner called NEXUS four times and it never woke. Groq's daily quota had run out. The local speech
check was slow or busy, and the room-noise rule refused every call. The owner asked why the wake word still
depends on Groq when plan 252 already describes a check that runs on the laptop.

## What was built

- **The sound the wake model judged is kept.** `WakeEngine` stores the 16 x 96 feature window of every scored chunk
  (`last_window`), plus the window of the highest-scoring chunk in the last 480 ms (`peak_window`). The fire can
  land a chunk after the peak. Each wake candidate carries that window (`WakeCandidate.features`).
- **Setup stores the takes.** `enroll_voice` runs all ten setup recordings through a wake engine built like the
  live one (`wake_takes_from_clips`) and keeps the window each scored highest. A take the model did not hear as a
  call (below 0.30) is left out. The takes are saved in the sealed voice profile (`VoiceProfile.wake_takes`,
  `#[serde(default)]`, so old profiles still load). A failure here never undoes the voice enrollment.
- **Scoring** (`local_wake_check.rs`, pure functions, about 1 ms):
  - **Word:** dynamic time warping over the two windows, with cosine distance after each window is normalised per
    number. The distance to the nearest take is divided by the takes' own spread (`word_ratio`). This needs at
    least 3 takes.
  - **Voice:** the existing Voice Lock speaker score against the profile.
- **Decision table** (`decide`):

  | Word | Voice | Result |
  | --- | --- | --- |
  | ratio ≤ 1.0 | ≥ profile threshold + 0.10 | wake at once |
  | ratio ≥ 2.5 | ≤ profile threshold − 0.15 | drop at once (counts as room noise) |
  | anything else, or a score missing | | the existing speech check decides |

- **Setting `wakeLocalCheck`:** `off`, `shadow` (default, also for an empty or unknown value) or `on`. It is in
  `NexusSettings`.
  - In `shadow`, every real candidate gets one line and nothing changes:
    `[WAKE-LOCAL] mode=shadow prob=0.912 takes=10 word=0.734 voice=0.611 verdict=wake`
  - Barge-in candidates are never scored.
  - The check runs before any speech check, so in `on` a clear answer never waits for Groq or the local engine.

## Measured (real wake model, synthetic voices, not a person)

I made 48 clips with the two Windows voices (David and Zira) at three speeds. The words were "Nexus", "Hey Nexus",
Next, Texas, Lexus, Necklace, "Hello there" and "Play music". The probe is `local_take_probe`
(`NEXUS_TAKES_DIR=... cargo test --lib local_take_probe -- --ignored --nocapture`).

- **The first design did not work.** Cosine distance on the raw windows put every clip between 0.012 and 0.049, calls
  and other words alike; "Necklace" was the closest of all. Normalising each window fixed most of it. Dividing by
  the takes' spread makes the cut-offs mean the same thing for any voice.
- **One voice's calls as the takes:**
  - Other words landed at 0.64 to 2.4 times the spread; half were at 2.3 or more.
  - The other voice's real calls landed at 0.96 to 2.10.
  - Sound-alikes in the same voice ("Texas" 0.64, "Necklace" 0.72) can look like a call.

  So the word check never decides alone, and the drop cut-off (2.5) sits above every real call measured.
- **Not measured:**
  - A real person, the real microphone, a TV.
  - The voice score's behaviour on wake candidates: the profile is not enrolled on this laptop.
  - Whether the cut-offs are right. The owner's shadow log decides that before `on`.

## Checks

- `cargo test --lib -- local_wake_check:: voice_profile:: wakeword_oww:: wake_check::`: all pass. 11 new tests:
  - scoring: same word close, different word far, slower take still matches, broken windows give no score;
  - ratio against the spread;
  - the decision table and its exact edges;
  - the peak window;
  - the setting default;
  - the log line;
  - a wiring guard.
- Deliberate breaks, 10 of 10 caught:
  - waking on the word alone;
  - dropping on the word alone;
  - the drop cut-off at 2.0;
  - removing the normalising;
  - a spread from 2 takes;
  - a peak window that never expires;
  - shadow mode acting;
  - barge-in candidates scored;
  - `on` as the default;
  - takes not stored at setup.

  The normalising break survived the first run: made-up test sounds don't share the large common part that real
  features have, and dividing by the spread hides a constant offset. The test
  `a_shared_part_in_every_frame_does_not_hide_the_word` was added and now catches it.

## What the owner does next

1. Settings → Voice Lock: record the ten takes once. Voice Lock itself can stay off: the check only needs the
   profile.
2. Use NEXUS for a day. Every call and false wake writes a `[WAKE-LOCAL]` line.
3. The cut-offs are set from that log. Then `"wakeLocalCheck": "on"`.

Plan steps 3 and 4 are still open: the keyword spotter and an in-process speech engine, to replace Groq for the
middle row. Each needs a model download, which needs the owner's approval first.
