# 252 — An on-device second check for the wake word (plan, 2026-12-18)

Status: steps 0, 1, 2 and 5 built (changes 257, 258); 3, 4, 6, 7 open. Scope set by the owner: make the check right first; recording more data and
retraining the wake model come later, once everything else is right.

## Why

The wake word has two checks. The first, the wake model, listens all the time. The second is a speech-to-text check
that asks "was that really 'Nexus'?". Today that second check runs in the cloud (Groq), with the local engine as a
fallback. Both break:

- Groq allows 100 checks a day. On 2026-12-17 it ran out at 00:46, and 11 real calls in a row were refused after that.
- The local engine is far too slow for this. Measured 2026-12-18 on this laptop, warm, with the Python Moonshine
  engine the app uses:

  | Clip | Time to answer | Heard |
  |---|---:|---|
  | "Nexus" (1.4 s) | 2.0–2.1 s | "Nexus" |
  | room talk (2.6 s) | 2.5–2.9 s | "But it is ten months and then why?" |

  It hears correctly, but slowly. The check's wait is 1.2 s for Groq and 2.5 s for the local engine (change 256), so
  most local checks time out. The engine also takes 2–3 s to load and, after the 60 s idle shutdown, about 4.5 s to
  start again.
- Side finding: the setting `moonshineModel: small_streaming` loads the **medium** model files (the only ones in the
  cache), so the setting does not do what it says.

Apple's Hey Siri also has two checks. Its second one is not speech-to-text: a bigger model on the device scores the
same clip again, and a voice check against the owner's setup recordings ("Personalized Hey Siri"). It always answers,
in a few milliseconds, with no network. This plan does the same with models NEXUS already ships. **No new model is
trained.**

## What is already on the device (measured 2026-12-18, CPU, this laptop)

| Piece | File | Load | One check |
|---|---|---:|---:|
| Speaker model (WeSpeaker ResNet34, already used by Voice Lock) | `resources/speaker/…resnet34.onnx`, 26 MB | 0.19 s | **17 ms** for 1.5 s of audio |
| Wake model sound features (openWakeWord embedding, already running all the time) | `resources/oww/embedding_model.onnx` | already loaded | 1.4 ms per window, computed anyway |
| Speech detector (Silero) | `resources/vad/silero_vad_v4.onnx` | 0.1 s | 0.4 ms |

Earlier measurement of the speaker model on wake-phrase clips (`docs/testing/runs/speaker-phrase-probe-20261122.md`):
against people saying **other words** it errs 1–6 % of the time (equal-error rate). Against a voice saying the
**same phrase** it errs 12–49 %, and it gets much worse when setup and use happen in different rooms or on different
microphones. So the voice check is strong against our actual false-wake problem (TV and room talk, which say other
words), but weak alone against someone deliberately saying "Nexus".

## The design: three answers, decided on the device

Every candidate from the wake model gets two extra on-device scores, computed in under 30 ms:

1. **Sounds like your "Nexus"** (word-shape check). During setup the owner says "Nexus" about 10 times. NEXUS keeps
   the wake model's sound features for each take (the 96-number vectors it already computes every 80 ms). A candidate
   is compared with each take by dynamic time warping, a standard way to match two recordings of the same word said
   at different speeds. The score is the distance to the nearest take. This is template matching, not training. It is
   specific to the word *and* to how this owner says it, which is what Apple's second pass checks.
2. **Sounds like you** (voice check). The same takes give a WeSpeaker voice profile. This is what Voice Lock already
   does; the code is `speaker_embed.rs` and `voice_profile.rs`.
3. **The rules already in place**: lone call with quiet before it, quiet room, the 0.90 floor, the second try
   (`fire_unchecked`, change 256).

Decision:

| Word-shape | Voice | Result |
|---|---|---|
| clearly yours | clearly yours | **wake at once**, no cloud call |
| clearly not | clearly not | **drop at once**, no cloud call, counts as room noise |
| anything else | anything else | the current speech check (Groq, then local) decides, as today |

So the cloud is asked only about the uncertain middle. Clear calls wake faster than today (no 300–1200 ms Groq
round trip) and Groq's 100-a-day cap stops being the bottleneck. If either on-device score cannot be computed (no
setup yet, model missing, clip too short), the candidate goes to today's path unchanged.

## Setup (enrollment)

The Command Hub already has a 10-take recording flow for Voice Lock ("Nexus", "Hey Nexus", "OK Nexus"), which pauses
the wake word while it records. Reuse it: keep the wake-feature sequence of each take next to the voice vector, in the
same sealed profile. One setup serves both checks. Ten takes, the same as setting up Hey Siri; this is not the larger
recording plan.

Advice from the November measurement: record the takes in two sittings (say, desk and across the room) so the voice
check does not only know one room.

Later, optional (Apple does this): add a call to the templates automatically, but **only** when that wake was
followed by a real command that ran. That way a false wake can never teach the checker. Off until the basic checker
is proven.

## How it gets switched on safely: shadow mode first

1. **Shadow.** Compute both scores on every candidate and write them to the log, with what today's path decided.
   Change nothing. One `[WAKE-CHECK]` line per candidate: score, voice score, today's decision, transcript if any.
2. **Read a day of the owner's real log.** Real calls (followed by a command) and room talk (rejected transcripts
   with words) are already labelled by today's logs. Pick the two cut-offs from that, so that no rejected room talk
   would have woken it and as many real calls as possible would have.
3. **Switch on** the "wake at once" and "drop at once" rows. Keep the shadow log line so every decision can be
   checked later.
4. **Then** the 0.90 floor and the quiet-room rule from change 256 can be relaxed for candidates the checker calls
   "yours". That is where the remaining missed calls come back.

Each step is its own change with its own tests and deliberate breaks, the same way as change 256.

## Memory and speed

- Voice check: about 17 ms. Word-shape check: about 10 comparisons of short sequences, a few milliseconds. Both
  together are far under the 80 ms between wake-model windows.
- Memory: the speaker model is already loaded when Voice Lock is on. Keeping it loaded for this costs far less than
  keeping the local speech engine warm (about 300 MB), which change 256 does only while Groq is used up.

## What this does not fix

- **Calls the wake model never notices.** On 6 December about 6–8 of 15 calls never reached the second check. Only a
  better wake model (the recording and training plan, later) fixes that.
- **Someone else saying "Nexus"** in the owner's room: the word-shape check may pass, and the voice check is weak on
  the same phrase. That case falls into the middle row and goes to today's speech check.
- **The Intel microphone going silent** (seen again 2026-12-18, 13:22): separate problem.

## Open decisions for the owner

1. **Owner-only?** With the voice check in "wake at once", other people in the house can still wake NEXUS, but only
   through the slower middle row (speech check). Making it owner-only means dropping them. Recommendation: not
   owner-only for now.
2. **Moonshine setting**: fix the setting so `small_streaming` really loads the small model (needs its files
   downloaded, about 120 MB), or leave the local engine as it is. It no longer matters for waking once this checker
   exists, but it still matters for commands spoken while Groq is used up.

## Faster checks without Groq: the methods (added 2026-12-18)

How fast Apple is: Apple publishes no single number. Its two-pass design (2017) re-checks the clip on the main
processor with the audio already in memory and no network, so the second pass costs milliseconds and the chime comes
within a fraction of a second after the word ends. Alexa and Google also check on the device first; a cloud check only
adds to that, never replaces it. NEXUS today: Groq 0.3-1.2 s, local engine 2-3 s.

| # | Method | Speed per check | Training? | Network? | Notes |
|---|---|---|---|---|---|
| 1 | Owner's own takes + voice check (the design above) | about 20 ms (measured) | no, 10 setup takes | no | strong against TV and room talk, weak against someone else saying "Nexus" |
| 2 | On-device keyword spotter that takes any keyword as text (e.g. the open-source sherpa-onnx keyword spotter, Apache-2.0) | likely tens of ms (not measured) | no, the keyword is typed | no | a few-MB model trained by its makers on many speakers; asks "does this clip contain 'Nexus'"; closest to Apple's second pass without our own training |
| 3 | Small speech engine inside NEXUS, always loaded (Moonshine tiny or Whisper tiny/base.en from Rust, not through Python) | likely 100-300 ms on 1-2 s (not measured) | no | no | word backup, and commands while Groq is used up; about 100-200 MB memory |
| 4 | Run #3 on the Intel NPU or Arc GPU | faster than CPU, unknown | no | no | harder: not every model runs on the NPU |
| 5 | Start recording at once, decide alongside | hides the check's time | no | - | the command capture starts when the wake model fires; the orb shows only when the check says yes; a "no" drops the recording silently; no lost first words |
| 6 | Streaming check (local engines stream, Groq does not) | answer ready as the word ends | no | no | pairs with #2 and #3 |
| 7 | Another cloud as last backup (Deepgram, Gemini) | 0.2-1 s | no | yes | last resort only |
| 8 | Our own second-pass model, trained like Apple's | a few ms | yes | no | best final result; belongs to the later recording and training phase |

**Chosen set** (owner, 2026-12-18): #5 first, then #1 + #2 as the on-device check, #3 as the slower check that
replaces Groq for the uncertain middle, Groq last. #8 later. #4, #6, #7 only if the measurements call for them.

Decision with #1 and #2 together:

| Word check (#2) | Your-take + voice check (#1) | Result |
|---|---|---|
| yes | yes | wake at once |
| no | no | drop at once, counts as room noise |
| disagree or no score | | #3 decides; if #3 is not available, Groq; if neither, today's unchecked rules (change 256) |

Before #2, #3 or #4 is built, each is timed on this laptop on the same two test clips used above (a lone "Nexus" and
room talk), so the plan is chosen from measured numbers, not expectations. Downloading a model (#2, #3) asks the owner
first and records its licence in `THIRD_PARTY_NOTICES.md`.

## Build order

0. **Record at once, decide alongside (#5). Built 2026-12-18, change 257.** The mic ring already records all the
   time and the wake capture already starts from the wake word's position in it (`start_stt_capture_seeded`). The
   gap was the ring's length: 2.5 s, shorter than a check on the local engine (2.0-2.9 s measured) plus the hand-over,
   so the first words of the command fell out before the capture started. The ring now keeps 8 s; the check still
   gets the newest 2.5 s (`ring_tail`, `VERIFY_CLIP_SAMPLES`). A "no" starts nothing, so there is nothing to cancel
   and no orb, sound or turn. This replaces starting a real capture early, which would have turned off wake
   detection during the check and needed a cancel path.
1. Shadow scores for #1 and the log line (no behaviour change). **Built 2026-12-19, change 258.** One finding
   changed the design: the raw wake features of every word look alike (distances 0.012-0.049 for calls and other
   words). Each window is now normalised first and the distance is divided by the takes' own spread. Even so,
   sound-alikes in the owner's voice can look like a call, so the word check never decides alone.
2. Store wake-feature takes in the Voice Lock profile; extend the setup flow. **Built, change 258** (all ten setup
   takes; the profile was not enrolled on this laptop at the time, so no takes exist yet).
3. Measure #2 and #3 on this laptop (speed, memory, what they hear on the two clips). Pick the engines.
4. Add #2 to the shadow log line; add #3 as the slower check in place of Groq for the middle row.
5. The decision table, behind a setting (`wakeLocalCheck`: off / shadow / on), default shadow. **Built, change 258.**
6. Owner runs a day; cut-offs chosen from the log; switch to on.
7. Relax the 0.90 floor and quiet-room rule (change 256) for candidates the on-device check calls "yours".
