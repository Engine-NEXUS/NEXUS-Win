# 213 — Universal local dictation, learning from Hex (plan, 2026-12-04, revision 2)

**Status:** plan only. No NEXUS source changed. Builds on 206 (Ghostwriter voice typing: G1 and G5 built, G2 to G4
and G6 to G8 open) and 208 (dictation formatting: stage 0 built, stages 1 to 4 open).

**Revision 2.** The first draft was fitted to the owner's laptop (31 GB, Arc GPU) and to Hex's 731 MB model.
NEXUS is a universal open-source assistant, so this revision targets any machine from 8 GB / 4 cores / no GPU upward,
low RAM, and hands-free dictation as well as push-to-talk. An independent review (Opus 5.5, 2026-12-04) found four
facts that change the design, checked against the source before use:

1. Hex does not use the published `transcribe-cpp` crate: `Cargo.toml` patches it to its own fork
   (`anomalyco/transcribe.cpp` rev `762cd9f`). Parakeet's vocabulary biasing exists only in that fork **[hex]**.
2. Hex's Windows and Linux builds need an AVX2 CPU (x86-64-v3) and refuse to start below it
   (`src/transcription/cpu_floor.rs`, issue #592) **[hex]**. That is not acceptable as a universal default.
3. Hex's "~0.2 GB RAM" for its English model was measured with the weights on a GPU ("~0.7 GB GPU · ~0.2 GB RAM,
   Radeon 8060S, Vulkan", `model_details.rs`) **[hex]**. On a CPU-only laptop the working set is about the file size
   (~0.8–1 GB) **[assumed]**.
4. NEXUS already links ONNX Runtime (`ort = "=2.0.0-rc.12"`) for Silero VAD, Smart Turn and Kokoro, and tract-onnx for
   the wake word and NLU **[nexus: Cargo.toml]**. A ggml engine would be a third ML runtime with a C++/CMake/Vulkan
   build on three operating systems.

**Marks:** **[hex]** read in Hex (`github.com/anomalyco/hex`, commit `e49c9d8`, MIT, © Christopher Langton);
**[nexus]** read in NEXUS; **[assumed]** an estimate, to be replaced by P0 measurements.

## 0. What NEXUS lacks compared with Hex (checked in both codebases, 2026-12-04)

✅ have · 🟡 partly · ❌ missing. "Phase" is where this plan closes the gap (§5).

### Recognition

| Hex feature **[hex]** | NEXUS today **[nexus]** | | Phase |
|---|---|---|---|
| Speech model runs in the app, on the device | Only as an offline fallback, in a Python sidecar (Moonshine, `lazy_stt.rs`); Groq cloud is primary | 🟡 | P2 |
| Text appears while you hold the key; release decodes only the last 1–2 s | Nothing is decoded until release (captions are a separate cloud stream, off by default, not used by typing) | ❌ | P5 (push-to-talk), P3 (hands-free chip) |
| Long dictations pre-decoded at pauses | One request at the end | ❌ | P5 |
| Model picker, verified download, "add your own model file" | No picker for dictation; Moonshine size only | ❌ | P2 (picker + download); own file later |
| 25+ languages, spoken language detected | Fixed to English (`STT_LANGUAGE = "en"`) | ❌ | decision 8 (§8) |
| Frees model memory when idle | Sidecar killed after idle | 🟡 | P2 |

### Getting the words right

| Hex | NEXUS | | Phase |
|---|---|---|---|
| Vocabulary with "sounds like" spellings | `dictionary.json`, exact replacements, edited by hand | 🟡 | P1 |
| Vocabulary given to the speech model | Not given (Groq gets no names) | ❌ | P1 (Groq prompt); in-model bias later |
| Numbers, money, times, units, e-mails, links written properly (ITN) | Numbers before units and clock times only | 🟡 | P1 |
| English casing pass (sentence starts, "i", stray capitals) | Sentence capitals and "I" | 🟡 | P1 |
| Learns a name when you correct it | No | ❌ | later, opt-in |
| Names visible on screen used for one dictation | No | ❌ | later, opt-in |
| Optional AI rewrite of the dictation | No | ❌ | later (206 G6, with the meaning guard) |
| Rewrite selected text by voice | No | ❌ | later (206 G7) |

### Putting the text in

| Hex | NEXUS | | Phase |
|---|---|---|---|
| Clipboard restored after paste, all formats, never over a newer copy (generation guard) | Text only is saved and restored; an image or file on the clipboard is lost | 🟡 | P4 |
| Slower key pacing for remote desktop and VMs | No | ❌ | P4 |
| Paste shortcut for terminals | Terminals are treated as one-line targets only | 🟡 | P4 |
| **Paste last dictation** (Ctrl+Alt+V) | No | ❌ | P4 |
| Searchable **History** (7 days) | No | ❌ | P4 (opt-in) |
| Returns to the window the capture started in | Refuses when the window changed | 🟡 | P4 |
| "Copy only" / keep the dictation on the clipboard | No | ❌ | P4 option |

### Keys and control

| Hex | NEXUS | | Phase |
|---|---|---|---|
| Hold to talk | Hold Ctrl+Space | ✅ | — |
| Tap to start/stop, double-tap to lock | No | ❌ | P6 |
| Escape cancels a recording | No (typing ignores Escape) | ❌ | P6 |
| Keyboard-hook watchdog (re-arms when Windows drops the hook) | Low-level hook in `hotkey.rs`, no watchdog | ❌ | P6 |
| Second shortcut, mouse button, share the key with other apps | No | ❌ | later |
| Stop phrase | "done", "stop typing" | ✅ | — |

### Audio

| Hex | NEXUS | | Phase |
|---|---|---|---|
| WASAPI fallback for drivers that refuse streams (written for Intel Smart Sound) | cpal + silence-recovery thread + driver restarts; the Smart Sound bug is still open | ❌ | P1b |
| One recovering mic stream with backoff | Restart loop | 🟡 | P1b |
| Choose the microphone, avoid a Bluetooth mic | No setting | ❌ | P1b |
| Voice filter (noise suppression) on dictation audio | Noise suppression only inside the barge-in echo canceller | ❌ | P1b (measure in P0) |
| Lower or pause other audio while dictating | Pauses media only while NEXUS speaks (change 227) | 🟡 | P3 |
| Start/stop sounds | Wake sound only | 🟡 | P6 |
| HUD with live text and level | Ghostwriter chip, no live text | 🟡 | P3 / P5 |
| Dictation stats (words per minute) | No | ❌ | later |
| Transcribe an audio file, local API, CLI | No | ❌ | later |

### Where NEXUS is already ahead (keep it)

- **Hands-free dictation by voice** ("type for me", sentence after sentence, "Nexus, send"). Hex has nothing like it.
- **Voice editing** while dictating: "scratch that", "no, wait", "new line" (with the rules from 208).
- **Safety refusals**: protected, password and elevated targets, and NEXUS's own windows, each with a spoken reason.
- **Voice Lock** (the owner's voice only).
- **Cloud and local** behind one switch (Groq when the user has a key).

## 1. Decisions

| # | Decision | Why |
|---|---|---|
| 1 | **One runtime: `ort`.** All local speech models run in process on the ONNX Runtime NEXUS already ships, in a new `asr_local.rs`. | No new native dependency, no CPU floor, one shared thread pool |
| 2 | **Default local engine everywhere: Moonshine streaming (int8) in Rust**, replacing the Python sidecar for dictation. | Smallest RAM, streams natively, no Python start-up; today's sidecar is ~340 MB (`lazy_stt.rs` note) **[nexus]** |
| 3 | **Upgrade engine: Parakeet TDT 0.6B int8 ONNX**, offered on capable machines, downloaded on request (never bundled). | Best open English accuracy class; needs ~650–900 MB **[assumed]** |
| 4 | **Hex's ggml engine only as an optional build feature later** (`local-asr-ggml`), if P0 shows GPU Parakeet clearly beats ort with DirectML/CoreML. | Avoids AVX2 floor, fork upkeep and Vulkan SDK for everyone |
| 5 | **Groq stays primary when the user has a key and privacy mode is off**; it is the accuracy reference. Local is the default without a key, offline, or in privacy mode. | Free-first and local-first both hold |
| 6 | **Names do not depend on the engine**: a "sounds like" vocabulary corrects any engine's output and is Groq's prompt. In-model biasing is a later bonus. | Moonshine has no bias hook; Parakeet's is fork-only |
| 7 | **The clip is authoritative** (Hex's rule): the full audio of each segment is kept; a failed or empty decode on voiced audio is re-decoded by the next engine (Groq if allowed). | A dictation is never lost |
| 8 | **Hands-free is half-duplex**: while a hands-free session is open NEXUS does not speak; it uses the chip and short earcons. | Removes most echo problems by design |

## 2. Device tiers (detected when the model loads, not at install)

| Tier | Detected by | Local engine | Budget while dictating **[target]** |
|---|---|---|---|
| **S** | < 12 GB RAM, or < 4 physical cores, or no AVX2, or battery saver | Moonshine streaming int8 | ASR ≤ 250 MB private; NEXUS total ≤ 600 MB |
| **M** | ≥ 12 GB, ≥ 4 cores, AVX2 or Apple Silicon | Moonshine by default; Parakeet int8 offered | Parakeet ≤ 900 MB |
| **G** | Apple Silicon ≥ 16 GB (CoreML), or a DirectML GPU that passes a warm-up decode | Parakeet, encoder on GPU, decoder on CPU | ≤ 300 MB RAM + VRAM |

- Inputs: total and **available** RAM (refuse the big model when available memory is under twice its size),
  `is_x86_feature_detected!`, physical cores, battery state. A GPU is used only after a warm-up decode passes.
- The user can always override in Settings → Audio → Dictation engine.

**Memory hygiene**

- One `ort` environment with a **global thread pool** shared by Silero, Smart Turn, Kokoro and ASR; intra-op threads
  ≤ min(physical cores − 1, 4).
- ASR sessions with the CPU memory arena and memory pattern off, so memory shrinks after long decodes; int8 weights;
  ORT-format models loaded without a second copy if rc.12 supports it **[to verify]**.
- Lazy: load on "type for me" or the first hold (start loading at the wake, not at the end of speech); stay loaded for
  the whole hands-free session; unload 90 s after it ends, or at once on a low-memory signal.
- ASR thread at below-normal priority (Hex `background_priority.rs` idea).

## 3. Hands-free design

**Audio path.** The one existing capture thread (`wakeword_oww.rs`). AEC3 (`sonora`, already used by `barge_gate.rs`)
runs only while any NEXUS audio plays. Then Silero VAD with the existing 0.5 / 0.35 hysteresis (`vad.rs`). A 300 ms
pre-roll and a 200 ms tail pad keep the first and last words (206 M7).

**Endpointing** (tuned in P0; today's rule is 720 ms silence, 30 s cap, 30 s idle stop **[nexus]**):

| Event | Rule |
|---|---|
| Speech start | ≥ 160 ms voiced (Hex `speech_detector.rs`), so a click is ignored but "ok" is not |
| Soft pause 450–600 ms | tiers M/G: pre-decode what was said so far (Hex `pause_chunks.rs` idea) |
| Sentence end | 720 ms by default; between 600 and 1,200 ms ask Smart Turn (already wired) whether the thought is finished; setting "I pause a lot" = 1.2 s |
| Long sentence | cut at 20 s, at the quietest 80 ms within the last 2 s (not a hard cut) |

**Partials.** Tiers M/G: growing text in the chip only, re-decoded about every second (or from Moonshine's streaming
state). **Partials are never typed**: typing and then retracting text in someone's app is worse than 300 ms of delay.
Tier S: a level meter instead.

**Commit.** A segment is typed when it closes, after: vocabulary → ITN → casing → the dictation filter
(`stt::evaluate_dictation`, 206 §3.3).

**Commands vs text.** A segment is a command only when all hold:

1. the **whole** segment is the command (≤ 4 words, ≤ 2.5 s) and it follows a pause ≥ 400 ms;
2. it matches a small fixed grammar: "done" / "stop typing", "scratch that", "new line" / "new paragraph",
   "Nexus, send";
3. anything irreversible (send) needs the address, detected **acoustically**: openWakeWord keeps running during
   dictation and the segment is split at a wake hit (speech-to-text often writes "Nexus" as "Lexus" or "next us"
   **[assumed]**).

Text that merely contains these words is typed ("the work is done by friday", already tested in `dictation.rs`
**[nexus]**).

**Echo.** Half-duplex (decision 8). Errors are queued and spoken when the session ends; the VAD is muted ~150 ms after
each earcon; AEC3 is the backstop for media and any forced speech; a segment whose words overlap the text NEXUS just
spoke is dropped (the barge-in echo check idea). Change 227 already pauses media while NEXUS speaks; P3 adds the
option to pause or lower media while a dictation session is open.

**CPU.** While silent only Silero runs; AEC only while audio plays; ASR only on closed segments plus throttled
partials. Target: ≤ 3 % of one core while silent, bursts ≤ 1 s per sentence on tier S **[target]**.

## 4. What to take from Hex

**Take** (as pure ports with their tests, credited in `THIRD_PARTY_NOTICES.md`):

- the clip-authoritative fallback and pause-chunk pre-decoding;
- the vocabulary model ("sounds like" + post-decode correction);
- ITN (numbers, money, times, units, e-mails, links) and the English casing pass;
- the clipboard generation guard, paste pacing, settle window;
- the WASAPI capture fallback for Intel Smart Sound, the recovering stream;
- the keyboard hook watchdog;
- the 160 ms minimum-speech rule, below-normal ASR priority;
- pinned model downloads with revision, size and SHA-256 (`artifacts.rs` pattern).

**Do not take:** the transcribe.cpp fork as default, the 731 MB default model, the Rune UI, Meetings, Annotate, the
OpenCode rewrite, Hex's MCP/API. **Opt-in only:** words on screen, learning from corrections, History.

## 5. Phases

| Phase | Work | Done when |
|---|---|---|
| **P0 Measure** (2–3 d) | Bench harness (`scripts/dictation-bench/`). Corpus from **≥ 4 speakers including Indian English**, with names, numbers, e-mails, Hinglish names; recorded with consent, never committed. Engines: Groq, Moonshine (sidecar and ort-in-Rust), Parakeet int8 on ort, transcribe.cpp Q8 (CPU and Vulkan, as the ceiling). Measure word error rate, names right, end of speech → text p50/p95, **private bytes and working set**, CPU over a 30-min open-mic soak. On **3 machines**: the owner's, an 8 GB 4-core Windows laptop, an 8 GB Apple Silicon Mac (Linux if possible). | One table per tier that picks each tier's engine |
| **P1 Text, engine-independent** (3 d) | Vocabulary + "sounds like" (also Groq's prompt; migrates `dictionary.json`), ITN, casing. | 208 clear cases ≥ 110 of 124, table A never regresses; corpus names improve on **Groq** before any local engine exists |
| **P1b Mic** (2 d, parallel) | WASAPI fallback, recovering stream | 2-hour soak on the Smart Sound laptop: no silent mic |
| **P2 Local engine in process** (4 d) | `asr_local.rs` with Moonshine on ort; tier detection; lazy load / idle unload; model download with SHA-256; the Python sidecar leaves the dictation path; new setting `dictationEngine` (auto / local / cloud) | Wi-Fi off types on tier S with ASR ≤ 250 MB private; end of a 5 s sentence → text p50 ≤ 350 ms **[target]** |
| **P3 Hands-free v2** (4 d) | Segmenter (soft pause, Smart Turn, 20 s cut), command grammar + wake split, half-duplex, earcon mask, media pause option | Scripted 10-min session with NEXUS errors, media playing and the four commands: 0 commands typed as text, 0 dictated "done"/"send" acted on, 0 echo lines typed, silent CPU ≤ 3 % of one core |
| **P4 Insertion** (3 d) | Clipboard snapshot of every format with the generation guard, pacing, return-to-app; Paste last dictation (Ctrl+Alt+V); History opt-in (covers 206 G2) | 206 G2 live script passes |
| **P5 Parakeet tier + push-to-talk speed** (4 d) | Parakeet int8 on tier M/G; pause pre-decode while holding; chip partials | Tier M: names ≥ Groq on the corpus; ≤ 900 MB; key-up → text p50 ≤ 300 ms for 30 s holds |
| **P6 Key** (2 d) | Hook watchdog, Tap and double-tap lock as options, tones | 2-hour soak, no stuck key |
| **Later** | GPU (DirectML/CoreML) tier G, optional ggml feature, learning from corrections and words on screen (opt-in), per-app styles (206 G8), edit by voice (206 G7), AI clean-up with the meaning guard (206 G6) | — |

Order: P0 → P1 (P1b in parallel) → P2 → P3 → P4 → P5 → P6, about 4 weeks **[assumed]**. P1b, P4 and P6 touch
capture, insertion and input files only, so they can run in their own sessions alongside P2/P3.

## 6. Tests

- **Unit:** each ported Hex module brings its tests (ITN parity, casing, vocabulary, clipboard policy, pacing,
  segmenter rules); the command grammar gets a table of "is a command / is text" cases.
- **Bench (P0 harness):** run before and after each phase, on all three machines.
- **End to end:** drive the running app over the WebView2 debug port (as `scripts/e2e-media-hold`), play corpus clips
  into the capture path through a test-only injection command (compiled out of release builds), type into Notepad,
  read the result back through UI Automation, check the clipboard and the log. Covers push-to-talk **and** a scripted
  hands-free session with NEXUS speaking and media playing.
- **Live:** 206 §5 scripts, on the owner laptop and one 8 GB machine.

## 7. Risks (measure first)

1. Moonshine's accuracy on Indian-English names and Hinglish is unknown; it decides whether tier S local is usable.
2. Real memory of Moonshine in Rust vs the 340 MB sidecar: if the saving is under ~100 MB, P2's gain is mostly start-up
   time, not RAM.
3. Parakeet int8 on ort rc.12: opset support, the TDT decoder loop in Rust (~300 lines **[assumed]**), int8 accuracy.
   Fallback: the ggml feature.
4. Echo and earcons typed as text in hands-free (counted in the P3 soak).
5. Heat and battery during 30–60 min open-mic sessions on 4-core laptops.
6. Linking: the `wakeword-sherpa` feature brings its own ONNX Runtime and can clash with `ort`; keep sherpa off the
   dictation path.
7. Licences: Moonshine (English models MIT; check others), Parakeet CC-BY-4.0 (attribution), Nemotron OpenMDW. All
   recorded in `THIRD_PARTY_NOTICES.md`.

## 8. Decisions for the owner

| # | Question | Proposal |
|---|---|---|
| 1 | With a Groq key, dictate in the cloud or locally by default? | Cloud when a key exists and privacy mode is off; local otherwise. Revisit after P0 |
| 2 | Use the local engine for commands (wake turns) too? | Not yet; after P0 |
| 3 | Hands-free: NEXUS silent while a session is open (errors after)? | Yes (half-duplex) |
| 4 | "Nexus, send" must be said with "Nexus"? | Yes, for anything irreversible |
| 5 | History, learning from corrections, words on screen | All opt-in |
| 6 | Who records the P0 corpus, and which machines are available (8 GB Windows, Mac, Linux)? | Owner + 3 volunteers; machines to confirm |
| 7 | Hold key | Keep Ctrl+Space; Tap and double-tap lock as options |
| 8 | Languages: NEXUS is universal but dictation is English only. Add a dictation language setting (Groq Whisper and Parakeet v3 handle many languages; Moonshine is mostly English)? | Yes, with §9 for Indian languages; Telugu, Hindi and Hinglish measured in P0 |
| 9 | Default writing for Indian languages | English letters, chat style ("nenu repu vastanu"), native script on request (§9) |
| 10 | Romanization style | Chat style without accent marks by default; ISO 15919 (accurate, with marks) as an option |

## 9. Indian languages: English letters by default, native script on request (owner, 2026-12-04)

**What the owner wants.** Speak Telugu and NEXUS types it **in English letters** ("nenu repu office ki vastanu").
Say "Nexus, write it in Telugu" and it is written **in Telugu letters** (నేను రేపు ఆఫీస్ కి వస్తాను). The same for
Hindi (मैं कल आऊंगा → "main kal aaunga"), Tamil, Kannada, Malayalam, Bengali, Marathi, Gujarati, Punjabi and the rest.

**Today [nexus].** Groq is called with `language = "en"`, locked by a test (`stt_groq.rs:81`, `:691`). Telugu or
Hindi speech is therefore translated into English or garbled. The command filter also rejects non-English letters;
the dictation filter (`stt::evaluate_dictation`, 206 G1) does not, and `dictation_text` already keeps the marks of
Indian scripts (208 stage 0).

### Design: native script is the source, English letters are derived

```
speech ──► ASR in the spoken language (native script)  ──► keep both forms of every segment
                                                          ├─► Latin (default): deterministic transliteration
                                                          └─► Native: the ASR text as it is
```

- **Why this direction.** Native script → Latin is a fixed, rule-based mapping (Indian scripts are phonetic and their
  Unicode blocks share one structure), so it is instant, local, needs no model and is unit-testable. Latin → native
  is ambiguous ("nenu", "neenu", "nēnu") and needs a model. Because NEXUS keeps the ASR's native text, "write it in
  Telugu" needs **no conversion at all**: it swaps in the form it already has.
- **Mixed speech** ("meeting ki vastanu"): English words the ASR writes in Latin stay as they are; English words it
  writes in Telugu script are romanized back (మీటింగ్ → "meeting" via a small table of common English loanwords
  plus the rules) **[assumed quality, measured in P0]**.

### Pieces

| # | Piece | Where | Notes |
|---|---|---|---|
| L1 | **Language detection and setting.** Settings → Dictation → "Languages I speak": e.g. English + Telugu + Hindi. Each segment's language is detected among those (Whisper reports it); with one language set, it is forced. | `stt_groq.rs` (language no longer fixed for dictation), `asr_local.rs` | Commands stay English-first (decision 2) |
| L2 | **ASR that writes Indian languages well.** Cloud: Groq `whisper-large-v3` (not turbo) for Indian languages **[assumed better, P0 measures]**. Local: Moonshine and Parakeet do not cover Indian languages, so an Indic model is needed, e.g. AI4Bharat IndicConformer (MIT, 22 languages) on `ort` as an optional download **[to verify size, licence of weights, RAM]** | P0 compares; P2 adds the local one as tier M | Local Indic is opt-in at first |
| L3 | **`translit.rs`: native → Latin, pure Rust, table-driven.** One table per script (Telugu, Devanagari, Tamil, Kannada, Malayalam, Bengali, Gujarati, Gurmukhi, Odia); vowels, vowel signs, virama, anusvara, nukta, conjuncts; two schemes: **chat** (no marks: "vastanu", "aaunga") and **ISO 15919** (with marks). Hindi schwa deletion ("kal", not "kala") by rule. English-loanword table for mixed speech | new module, used by `dictation_text` after clean-up | Thousands of table tests, round-trip tests against ISO 15919 |
| L4 | **Both forms kept per insertion.** The undo record in `dictation.rs` already knows what was typed; it also stores the native form | `dictation.rs` | Nothing stored on disk unless History is on |
| L5 | **Voice commands** | `typing.rs`, `dictation.rs`, command grammar (P3) | see below |
| L6 | **Latin → native for text not from NEXUS** (select romanized text anywhere, "convert to Telugu") | later: AI4Bharat IndicXlit (MIT, small per-language models) on `ort`, or the user's LLM key | Optional |

### Voice commands

| Say | Does |
|---|---|
| "Nexus, write in Telugu" / "Telugu letters" | From now on in this session, Telugu is typed in Telugu script |
| "Nexus, write in English letters" | Back to the default |
| "Nexus, convert that to Telugu" | Replaces the **last** insertion with its native form (same window check as "scratch that"; else refused with the reason) |
| "Nexus, convert all of it" | Replaces every insertion of the current session that is still in front, newest first |
| Setting "Always write Hindi in Devanagari" | Per-language default, for users who prefer the script |

These follow §3's command rules: a whole short segment after a pause, addressed with "Nexus".

### Phases (added to §5)

| Phase | Work | Done when |
|---|---|---|
| **L-a** (with P0) | Corpus gains Telugu, Hindi and Hinglish clips (≥ 2 speakers each); measure Groq turbo vs large-v3 vs IndicConformer: script output, word error rate, mixed-speech handling | One table that picks the cloud and local engine per language |
| **L-b** (with P1) | `translit.rs` for all listed scripts, chat + ISO 15919, loanword table | ≥ 98 % of a 2,000-word Telugu list and a 2,000-word Hindi list romanized as a native reader expects (owner + one Hindi reader review 200 samples) **[target]** |
| **L-c** (with P2/P3) | Language setting and detection, both forms per insertion, the voice commands | Live: speak Telugu → English letters typed; "convert that to Telugu" → replaced in Telugu script in Notepad, WhatsApp and Gmail; Hindi the same; English dictation unchanged |
| **L-d** (later) | Local Indic model download; Latin → native for selected text (IndicXlit) | — |

## 10. Live typing: the words appear in the app while you speak (owner, 2026-12-04)

**What the owner wants.** While you are still talking, the words already appear where you are typing, so you see
them live. This applies to hold-to-talk and hands-free alike, and to §9 (romanized Indian languages).

This replaces §3's "partials are never typed". That rule existed because typing words and then taking them back
inside someone's app is bad. The design below keeps that risk small instead of avoiding live text.

### Design: type what is settled, show what is still changing

```
audio ─► streaming ASR ─► hypothesis every ~300–500 ms
                              │
                ┌─────────────┴──────────────┐
         settled prefix                 unsettled tail (last 1–4 words)
   (same in 2 consecutive hypotheses)        │
                │                     ghost text at the caret
         cleaned + typed into the app   (NEXUS overlay, grey, never in the app)
```

1. **Settled words are typed into the app.** A word is settled when two consecutive hypotheses agree on it and on
   everything before it ("local agreement", the policy streaming Whisper systems use; it holds the last 1–2 words
   back). Settled words are cleaned and typed as they settle, so the text grows in the app about 0.5–1.5 s behind
   your voice **[assumed]**.
2. **The unsettled tail is shown as ghost text at the caret**: a small click-through NEXUS overlay placed right after
   the caret, in grey, like a phone keyboard's suggestion. It is never inserted into the app, so changing it is free.
   When the caret position cannot be read, the tail is shown in the Ghostwriter chip instead.
3. **End of sentence** (endpoint, §3): the tail is finalized and typed, and sentence-end punctuation is added.
4. **Clean-up that needs context waits.**
   - Fillers and spoken punctuation are applied word by word as words settle.
   - A number, money, time, e-mail or link is held in the ghost tail until its span is complete, then typed in its
     final form (ITN). Example: "two hundred fifty rupees" → "250 rupees", never typed as words first.
   - Capitalization is applied as each sentence's first word settles.
5. **Revising text that was already typed** is the exception, and bounded:
   - Only the last ≤ 3 words or ≤ 30 characters.
   - Only if the same window is in front, the caret has not moved (read back through UI Automation), and you have
     not typed or clicked since (`GetLastInputInfo`).
   - Otherwise the typed text is left as it is, and the final version is shown in the chip with "Fix it" (one press
     replaces it).
6. **Hands-free voice edits stay safe.**
   - Command words such as "scratch that", "new line" or "Nexus, send" are held in the ghost tail until the endpoint
     decides whether they were a command (§3). A command is never typed and then deleted.
   - Self-corrections ("no, wait", "I mean") also wait for the endpoint before acting.

### What makes it possible

| Need | Engine and rule |
|---|---|
| Hypotheses every few hundred ms | Local streaming engine: Moonshine streaming (all tiers) or Parakeet with pause pre-decode (tier M/G). Deepgram streaming when the user has that key |
| Groq (cloud) | Groq has no streaming, and its free tier (20 requests a minute) cannot re-decode every second. **Live typing therefore runs on the local engine.** With a Groq key the user picks: *Live* (local, words appear as you speak) or *Most accurate* (Groq, the sentence appears when you stop). Default: Live |
| Indian languages (§9) | Each settled word is romanized as it settles (the rule-based converter is per word); "write in Telugu" switches what is typed for the next words; a local Indic streaming engine is needed for live Telugu/Hindi (P0 decides, L-d) |
| Caret position | New `caret.rs`: `GetGUIThreadInfo` (classic Win32 caret), then UI Automation `TextPattern2.GetCaretRange` → bounding rectangle (modern apps, Chromium/Electron with accessibility on); macOS AX `kAXBoundsForRangeParameterizedAttribute`; Linux AT-SPI. Unknown → chip |
| Typing small pieces fast and safely | Settled words in small batches (`SendInput` Unicode, no clipboard), never a bare Enter; a line break only from "new line" via the existing rules; remote-desktop pacing (P4) |
| CPU | Hypotheses only while speech is voiced; at most 3 per second; ASR thread below normal priority. Target ≤ 35 % of one core while talking on tier S **[target, P0 measures]** |

### Phase LT (after P2, together with P3)

| Work | Done when |
|---|---|
| Local-agreement committer (pure, unit-tested on recorded hypothesis streams), incremental clean-up, ITN span hold, bounded revision with the caret/input checks, `caret.rs`, ghost overlay window, Live / Most accurate setting | Notepad, Word, Gmail (Chrome), WhatsApp desktop, VS Code: words appear while speaking; median lag from a spoken word to it appearing (typed or ghost) ≤ 700 ms **[target]**; across 50 sentences no typed word is revised more than once, 0 revisions after the user clicks or types, no command ever typed, no line break sends a message |
