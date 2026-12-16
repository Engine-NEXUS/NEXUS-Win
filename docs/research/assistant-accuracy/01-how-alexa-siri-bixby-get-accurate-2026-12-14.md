# How Alexa, Siri and Bixby wake so accurately and understand the command

**Date:** 2026-12-14. **Asked by:** owner. **Scope:** public research papers, vendor developer docs and press coverage; no new code.
**Related NEXUS research:** `research/nexus-papers/research/wakeword/hey-siri-reverse-engineering-rea-2026-11-06.md`,
`research/nexus-papers/research/wakeword/siri-voice-enrollment-and-speaker-training-re-2026-11-26.md`, `docs/wake-word/`.

## The short answer

None of the three relies on one clever model. Each runs a **chain of cheap-to-expensive checks**, and each check is
allowed to say "no":

1. A tiny always-on detector that is tuned to *never miss* the name (it fires often).
2. A bigger second model on the same audio that rescores the candidate.
3. A check that it is **your voice** (speaker recognition from enrollment).
4. A check that the audio is **not a TV, ad or other media** (fingerprints, microphone timing).
5. A check, after the whole sentence is heard, that the speech was **meant for the assistant** (device-directed speech).
6. For the command itself: speech recognition **biased toward your own names** (contacts, apps, songs), then
   understanding that uses **your history**, then **learning from your rephrasing** when it got something wrong.

Their accuracy comes from stacking these steps and from millions of users' data to tune each threshold. A small
project can copy the structure, but not the data volume.

## 1. Waking: how they avoid false wakes

### Siri: two passes plus speaker recognition
- Apple's "Hey Siri" detector is **two-pass**. A small network runs all the time on a low-power chip. On iPhone, the first
  detector was 5 layers × 32 units, and the checker was 5 layers × 192 units. When the first pass fires, a larger
  network **rescores the same audio** ([Apple, Hey Siri](https://machinelearning.apple.com/research/hey-siri)).
- There is also a **second, lower threshold**. A score that lands between the two thresholds counts as a "maybe". If
  the user repeats the phrase straight after, it is accepted more easily (same source).
- **Personalized Hey Siri.** At setup you say five phrases that begin with "Hey Siri". A speaker network maps each wake
  into a "speaker space" and compares it with your profile. Apple counts a stranger who gets through as an
  "imposter accept", separately from ordinary false accepts
  ([Apple, Personalized Hey Siri](https://machinelearning.apple.com/research/personalized-hey-siri)).
- **False-trigger mitigation after the sentence.** Once the whole utterance is heard, Apple runs another model that
  decides whether it was really addressed to Siri:
  - **Lattices:** a graph network over the recognizer's word lattice removes about **87% of false triggers while keeping
    99% of real ones** ([Apple, voice trigger](https://machinelearning.apple.com/research/voice-trigger)).
  - **Smaller models:** distilled on-device versions also exist
    ([arXiv 2010.10591](https://arxiv.org/pdf/2010.10591), [arXiv 2110.04656](https://arxiv.org/pdf/2110.04656.pdf),
    [arXiv 2203.15975](https://arxiv.org/pdf/2203.15975)).

### Alexa: device first, cloud verifies, media filtered
- **Cloud wake verification.** The Echo's local detector does the first detection. The cloud then re-checks the wake
  word on the uploaded audio and sends `StopCapture` if it was false. Amazon names soundalikes such as "Alex",
  "election" and "Alexis" as the targets
  ([Amazon developer docs](https://developer.amazon.com/docs/alexa-voice-service/enable-cloud-based-wake-word-verification.html)).
- **Acoustic fingerprinting for TV and ads.** Known ads that say "Alexa" are fingerprinted, and devices check a small
  local cache of those fingerprints. Audio that matches requests from **several other homes at the same moment** is
  flagged as a media event. Amazon says this stops 80–90% of devices from answering TV mentions
  ([VentureBeat](https://venturebeat.com/ai/why-alexa-usually-wont-respond-when-someone-says-alexa-on-tv),
  [TechCrunch](https://techcrunch.com/2019/01/31/heres-why-amazons-super-bowl-ad-wont-trigger-alexa/)).
  - Independent researchers found these protections **reduce accidental triggers but do not eliminate them**
    ([arXiv 2008.00508](https://ar5iv.arxiv.org/html/2008.00508)).
- **Microphone array timing** tells a speaker box (the TV) from a person in the room
  ([Popular Science](https://www.popsci.com/why-amazon-alexa-can-ignore-television/)).

### Bixby: enrollment, sensitivity, personalization
- **Wake phrase:** the user picks "Hi, Bixby" or "Bixby".
- **Voice training:** the user teaches Bixby their voice, with a Low/Medium/High wake sensitivity and an "improve voice
  recognition accuracy" option that records more samples
  ([Samsung support](https://www.samsung.com/us/support/answer/ANS10001415/)).
- **Personalized sound enhancement:** Samsung reuses the "Hi, Bixby" enrollment clips as a voice profile that
  **removes other speakers' voices** before recognition
  ([Samsung Research](https://research.samsung.com/blog/Personalized-Sound-Enhancement-A-Journey-From-Idea-To-Deployment-Into-The-Hands-Of-Millions-Of-Samsung-Users)).
- Samsung publishes less than Apple or Amazon. No Bixby wake-word accuracy figures were found.

## 2. Understanding: how they get the command right

| Technique | What it does | Who / evidence |
|---|---|---|
| Wake word anchors the speaker | The way you said the name tells the recognizer whose voice to follow in the rest of the sentence. | Amazon: "Alexa, play a song" uses "Alexa" to focus on the foreground speaker ([Amazon Science](https://www.amazon.science/blog/on-device-speech-processing-makes-alexa-faster-lower-bandwidth), [Interspeech post](https://www.amazon.science/blog/alexas-new-speech-recognition-abilities-showcased-at-interspeech)) |
| Personal-name biasing | Contacts, apps, playlists and library names are injected into recognition, with extra spellings generated from pronunciation. | Apple ([arXiv 2310.09988](https://arxiv.org/pdf/2310.09988v1.pdf), [class LM](https://machinelearning.apple.com/research/class-lm-and-word-mapping)); phonetic retrieval cut named-entity errors by up to 73.6% relative ([arXiv 2409.15353](https://arxiv.org/html/2409.15353v1)) |
| Second-pass rescoring | A larger model re-ranks the top hypotheses for entity-heavy requests. | Apple server rescoring: 23–35% fewer word errors ([Apple](https://machinelearning.apple.com/research/server-side-rescoring)); Alexa per-user BERT rescoring ([arXiv 2307.06832](https://arxiv.org/pdf/2307.06832v1.pdf)) |
| Context in the recognizer | The language model is mixed with the current dialog and the device's state. | Alexa: 6.4% WER and 7.2% entity-error reduction ([arXiv 1812.10757](https://arxiv.org/pdf/1812.10757)) |
| Smart endpointing | The model learns when the sentence has ended, using two passes so a mid-sentence pause does not cut you off. | Amazon ([end-pointing](https://www.amazon.science/blog/alexa-scientists-address-challenges-of-end-pointing), [new ASR](https://www.amazon.science/blog/alexa-unveils-new-speech-recognition-text-to-speech-technologies)) |
| Personal entity resolution | "Play my workout list" is resolved against *your* indexes first. | Alexa ([EMNLP 2023](https://aclanthology.org/2023.emnlp-industry.9.pdf)) |
| Learning from rephrasing | When a user says it again differently right after a failure, the pair becomes a rewrite rule ("play hellow" → "play Hello"), with no labels needed. | Alexa self-learning: defects cut by over 30%, win/loss 11.8 in A/B tests ([arXiv 1911.02557](https://ar5iv.arxiv.org/html/1911.02557)); search-based rewriting ([Amazon](https://cdn.amazon.science/4a/a0/067e11f941f8af93ba2544428e1f/search-based-self-learning-query-rewrite-system-in-conversational-ai.pdf)) |

## 3. Where NEXUS stands (from the code and the owner's logs, 2026-12-12)

| Step | Big assistants | NEXUS today |
|---|---|---|
| 1. Always-on detector | Tuned to never miss | openWakeWord stage 1. Ordinary speech scores **0.75–0.88** and fires the "high-confidence single-frame trigger" (`wakeword_oww.rs` ~L1243): "Can't say", "Okay, sure.", "But I may accept it." |
| 2. Second model on the same audio | Larger acoustic network, on device | **Missing.** The second check is a cloud transcript (Groq Whisper) that looks for the word "nexus" (`verify_candidate`). |
| 3. Speaker check | Enrolled profile on every wake | Built, but **switched off** (`speakerVerification = false` in settings). |
| 4. Media / TV filter | Fingerprints, mic timing | Partly: AEC3 and Silero only while NEXUS itself speaks; nothing for TV or YouTube. |
| 5. Directed-speech check | Whole-sentence model | Partly: "Smart" verify mode (`wake_check`) and the hot-mic gate. |
| 6a. Personal-name biasing | Contacts, apps, songs | **Partly:** `vocabulary.rs` sends a bare word list, but only on the media path (`media_player.rs`). The wake verifier deliberately sends no prompt (a prompt flipped false clips to "Nexus"). |
| 6b. Learning from rephrasing | Automatic rewrites | Not present. `missed_intents.jsonl` exists, but no rephrase pairs are learned. |

**Real wakes also get rejected:** at 12:49:19 the owner said "Hey Nexus" and Whisper heard "Hey, Nixon", so the wake was
dropped and the owner had to repeat it. A transcript-only second check both lets soundalikes through and rejects
mispronunciations.

## 4. What to copy, in order of value for effort

1. **Turn on Voice Lock (speaker check) on the owner laptop.**
   - The code exists, and it is the Siri step that kills most "other person talking" wakes.
   - Measure first: imposter accepts on YouTube or TV audio versus owner misses.
2. **Add a real second acoustic pass before the cloud transcript.**
   - Rescore the 1–2 s candidate with a bigger local keyword model, trained on NEXUS clips plus the logged false clips
     ("Can't say", "Okay, sure", ...).
   - Use those false clips as **hard negatives**. Keep Whisper only for the uncertain middle band.
3. **Two thresholds with a "repeat counts" rule (Apple).**
   - A near-miss followed by a second try within about 4 s wakes on the second try, even if that try is a little weaker.
   - This fixes the "Hey Nixon" type of miss without lowering the bar for everything.
4. **Retrain stage 1 on the owner's log.**
   - Every `wake SUPPRESSED` clip is a free hard negative, and every confirmed wake is a positive.
   - The diagnostics already save the audio (`stt_diagnostics::save_capture`). This is Alexa's main loop: real traffic
     feeds training.
5. **Use the wake word to lock onto the speaker for the command (Alexa).**
   - Feed the owner embedding from the wake segment into the capture, then drop or down-weight other voices.
   - Samsung's version of this is personalized sound enhancement.
6. **Send the personal vocabulary to all command transcription, not just media.**
   - Then add an Apple-style phonetic lookup after recognition, matching an entity span against contacts, apps and
     songs by sound.
   - `vocabulary::closest_known` is a start.
7. **Rephrase learning (Alexa self-learning).**
   - When a command fails and the owner says it again within about 10 s and that works, store the pair (first text →
     working text).
   - Apply it on the next exact or near match. The data is local only.
8. **Media filter.** When the PC itself is playing audio (YouTube, Spotify), compare the mic with the system output
   (loopback AEC, the same idea as fingerprinting). Drop wake candidates that are mostly the PC's own sound.

## 5. What not to copy

- **Fleet-wide signals**, such as "same audio in many homes = an ad", need millions of devices.
- **Dedicated low-power wake chips** need hardware NEXUS does not have.
- **Decoder prompting the wake verifier with "Nexus".** Already tested here (2026-09-18): it turned 2 of 4 false clips
  into "Nexus".

## 6. Wake hit rate in numbers (added 2026-12-14)

**No vendor publishes Siri, Alexa or Bixby's real miss rate.** The best public reference points:

| System | Wakes when the name is said | Source |
|---|---|---|
| Commercial wake engine (Porcupine, 6 words including "alexa", at 10 dB noise, 1 false wake per 10 h) | **97.3%** | [Picovoice benchmark](https://picovoice.ai/docs/benchmark/wake-word/) (vendor-run) |
| Alexa device certification (example in Amazon's own slides) | **90%** (FRR 10%) | [ETSI workshop, AVS certification](https://docbox.etsi.org/Workshop/2022/11STQWORKSHOP/SESSION01/SURFACEINK_BEROL.pdf) |
| Understanding the question after waking (2019 test, 800 questions) | Alexa 99.9%, Siri 99.8%, Google 100% | [Loup Ventures via VentureBeat](https://venturebeat.com/ai/google-assistant-tops-2019-digital-assistance-iq-test-but-every-ai-posts-gains/) |
| Bixby | not published | — |

**NEXUS:**

| Measurement | Wakes when "Nexus" is said |
|---|---|
| Lab, 60 owner clips (2026-09-19), stage 1 alone at 0.45 | **93%** (56/60) |
| Lab, same clips, full chain with the speech check | **43%** (26/60): 28 of 34 misses were the transcript mishearing |
| Lab, loud/shouted voice | 61% (11/18) |
| Earlier owner set (not tied to one model version) | 88% (120/137) |
| Live log 2026-12-11/12 | 1 real attempt, missed once ("Hey, Nixon"), woke on the retry: too few to give a rate |

**Live test, 2026-12-14 18:21 IST, current build (built 18:04), quiet room, owner normal voice, 20 × "Hey Nexus",
cancelled with the Copilot key.** Counted with `scripts/wake-live-count.mjs 2026-12-14T12:48:20 20`.

| Result | Count |
|---|---|
| **Woke** | **12 / 20 = 60%** (9 transcripts confirmed, 1 smart check "alone, name misheard", 1 woke after an STT timeout, 1 near-word "here next") |
| Speech check misheard ("Hey Nixon!") | 1 |
| Speech check timed out (Groq > 1200 ms) and dropped | 2 (3 of 15 checks timed out in total) |
| Stage 1 scored 0.9+ but no candidate was raised (within ~2 s of the previous attempt: in-flight or refractory) | 2 (12:51:43, 12:52:16) |
| Not heard by stage 1, or merged with another attempt | about 3 |

What this shows: stage 1 heard about 85% of the attempts. The losses come from the chain after it: STT timeouts,
mishearing, and quick retries being thrown away. Apple does the opposite: a quick second try counts more, not less.

**Live false wakes:** 4 of the 5 wakes accepted on 2026-12-11/12 were false: "Next thing", "next next" (twice) and
"in excess". The stage-1 model raised 270 candidates in about 1.5 days, and the speech check rejected 258.

## Caveats

- Figures are each vendor's own numbers, on their own test sets. They do not transfer directly to NEXUS.
- Some links are press coverage of vendor blog posts, not the posts themselves.
- Bixby details are thin: Samsung publishes little.
- Not verified here: how current production systems differ from these papers. Since 2025, Alexa+ and Apple Intelligence
  put an LLM after recognition.
