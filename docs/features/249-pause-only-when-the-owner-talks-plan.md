# 249: NEXUS pauses its voice only when the owner talks to it (plan, 2026-12-15)

## The owner's rule
NEXUS pauses its own voice only when the owner is speaking to it. Merely hearing the room (a video, a call, someone
else, its own echo) must never pause or stall it. A pause is a reaction to the owner, not to the microphone.

## What happens today (live log, daily copy, 2026-12-15)
Change 248 made every onset that passes the echo canceller pause the voice for up to 12 s while a barge capture records.
In a room with a video playing:

| Line | Audio length | Took | Onsets |
|---|---|---|---|
| "You were in Claude, 2 days ago." | about 2 s | 31 s | 9 |
| "Sorry sir, was that a yes or a no?" | about 2 s | 20 s | 4 |
| "Claude Code has finished, sir." (15:50:12) | about 1.5 s | 11 s, then the owner cancelled | 2 |
| eight more replies | 3-6 s | 8-32 s | 0-3 |

Why: (1) each new onset in the same line paused it again; (2) a capture that ended with nothing (filtered "Thank you.",
a stale session) did not end the pause, the 12 s limit did; (3) nothing asks whether the voice is the owner's; (4) every
onset sends its capture to Groq, and this key allows **100 speech requests a day** (Groq's own 429 text, now logged), so
room talk during replies also uses up the budget that the wake check needs.

## Already done (in source, build pending)
- Only the first onset of a line can pause it; later onsets only turn it down (`onset_pauses(.., paused_this_line)`).
- A pause lasts at most 4 s (`PAUSE_MAX_MS`), was 12 s.

## What others do (research)
- **LiveKit Agents**: pause audio at once, but treat it as a *false interruption* if no transcript arrives within
  `false_interruption_timeout` (default 2 s, their example 1 s), then resume (`resume_false_interruption`, default on);
  `min_interruption_words` (needs STT) requires words before a real interruption. Newer versions use an adaptive
  model that tells barge-in from backchannel ("uh-huh") acoustically.
- **Pipecat**: `MinWordsInterruptionStrategy(min_words=3)`: "okay" does not interrupt, "yes that's right" does.
- **Alexa (Amazon research/patents)**: interruption is by the wake word over echo-cancelled audio; a wake word that is
  rejected lets playback continue "without pause/attenuation". Nothing pauses on mere voice activity.

## Plan
| Step | Change | Done when |
|---|---|---|
| P1 | Every way a barge capture ends (empty, filtered, stale session, STT error, classify `Resume`) calls `duck(false)` at once | a log line `[BARGE] resumed after N ms (reason)` for every pause; no pause outlives its capture |
| P2 | False-interruption timer: a pause with no words in the streaming partial after 1.0 s resumes (LiveKit pattern) | pause length p95 < 1.5 s on room speech |
| P3 | Owner words only: keep the pause only if the first partial has at least 2 words that are not in NEXUS's current line, or a stop word ("stop", "wait", "Nexus"); otherwise resume (Pipecat min-words, echo check from `directed::echo_overlap`) | "Thank you." from a video resumes within 1 s |
| P4 | Busy-room mode: after 2 onsets resumed within 60 s, onsets only duck for the next 5 minutes; the wake word "Nexus" and the call key still stop the voice | lines in a room with a video finish within audio length + 1 s |
| P5 | Owner's voice: when Voice Lock is enrolled (it is not: every turn logs `owner=unenrolled`), pause only for an owner match; offer a 30 s enrolment | with enrolment, another person talking never pauses |
| P6 | Budget: barge captures never go to Groq (local streaming partials only); the 100/day budget is kept for the wake check and real turns | no `stt-groq: sending` for `origin=barge` |
| P7 | Live check with a video playing and the owner talking: per-line `took - audio length`, `[BARGE]` outcomes, false pauses per hour | numbers written to `docs/testing/runs/` |

Order: P1, P6 and P2 first (small, remove the stall and the budget drain), then P3, P4, then P5 (needs the owner).

## Not decided
- Whether P4's busy-room mode should also hold back the wake-word check (it costs budget) or only the pause.
- The 1.0 s false-interruption timeout and 2-word minimum are starting values from the frameworks above, not measured here.

Sources: [LiveKit turn handling options](https://docs.livekit.io/reference/agents/turn-handling-options/),
[LiveKit turn tuning](https://docs.livekit.io/agents/logic/turns/tuning/),
[LiveKit adaptive interruption handling](https://docs.livekit.io/agents/logic/turns/adaptive-interruption-handling/),
[Pipecat interruption strategies](https://docs.pipecat.ai/server/utilities/interruption-strategies),
[Amazon: implicit AEC for keyword spotting](https://arxiv.org/pdf/2111.10639),
[US12361942B1](https://patents.google.com/patent/US12361942).
