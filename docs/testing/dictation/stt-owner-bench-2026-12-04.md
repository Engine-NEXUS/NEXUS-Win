# Speech-to-text on the owner's voice: Parakeet vs NEXUS engines (2026-12-04)

Plan 216, step H4: the first slice of the plan 214 F6 bench. The question: is Hex's model (NVIDIA Parakeet TDT 0.6B v3) as accurate as what NEXUS uses today, on the owner's own Indian-English voice, and what RAM does each need locally?

## Result

| Engine | Where | WER | WER strict | Names right | Numbers right | Latency p50 / p95 | Peak RAM (local) |
|---|---|---|---|---|---|---|---|
| **Groq whisper-large-v3** (`groq-large`) | cloud | **5.5%** | 5.5% | **21/23** | 8/10 | 314 / 526 ms | ~0 (cloud) |
| Parakeet TDT 0.6B v3 int8 (Hex's model) | CPU, local | 11.0% | 21.2% | 14/23 | **9/10** | 375 / 669 ms | **791 MB** working set (1.23 GB private) |
| Groq whisper-large-v3-turbo (`groq`, **production today**) | cloud | 11.8% | 16.1% | 17/23 | 8/10 | **271 / 354 ms** | ~0 (cloud) |
| Moonshine small_streaming (`local`, NEXUS sidecar) | CPU, local | 28.7% | 28.2% | 13/23 | 5/10 | 4232 / 5637 ms* | **542 MB** working set (524 MB private) |

29 clips, one speaker (the owner), laptop microphone array, quiet room, Indian English.

WER by category (formatting-neutral):

| Engine | Names (10) | Numbers (8) | Commands (6) | Long dictation (5) |
|---|---|---|---|---|
| groq-large | 4.5% | 6.8% | 0.0% | 6.6% |
| Parakeet | 8.0% | 6.8% | 12.5% | 16.5% |
| groq (turbo) | 9.1% | 8.5% | 37.5% | 12.1% |
| Moonshine | 21.6% | 54.2% | 50.0% | 15.4% |

\* Moonshine latency is not comparable with the others. The bench sends the whole clip after it ends, and Moonshine took about 1× real time on it. In the app, Moonshine streams while you speak, so the delay after you stop speaking is shorter there. These numbers only show its batch speed.

## Verdict (plan 213 rule)

Offer Parakeet only if **names ≥ Groq** and **RAM ≤ 900 MB**.

- Names: Parakeet 14/23 vs Groq turbo 17/23 → **fails**.
- RAM: 791 MB peak working set, with ONNX Runtime's CPU arena off and 4 threads → passes, but with little margin. The default ORT settings reached 872 MB.
- Also: Parakeet v3 has **no Hindi and no Telugu**; it covers English plus 24 European languages. The owner needs English, Hindi and Telugu, with Hindi and Telugu written in English letters.

**Recommendation: do not add Parakeet.** It is not better than what NEXUS has. It costs ~800 MB of RAM. It cannot do two of the owner's three languages.

Two other findings matter more than Parakeet:

1. **Groq whisper-large-v3 beat the production turbo model clearly on this voice**: 5.5% vs 11.8% WER and 21/23 vs 17/23 names. Turbo turned two short commands into nonsense ("Type for me" → "Dæp formi", "Pause the music" → "Bosta musical"); large made no command errors. Latency was ~45 ms higher at p50. This is the runbook row "Is Groq turbo costing accuracy?", and on this voice the answer is yes. It is worth confirming on more speakers and clips before switching, and checking Groq's price and rate limits for the large model.
2. **Moonshine is weak on this voice**: 28.7% WER, and 5/10 numbers. It returned nothing for three number sentences (e-mail, "2500 rupees", OTP) and often added a leading "Yeah". Its sidecar also used ~540 MB, more than the ~300–340 MB assumed so far.

## Method

- **Script:** [`scripts/dictation-bench/owner-script.txt`](../../../scripts/dictation-bench/owner-script.txt), 30 sentences:
  - 10 with names: Rahul, Priya, mummy, papa, Ananya, Rohit, Pune, Arijit Singh, Sneha, Vikram, Aditya, plus WhatsApp, Chrome, Spotify, Instagram and Telegram;
  - 8 with numbers, times, an e-mail and an OTP;
  - 6 commands;
  - 6 long dictation sentences.

  29 were recorded; `l06` is missing, so there are 5 long sentences.
- **Recording:** [`record_owner.py`](../../../scripts/dictation-bench/record_owner.py) reuses `scripts/voice_eval_set.py` (fields, WAV writer, validator). Enter starts and Enter stops, so each clip ends at the end of speech: 16 kHz mono PCM16, 1.4–7.2 s. Clips and the manifest are in the git-ignored `eval_set/dictation/` and are not committed.
- **Parakeet:** [`parakeet_bench.py`](../../../scripts/dictation-bench/parakeet_bench.py) uses onnx-asr 0.12.0 and onnxruntime 1.32.0 on CPU, in an isolated venv outside the repo (`A:\nexus-bench\venv`, run with `python -I`).
  - Model: `istupakov/parakeet-tdt-0.6b-v3-onnx` int8, CC-BY-4.0. Encoder 652 MB + decoder 18 MB; the encoder's SHA-256 matches Hugging Face's.
  - The model loads once, then one warm-up decode. Latency is the decode time of each whole clip, measured after the clip ends.
  - RAM comes from psutil `peak_wset` / `private` of the process.
- **NEXUS engines:** `src-tauri/examples/stt_eval.rs`, run through [`run_nexus_engines.ps1`](../../../scripts/dictation-bench/run_nexus_engines.ps1).
  - Settings: `--engine groq | groq-large | local`, `--bias neutral`, full clips (no endpoint simulation).
  - Build: contributor profile (`--features contributor`, contributor TAURI_CONFIG), `CARGO_TARGET_DIR=A:/nexus-screen-target`.
  - The Groq key is read from Credential Manager (`nexus-apikey-groq.com.nexus.assistant.contributor`) into that process only and is never printed. The harness paces requests to 20 per minute.
  - The harness could not find `server/stt_server.py` from the examples folder, so the Moonshine sidecar was started by hand with the managed `.venv` Python and the app's env (`MOONSHINE_MODEL=small_streaming`, `MOONSHINE_LANG=en`). Its RAM was sampled every 200 ms while the clips ran.
  - Groq latency is the full HTTPS round trip from this PC.
- **Scoring:** [`score_bench.py`](../../../scripts/dictation-bench/score_bench.py), the same code for every engine.
  - *WER strict* is a 1:1 port of `voice_eval.rs` `normalize_words` + `word_edits`.
  - *WER* (the headline) first applies a formatting-neutral pass to both sides, so "six thirty" = "6:30", "two thousand five hundred" = "2500", "rahul dot sharma at gmail dot com" = "rahul.sharma@gmail.com" and "p.m." = "pm". This keeps Parakeet's spelled-out numbers from being punished for formatting alone.
  - *Names right* means each name or app key term appears as a word. *Numbers right* means each number or e-mail key term appears after that formatting pass.

## Caveats

- **One speaker, 29 clips, one microphone, one quiet room.** Treat differences of a few points as noise. Only the large gaps (groq-large vs turbo, everything vs Moonshine, Parakeet vs Groq on names) are likely to hold up.
- **The reference is the script, not a transcript of what was actually said.** In a few places all four engines heard the same thing ("project commission", "birthday gifts idea", "today. I will come…" without "and"). The speaker most likely said that, so every engine loses the same few edits. That raises absolute WER but not the ranking.
- "mummy" → "Mommy" counts as a missed name, which is strict. Parakeet and turbo both wrote "Mommy"; large kept "mummy".
- The Groq runs used the neutral prompt (`--bias neutral`). Production may send a different prompt or language hint, which could change turbo's command errors.
- Parakeet turned "Close Chrome" into Cyrillic ("Клуз крум"). The multilingual model sometimes guesses the language wrong on very short clips.
- Peak RAM figures are process working sets: ORT arena off and 4 threads for Parakeet; the Python sidecar process for Moonshine. Private bytes are higher than working set for both, because reserved memory is counted even when it is not resident.
- English only. Hindi and Telugu, written in English letters, are the next bench. Parakeet is excluded from it because it has neither language.

## Parakeet RAM: why ~800 MB, and what was tried

The int8 weights alone are 670 MB and must all be resident, so ~750 MB is the floor for this model. Measured on 8 s of audio, each setting in a fresh process:

| ORT setting | Peak working set |
|---|---|
| default | 872 MB |
| CPU memory arena off | ~800–817 MB (kept) |
| arena off + 4 threads | 800 MB (kept; also the fastest run) |
| prepacking off / basic graph optimisation | no gain, slower |
| ORT-format model with initializers used in place | worse: 1.36 GB peak while loading, and one variant crashed |

Lower RAM would need a smaller model, or loading it only while dictating and accepting a 5–9 s first load.

## Reproduce

```powershell
A:\nexus-bench\venv\Scripts\python.exe -I scripts\dictation-bench\record_owner.py          # record (resumes)
A:\nexus-bench\venv\Scripts\python.exe -I scripts\dictation-bench\parakeet_bench.py --manifest eval_set\dictation\manifest.jsonl --root eval_set\dictation --model A:\nexus-bench\models\parakeet-tdt-0.6b-v3-int8 --out A:\nexus-bench\results\parakeet.jsonl
pwsh -File scripts\dictation-bench\run_nexus_engines.ps1                                   # groq, groq-large, local (start server\stt_server.py first for local)
python -I scripts\dictation-bench\score_bench.py A:\nexus-bench\results\parakeet.jsonl A:\nexus-bench\results\groq.jsonl A:\nexus-bench\results\groq-large.jsonl A:\nexus-bench\results\local.jsonl --detail
```

Raw per-clip results (with transcripts, so not committed) are in `A:\nexus-bench\results\`.
