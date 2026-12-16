# Why NEXUS misunderstands spoken commands, and the best way to fix it (2026-12-09)

Question from the owner: the laptop microphone is fine, but NEXUS's understanding of spoken commands is "entirely off". Why, and what is the best approach to make it as accurate as possible?

**Status:** steps 1a and 1b built 2026-12-09 ([change 234](../../changes/234-commands-on-whisper-large-v3-and-no-prompt.md)); the rest is proposed.

Evidence: the owner's own logs (`%APPDATA%\com.nexus.assistant\logs\nexus.log`, `nexus.old.log`, `missed_intents.jsonl`, and the contributor copies), the owner speech bench of 2026-12-04 ([stt-owner-bench](../../testing/dictation/stt-owner-bench-2026-12-04.md)), the current code, and earlier research ([06](06-how-assistants-fix-misheard-words-and-the-nexus-plan-2026-11-17.md), [command-understanding/01](../command-understanding/01-limits-and-measured-accuracy-2026-11-01.md)). Nothing was changed in the app for this note.

## 1. The answer in short

The microphone is not the main problem. The **speech model hears whole sentences, but gets the important words wrong**, and nothing after it can recover:

1. **The production speech model is the weaker one for this voice.** On the owner's Indian-English voice, Groq `whisper-large-v3-turbo` (used today) got **37.5% of command words wrong**; `whisper-large-v3` got **0%** on the same command clips (5.5% vs 11.8% over all 29 clips; names 21/23 vs 17/23). Cost: about 45 ms more.
2. **The speech model is told nothing about the owner's world.** Live commands are sent with only "Transcribe this English audio exactly as spoken." (`stt_groq.rs`, `NEUTRAL_DECODER_PROMPT`). So rare words lose to common ones: *Claude → claw / clod / cloth / law / lord*, *shut down → shit on / set down / sheddan / they have all dead on*. On silence Whisper sometimes returns the instruction itself: the log has `heard 'Transcribe this English audio.'`.
3. **After a slip, nothing fixes it.** The command parser is about 13,500 lines of exact phrase rules plus hand-written mishearing lists; the sound-alike matcher (`sound_match.rs`) exists but is only used for app names. A slipped command misses every rule and goes to chat as conversation, so the owner has to repeat it.
4. **Nothing learns from the repeat.** The log shows the miss and the immediate correct repeat ("shit on the laptop" → "shut down the laptop"), but the learner only works on "no, I said X" and on exact phrases.

## 2. What the logs show (owner's real speech)

| What was said (from the repeat that followed) | What NEXUS heard | Result |
|---|---|---|
| shut down the laptop | set down a laptop · sheddan me laptop · shit on the laptop · yeah, they have all dead on the laptop · on the laptop | missed; owner repeated |
| ask Claude to list the files in this project | ask the claw / the clod / the cloth / law / lord to… · let's ask lot of list files | missed 5 times, 2 later worked |
| Nexus, … | next says / next is | missed |
| (start) ghost mode | this ghost mode | missed |
| type for me · pause the music (bench) | "Dæp formi" · "Bosta musical" (turbo) | wrong text; large-v3 got both right |

Pattern: **the sentence shape is right, one or two key words are sound-alikes.** That is the classic failure of an open-vocabulary dictation model on short commands with rare names and an accent, and it is fixable.

Also seen: most of today's log is the wake check correctly rejecting other people's speech in the room (20+ rejections); that part works.

## 3. What the best systems do (summary of [06](06-how-assistants-fix-misheard-words-and-the-nexus-plan-2026-11-17.md) plus 2026 options)

1. **Use the best recogniser for the voice**, measured on the user's own audio. Leaderboards disagree; vendors say to test on your own recordings.
2. **Tell the recogniser the user's words**: Google phrase hints, Deepgram Nova-3 *keyterm prompting* (up to 100 terms, documented up to 90% keyword recall), Whisper's `prompt`. Bare word lists work better than instructions.
3. **Choose between sound-alikes using the known list and the sentence shape** (Siri context graphs, Home Assistant speech-to-phrase, Talon homophones).
4. **Understand by meaning, not by exact phrase**: a command catalogue and a classifier or small language model that maps any wording to it.
5. **Ask when unsure, confirm before risky actions**, and **learn from the correction**.

## 4. Recommended approach for NEXUS

Four layers. Each step is measured on the owner's own recordings before the next one starts.

### Layer 1: hear the right words
| Step | Change | Why | Cost |
|---|---|---|---|
| 1a | Command turns use **Groq `whisper-large-v3`** instead of turbo | Measured 0% vs 37.5% command WER on this voice | +~45 ms; $0.111 vs $0.04 per audio hour (Groq bills at least 10 s per request); same request limits |
| 1b | **Stop sending the instruction sentence** as the prompt | It is echoed back on silence, and instructions bias worse than word lists | none |
| 1c | **Prompt with a bare list of the owner's words**: NEXUS, Claude, Antigravity, ghost mode, shut down, the owner's top apps, contacts and repos | Measured earlier: a bare list improved names with no invented words on silence (`docs/changes/202`) | needs the A/B (`stt_eval --bias`) on the owner bench first |
| 1d | Later, for Hindi and Telugu written in English letters: benchmark **Sarvam Saaras v3** (transliterate / codemix modes) and **Deepgram Nova-3** with keyterms | Whisper with `language=en` translates instead of transliterating | separate bench (already built, not recorded) |

### Layer 2: understand even when one word slips
| Step | Change |
|---|---|
| 2a | **Sound-alike matcher for command words and names**, not only app names: reuse `sound_match.rs` for verbs ("shut down", "restart", "lock") and agent or contact names ("Claude", "Antigravity", "Mummy"), with the margin rule (accept only when the best match clearly beats the second). The earlier prototype fixed 16 of 18 real slips and changed 0 of 15 normal sentences. |
| 2b | **A command catalogue as data** (each command, its slots, example wordings, risk level) and **a structured fallback** for anything the rules miss: one fast language-model call that must pick a catalogue entry or "none", with the owner's names in the request, instead of falling to chat. |
| 2c | Slots are **checked against reality** (the app list, contacts, repos, PR numbers) so "close pr 254" can never become "close an app called pr 254". |

### Layer 3: never act wrongly, and learn
| Step | Change |
|---|---|
| 3a | **Risk-based confirmation**: when a risky command (shut down, send, merge, delete) needed a correction to be understood, read it back once ("Shut down the laptop?"). Safe commands just run. |
| 3b | **"Did you mean A or B?"** when two candidates are close; the answer is the action and the lesson. |
| 3c | **Learn from repeats**: a missed sentence followed within about 20 s by a successful command is paired with it; after two pairings (or one plus a "yes") the slip becomes a learned alias, stored by its sound so near-variants are covered too; shown on the Memory page, removable. |

### Layer 4: measure, so "accurate" is a number
| Step | Change |
|---|---|
| 4a | **Owner command bench**: about 60 commands the owner really uses, including every slip in section 2, recorded once (about 15 minutes) in the existing `scripts/dictation-bench/` format. |
| 4b | One score after every change: **commands right first time**, **wrong actions** (must be 0 for risky ones), **fell to chat**, latency. |

## 5. What "perfect" can honestly mean

No recogniser is 100% on every utterance; the best systems are "accurate" because layers 2 and 3 catch the slips. Proposed targets on the owner bench:

| Measure | Today (estimate from logs and bench) | Target |
|---|---|---|
| Command words heard right | ~62% on the command clips (turbo) | ≥ 98% |
| Commands done right the first time | low (most slips go to chat) | ≥ 95% |
| Risky command done wrongly | not measured | **0** (confirmation) |
| Same slip needing a fix twice | always | never (learned after 2) |

## 6. Order of work

1. **Record the owner command bench** (owner, ~15 minutes). Without it no step can be proven.
2. **1a + 1b** (switch to large-v3, drop the echoed instruction): small code change, biggest measured gain.
3. **1c** owner word list, measured for gain and for invented words on silence.
4. **2a + 3a** sound-alike matcher for command words with confirmation on risky ones.
5. **2b + 2c** catalogue and structured fallback.
6. **3b + 3c** ask and learn.
7. **1d** Hindi and Telugu bench and engine choice.

Steps 2 and 3 alone are expected to fix most of the slips in section 2; that is an expectation from the bench and the logs, to be confirmed by step 1's recordings.

## Sources
* Owner bench: [stt-owner-bench-2026-12-04](../../testing/dictation/stt-owner-bench-2026-12-04.md)
* [Groq pricing](https://groq.com/pricing) · [Groq rate limits](https://console.groq.com/docs/rate-limits) · [Groq ASR model guide](https://groq.com/GroqDocs/Groq%20ASR%20Model%20Guide.pdf) (v3 ~10.3% vs turbo ~12% WER, Groq's figures)
* [Deepgram keyterm prompting](https://developers.deepgram.com/docs/keyterm) · [Nova-3 multilingual keyterms](https://deepgram.com/learn/deepgram-expands-nova-3-with-10-new-languages-and-multilingual-keyterm-prompting) · [keyterm name failure report](https://github.com/orgs/deepgram/discussions/1233)
* [Sarvam speech-to-text overview (Saaras v3 modes)](https://docs.sarvam.ai/api-reference-docs/api-guides-tutorials/speech-to-text/overview.md) · [Sarvam changelog](https://docs.sarvam.ai/api/changelog)
* [AssemblyAI benchmarks (vendor)](https://www.assemblyai.com/benchmarks) · [Cekura STT benchmark](https://www.cekura.ai/blogs/best-speech-to-text-api) · [Techsy STT comparison](https://techsy.io/en/blog/best-speech-to-text-apis)
* Earlier NEXUS research: [06 misheard words](06-how-assistants-fix-misheard-words-and-the-nexus-plan-2026-11-17.md), [command understanding 01](../command-understanding/01-limits-and-measured-accuracy-2026-11-01.md), [05 microphone diagnosis](05-mic-listening-diagnosis-and-solution-2026-11-14.md)
