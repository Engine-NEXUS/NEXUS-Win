# 234 — Commands are transcribed by whisper-large-v3, and no prompt is sent (2026-12-09)

Why: [research 10](../research/voice-accuracy/10-why-commands-are-misheard-and-the-best-fix-2026-12-09.md), layer 1, steps 1a and 1b. On the owner's voice ([bench 2026-12-04](../testing/dictation/stt-owner-bench-2026-12-04.md)) turbo got 37.5% of command words wrong and large-v3 got 0%, for about 45 ms more at p50 (314 vs 271 ms) and 172 ms more at p95 (526 vs 354 ms).

## What changed

| What | Before | Now |
|---|---|---|
| Spoken commands, Telegram voice notes, dictation (`transcribe_with_groq`, `transcribe_bytes_with_groq`) | `whisper-large-v3-turbo` | `whisper-large-v3` (`stt_groq::GROQ_COMMAND_MODEL`) |
| Command turns with confidence logging or the confidence gate | turbo, through the wake check's function | large-v3, through the new `transcribe_command_with_groq_verbose` |
| Wake-word check (`transcribe_with_groq_verbose`) | turbo | **unchanged, turbo**: it only confirms "Nexus", and its confidence thresholds were tuned on turbo |
| Live captions | large-v3 | unchanged |
| `prompt` field | always sent; "Transcribe this English audio exactly as spoken." when there was no hint | **not sent** unless a caller gives a real word list; blank text and the old instruction count as no hint |
| `stt_eval --engine groq` | the production model | always turbo, so before/after comparisons keep their meaning; `--engine groq-large` is the new production model |

The old instruction text stays in the code only so the echo filter still drops it if Whisper ever writes it back.

## Costs and limits

* Groq lists $0.111 per audio hour for large-v3 against $0.04 for turbo, with at least 10 s billed per request.
* Groq's rate limits are per model. Live captions already used large-v3, so captions (at most 4 per command, 600 a day) and commands now share one allowance. Check the GroqCloud console if "rate limit" errors appear.

## How it was checked

* New test `a_command_request_uses_large_v3_and_sends_no_prompt`: a command request through a stand-in server carries `whisper-large-v3`, never turbo, never the old instruction, and no `prompt` field unless a word list is given.
* Updated tests: the model constants, the transcription contract (no prompt by default), neutral bias sends nothing, the stream module's source check.
* `cargo test --lib -- stt_groq:: stt_stream:: stt:: voice_eval::` (result in the session that made this change).

**Not checked:** the app was not rebuilt or run, and no live command was spoken. The next check is the owner command bench (research 10, step 1) and the `stt-groq: transcript … in N ms` lines in the log after a normal day.
