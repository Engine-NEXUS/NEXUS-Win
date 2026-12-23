# 01. Speech to text

## What the owner sees

"Shut down the laptop" is written as "sit down the laptop". In general the words are often far off.

## How a command is transcribed today

`stt.rs::choose_route` builds a list and tries it in order:

1. Deepgram, only when there is a key.
2. Groq `whisper-large-v3`, only when there is a key and Groq has not refused lately.
3. The local engine (Moonshine, a Python helper on port 39217).

The wake check uses a different Groq model, `whisper-large-v3-turbo`. Groq counts its free requests per model.

## Finding 1: the fallback is far weaker, and silent

Measured on the owner's own voice on 2026-12-04
([bench](../../testing/dictation/stt-owner-bench-2026-12-04.md), 29 clips, 6 of them commands):

| Engine | All words wrong | Command words wrong | Names right |
|---|---|---|---|
| Groq large (used for commands) | 5.5 % | **0 %** | 21 of 23 |
| Groq turbo | 11.8 % | 37.5 % | 17 of 23 |
| Local Moonshine | 28.7 % | **50 %** | 13 of 23 |

Six command clips is a small sample, but the gap is large. When Groq is not used, a wrong word in every second position is
what this owner should expect. That matches the complaint.

Groq is left out in these cases:

| Case | Effect | Told to the owner? |
|---|---|---|
| Key rejected (401 or 402) | all Groq models are skipped for 30 minutes, then one try, then again | No. Log line `[REFUSED]` only |
| Daily limit reached (429) | the large model is skipped until the limit is over | No. Log line only |
| Privacy mode on | everything stays local | Yes, in Settings |
| No key | local | Yes, in Settings |

The commit message of pull request 122 records that Groq answered 401 to the owner's key since 2026-12-21. If that key was
not replaced, **every command since then has gone to the local engine**. This is the first thing to check.

Settings makes it worse. `frontend/src/settings-sidebar/keyHints.ts::groqKeyHint` returns `cloud-active` for any key that is
not empty. A rejected key looks healthy.

## Finding 2: a spent limit skips a better engine

The free limit is about 100 speech requests a day for each model. When the large model's 100 are used up,
`commands_refused` removes Groq from the list as a whole. The turbo model has its own 100 and is much better than the local
engine on all words (11.8 % against 28.7 %), but commands never try it.

Caution: turbo also serves the wake check, so commands must not eat all of its requests. On commands alone its lead is
smaller (37.5 % against 50 %, six clips), so this helps but does not replace the large model.

## Finding 3: the local engine is not the one the setting names

- `moonshineModel` defaults to `small_streaming`, chosen to save memory.
- `server/stt_server.py::_load_model` calls `get_model_for_language(LANGUAGE)` **without** the wanted size. The library then
  returns its own default, which is the **medium** model. The server loads those files and labels them "small".
- Tested with `moonshine-voice` 0.1.6 (the version the installer asks for): the path returned is `medium-streaming-en`. The
  server's combination gave the same text as the medium model, clip for clip.
- `stt_model.rs::NEEDED` already expects file sizes that fit the medium model, so the download check agrees with the files
  and not with the setting.

Effect: accuracy is not harmed. But the setting does nothing, the health page names the wrong model, and memory is higher
than planned (the owner bench saw 542 MB against an assumed 300 to 340 MB; this is a likely explanation, not measured again).

## Finding 4: agent names are not in any engine's vocabulary

36 synthetic clips (18 sentences, two Indian-English computer voices) through the local engine:

| Model | Sentences exactly right | Typical errors |
|---|---|---|
| Medium (what really runs) | 29 of 36 | Claude → **cloth**, Codex → **codecs**, power off → **power of** |
| Small (what the setting says) | 29 of 36 | the same names, plus "type for me" → "tied for me" |

Computer voices are clean and slow, so real speech will do worse. The point is the **kind** of error: "cloth" and "codecs"
return again and again, so they can be repaired by rule ([02](02-command-understanding.md)).

"Shut down the laptop" was right in all of these clips. "Sit down" could not be reproduced here; it needs the owner's voice.

## Finding 5: the cloud model gets no hint about NEXUS words

- Commands are sent to Groq with no prompt. Whisper takes up to 224 tokens of context that steer spelling.
- An earlier owner word list was switched off after a test on 2026-10-26: it made the model write one command twice
  (`stt_groq.rs`, `USE_OWNER_COMMAND_VOCABULARY = false`). That was a real problem and must not be repeated.
- An optional hint exists (`sttCommandHints`, off). It holds app names only: no agent names, no command verbs.
- Deepgram has a feature made for this ("keyterms", up to 500 tokens) and supports Indian English, Hindi and Telugu.

## What to do

| Step | Change | Why |
|---|---|---|
| S1 | Show and say once when the speech key is rejected or the daily limit is reached. Test the key when it is saved. Show the engine that heard the last command | ends the silence |
| S2 | When the large model is refused for its **limit**, try turbo before the local engine, keeping a reserve for the wake check | better than local |
| S3 | Offer Deepgram with keyterms as the second cloud engine; compare on the owner's clips before recommending it | independent limits |
| S4 | Ask Moonshine for the size the setting names; report the real one | honest setting |
| S5 | Test a short hint (agent names and a few verbs) on the owner's clips. Switch on only if it lowers errors and never doubles or invents words | names |
| S6 | Record 60 owner commands and run them after every speech change | proof |

S1 comes first: without it nobody can tell which engine is at fault.

## Rules to keep

- Never put the wake word into a hint for a command recording.
- Privacy mode never sends audio out.
- A remembered refusal may save time, but must never be the reason that nothing is heard (`groq_after_all`).
- A new local model needs the owner's approval. Parakeet was already tested and rejected (memory, no Hindi or Telugu).
