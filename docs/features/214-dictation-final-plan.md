# 214 — Dictation: the final plan (consolidates 205, 206, 208, 213; 2026-12-04)

**Status:** plan only. No source changed for this document. It replaces 205, 206, 208 (plan part) and 213 as the

**2026-12-04 addendum:** plan 216 adds what this plan does not cover: finding the text box without a click and giving the foreground back from NEXUS windows (03 plan T4), bare "send it" with a "Send it?" question and a check that the message left (T5), "send it" after typing or a draft; built in change 230. Its H4 is the first slice of F6 (Parakeet vs Groq on the owner's voice).
working plan for dictation. Those files stay as history and evidence; where they disagree with this one, this one wins.

**Marks:** **[code]** read in NEXUS today (file and line or function); **[log]** from the app log; **[measured]** a
number someone measured earlier and recorded (source named); **[hex]** read in the Hex source (MIT, commit `e49c9d8`,
read-only); **[source]** a public page cited by 206/213; **[assumed]** not checked, including every estimate and target;
**[to verify]** a fact to settle before the phase that needs it.

**What the owner asked for (2026-11-29 to 2026-12-04):** voice typing into any app, live (words appear in the app
while you speak), hands-free as well as hold-to-talk (Ctrl+Space), Indian languages typed in English letters by
default and in native script on request ("Nexus, write in Telugu", "convert that to Telugu"), high optimisation, low
RAM, universal (8 GB / 4 cores / no GPU up to high-end; Windows, macOS, Linux).

---

## 1. Status and supersession

### 1.1 What is built (checked in git and the code)

| Item | State | Evidence |
|---|---|---|
| 206 G1: dictation filter, capitals kept, every outcome told, "Not typed" card, distinct insert errors, no words in logs | **Built**, offline tests only | `stt::evaluate_dictation`, `stt::transcribe_dictation` **[code]**; `NotTypedCard.tsx`; change 215; commit `a91e690` |
| 206 G5: draft room removed, one name ("ghostwriter", "take a letter" … start typing), wake word muted while typing | **Built**, offline only | change 215; commit `310adf2` / `a91e690` |
| 208 stage 0: corrections only between pauses, punctuation words after articles stay words, marks kept, multi-line text pasted, terminals one-line, clock times | **Built and committed** (`a85274e`, 2026-12-02). 208 still says "nothing is committed": stale | `dictation_text.rs`, `keyboard.rs::by_paste` **[code]** |
| Hold timing line (key-up → typed) | **Built** | `typing::deliver_held` logs `release->done … ms` **[code]** |
| Live captions with three streaming sources | **Built** (not part of any dictation plan) | `stt_stream.rs`: local sidecar `/stream`, Deepgram, Groq progressive; `Stability` agreement; 4 s pre-roll **[code]**; first caption ~0.65 s, median word lag ~0.8 s on the local server **[measured, AGENTS.md "live captions 4-star"]** |

Nothing above has been run live with a person typing into a real app. No `[TYPE]` timing has been read from a live log.

### 1.2 Old items → new phases

New phases are **F0 to F13** (§4). 205 is fully superseded by 206 (same ideas, its G-numbers differ, see R8).

| Old item | Where it goes | Note |
|---|---|---|
| 206 G1 | done | Leftovers: a hold cancelled before transcription still vanishes silently; quiet-speech gate tells nothing in hands-free → **F4** |
| 206 G2 (insertion: SendInput Unicode, full clipboard, target classes, join, verified undo, async verify) | **F3** | merged with 213 P4 and 208 stage 4 |
| 206 G3 padding (300 ms pre-roll, 200 ms tail) | **F4** | capture file, wired with live typing |
| 206 G3 pre-transcription at pauses | **superseded** by live streaming (F4) and pause pre-decode (F13) | Groq requests at pauses also eat the 20 RPM quota |
| 206 G3 30 s hard cut | **F9** | |
| 206 G3 timing line | hold: done; hands-free: **F0** | |
| 206 G4 (dictionary in prompt, multi-word keys, "add X to my dictionary") | **F10** | merged with 213 P1 vocabulary |
| 206 G5 | done | |
| 206 G6 AI clean-up + meaning guard | **Later** | |
| 206 G7 edit selection by voice | **Later** | |
| 206 G8 hands-free key | **F12** | snippets and per-app style: **Later** |
| 208 stage 1 (real engine output) | **F6** | |
| 208 stages 2–3 (capitals, times, formats) | **F10** | ordered by what F6 shows |
| 208 stage 4 (clipboard, box detection, long dictation) | **F3** (clipboard, detection), **F9** (long) | |
| 208 "Always" (cases.txt as a CI gate, clean-twice, stray space) | **F1** | `cases.txt` is read by no test today **[code]** |
| 213 P0 measure | **F0** (this machine, now) + **F6** (corpus, other machines) | |
| 213 P1 vocabulary / ITN / casing | **F10** | |
| 213 P1b mic (WASAPI fallback, recovering stream, mic choice) | **F7** | |
| 213 P2 local engine in process on `ort` | **F8** | conditional on F6 numbers (R13) |
| 213 P3 hands-free v2 | **F9** | |
| 213 P4 insertion | **F3**; "Paste last dictation" key → **F12**; History → **Later** | |
| 213 P5 Parakeet tier + hold pre-decode | **F13** | |
| 213 P6 keys | **F12** | |
| 213 L-a (Indic measurement) | **F6** | |
| 213 L-b `translit.rs` | **F2** | |
| 213 L-c language setting, both forms, voice commands | **F5** | |
| 213 L-d local Indic model, Latin → native (IndicXlit) | **F13** (local Indic, if F6 finds one that fits) / **Later** (IndicXlit) | |
| 213 LT live typing | **F1** committer + shadow, **F4** typing into the app, **F11** caret ghost text and bounded engine revisions | |
| 201 (Wispr-grade understanding) | not in scope | it is about commands, not dictation |

---

## 2. Review findings

Each finding: what is wrong or in conflict, the evidence, and the resolution adopted in this plan.

| # | Finding | Evidence | Resolution |
|---|---|---|---|
| **R1** | **Live typing vs "partials are never typed".** 213 §3 forbids typing partials; 213 §10 overrides it; 206's design types whole sentences; Hex itself never types partials ("The text is provisional: it is only ever shown, never pasted or kept") | `hex-src/src/dictation/live_text.rs` header **[hex]** | Owner's §10 wins. Only text that two hypotheses agree on **and** that the clean-up cannot change with the next words (look-ahead, §3.2) is typed. The rest is shown, never typed. Revisions of typed text are rare, bounded and verified (§3.2) |
| **R2** | **"Live typing needs the local engine, so after P2."** NEXUS already has three streaming sources, and the local sidecar's `/stream` was measured at ~0.8 s median word lag. Live typing can ship on them before any new engine | `stt_stream.rs` `Plan::{Local, Cloud, Groq}` **[code]**; AGENTS.md live-captions entry **[measured]** | F4 uses the existing sources. F8 later swaps the source for an in-process engine without touching the committer |
| **R3** | **Groq cannot carry live typing, but for a sharper reason than 213 gives.** The Groq progressive source sends at most 4 requests per turn, 8 per minute, 600 per day, ≥ 1.5 s apart, to protect the quota the final transcripts need | `stt_stream::Limits::PRODUCTION`, `Budget::production` **[code]** | With only a Groq key: sentence-at-a-time typing ("Most accurate"), Groq preview in the pill only. Live typing needs the local stream or a Deepgram key |
| **R4** | **Agreement doubles the lag.** Showing only words two hypotheses agree on moved median caption lag from 0.67 s to 1.4 s | `stt_stream::Stability` doc comment **[measured]** | 213's "≤ 700 ms word → appearing" holds only for *shown* text (pill/ghost). Targets split: shown p50 ≤ 0.9 s, typed p50 ≤ 1.6 s **[assumed]**, measured in F1 shadow mode |
| **R5** | **Mid-sentence corrections vs the 3-word revision cap.** 208 stage 0 lets "scratch that" (between pauses) and "no, wait" delete words said earlier in the same utterance. In live mode those words are already typed, often more than 3 words / 30 chars back (213 §10.5) | `dictation_text::clean` steps 1–2 **[code]** | Two revision kinds: *engine changed its mind* (≤ 3 words / 30 chars, F11 only) and *the user asked* (voice correction: may erase back to the start of the current segment). Both need same window, no user input since, and the erased text verified before the caret; else the corrected sentence goes to the chip with "Fix it" |
| **R6** | **Wake word during dictation.** 215 mutes the wake word while typing; 213 §3 needs openWakeWord running to tell an addressed "Nexus, send" from dictated words | change 215; 213 §3 | The detector keeps running in a typing session but its hits become an *address mark* inside the session (never a new turn). F9 |
| **R7** | **Spoken failure lines vs half-duplex.** 215 speaks a line for every outcome; 213 decision 8 keeps NEXUS silent in a hands-free session | change 215; 213 §1 | Hold-to-talk: speak (the session is over). Hands-free: earcon + chip, one spoken summary when the session ends. F9 |
| **R8** | **Numbering clash.** 205's G2 is the filter and G5 AI clean-up; 206's G2 is insertion and G5 the room removal. 215 uses 206's numbers | the two plans | This plan uses 206's numbers in §1.2 and its own F-numbers from now on |
| **R9** | **The hold key is not universal.** Ctrl+Space is registered as `CommandOrControl+Space` through the global-shortcut plugin: on macOS that is **Cmd+Space (Spotlight)**; Ctrl+Space toggles the IME for Chinese/Japanese users on Windows and switches input source on macOS; global shortcuts on Linux Wayland are unreliable **[assumed]**. 213 §0 also says Ctrl+Space runs through a low-level hook with no watchdog: the low-level hook exists only for the owner-laptop Copilot key | `hotkey.rs` `HOTKEYS`, `init`, `copilot_hook` **[code]** | F12: per-OS default key and a setting; watchdog only for the Copilot hook. Decision O6 |
| **R10** | **213 risk 6 is stale.** `wakeword-sherpa` is an empty feature; no sherpa crate is in `Cargo.toml`, so no second ONNX Runtime can clash | `Cargo.toml` `[features]` **[code]** | Dropped. `ort =2.0.0-rc.12` is already used by Silero VAD, Smart Turn, Kokoro, speaker embedding and the embedding spike |
| **R11** | **RAM budgets disagree and miss processes.** `lazy_stt.rs` aims at "<150 MB" idle; 206 says 600–700 MB; 213 tier S "NEXUS total ≤ 600 MB while dictating". Kokoro is 260–370 MB when loaded; the sidecar ~300–340 MB; WebView2 processes are counted nowhere. No figure for NEXUS's real total exists | `lazy_stt.rs` header and `STT_KEEP_ALIVE` note; `Cargo.toml` Kokoro note **[code]** | Budget = **private bytes summed over all NEXUS processes** (Rust, WebView2, Python). F0 measures it. Budgets are set as *increments* over the idle total: dictation ≤ +250 MB on tier S, ≤ +900 MB with Parakeet **[assumed]**. In a hands-free session TTS is silent (half-duplex), so Kokoro is never loaded alongside ASR |
| **R12** | **The undo record does not know what was typed.** 213 L4 says it does; it stores only a character count and the window **title**, and undo is still keyed by title (206 M1 open) | `dictation::Insertion { chars, title }`, `History::undo` **[code]** | F3 replaces it with a record holding window handle, control id, the typed text and (F5) its native form |
| **R13** | **"Moonshine in Rust, 4 days" is optimistic, and its gain is unproven.** Streaming Moonshine needs a stateful encoder/decoder loop and tokenizer in Rust; the sidecar uses the `moonshine-voice` package's own runtime. 213 itself notes the RAM saving may be < 100 MB | `server/stt_server.py` **[code]**; 213 §7 risk 2 | F8 is gated on F6 numbers. Check an existing MIT Rust implementation first (e.g. `transcribe-rs`) **[to verify: its `ort` pin vs `=2.0.0-rc.12`, its streaming support]**. Size raised to 6–8 days |
| **R14** | **No local Indian-language engine fits tier S today.** Moonshine (English) and Parakeet (English / European) do not cover Indian languages; IndicConformer 600M multilingual is ~600 MB int8 at least **[assumed]**; smaller per-language models exist **[to verify: licence of weights, ONNX export, size]** | 213 §9 L2 | Indian languages v1 (F5) runs on Groq, sentence at a time. Live Indian-language typing waits for a local Indic engine (F13), if F6 finds one that fits |
| **R15** | **Whisper and Indian languages.** Groq Whisper is locked to `language = "en"` by a "contract" test, so Telugu is translated or garbled. Unlocked, Whisper is known to write Hindi in Urdu script at times and to be weak on Telugu **[assumed, F6 measures]** | `stt_groq.rs` `STT_LANGUAGE`, `test_english_transcription_contract_is_locked` **[code]** | F5 passes the language for **dictation only** (commands stay `en`), forces the language when one is set, uses `whisper-large-v3` (not turbo) for non-English; a segment in an unexpected script is kept in the chip, never romanized wrongly |
| **R16** | **Paste rule counts bytes.** `by_paste` pastes anything over 50 **bytes**; Telugu/Devanagari use 3 bytes per character, so a 17-character Indian sentence goes through the clipboard, which today keeps only text (images and files are lost) | `keyboard.rs::by_paste`, `paste_text` **[code]** | F3: count characters; Unicode `SendInput` up to 200 characters; full clipboard snapshot when pasting |
| **R17** | **Indic marks lost in agreement.** `Stability::step` keeps only `is_alphanumeric` characters. The virama (e.g. U+0C4D) is not alphabetic, so "కాల్" and "కాల" compare equal **[code; Unicode property to confirm in a test]** | `stt_stream::Stability::step` | The committer's word comparison keeps every character of the Indic blocks (U+0900–U+0DFF). Captions can adopt it later |
| **R18** | **Voice Lock vs live typing.** Voice Lock judges a whole segment; live typing types before the segment ends, so a TV voice could be typed before it is rejected | 206 D8; 213 §10 | With Voice Lock on, a hands-free segment types nothing until the speaker check passes (tail shown in the pill meanwhile). Hold-to-talk needs no check (the key is consent) |
| **R19** | **Captions never start the sidecar; live typing must.** The captions design deliberately avoids starting the local server (~300 MB); the sidecar cold start is 10–15 s | AGENTS.md live captions; `lazy_stt.rs` idle note **[code]** | F4 starts the sidecar at "type for me" and at the first hold when live typing is on; the first hold after a cold start is sentence-at-a-time. F8 removes the issue |
| **R20** | **Dead-code ratchet blocks "pure module first".** A new module with only test callers fails `scripts/dead-code-audit.mjs`; `#[allow(dead_code)]` is overridden by the script | `scripts/dead-code-audit.mjs` header **[code]** | Phase 1 wires the committer into a real path (shadow mode, §5), not tests only |
| **R21** | **The capture file is being changed by another session.** `wakeword_oww.rs`, `hotkey.rs`, `orchestrator.rs`, `lib.rs` have uncommitted changes (plans 211/212) | `git status` **[code]** | Phase 1 avoids `wakeword_oww.rs`, `hotkey.rs` and `orchestrator.rs`. F4, F7, F9 start after that work is committed |
| **R22** | **CPU floor and platforms.** Hex's AVX2 floor applies to its transcribe.cpp build, not to ONNX Runtime, which picks CPU kernels at run time **[assumed]**. Whether `ort` rc.12 ships prebuilt binaries for macOS Intel and Linux arm64 is unknown | 213 revision note; `Cargo.toml` | **[to verify]** in F6 on a pre-AVX2 VM and in CI builds before F8 relies on it |
| **R23** | **Licences.** Hex MIT (credit in `THIRD_PARTY_NOTICES.md`); Parakeet CC-BY-4.0 (attribution in the app); Moonshine English models MIT, other languages possibly not **[to verify]**; AI4Bharat code MIT, weights **[to verify]**; transliteration tables must be written from the Unicode charts and ISO 15919, not copied from GPL/AGPL tools **[to verify each tool's licence before reading it]**; GPL dictation apps stay off-limits (206 §7) | 206 §7, 213 §7 | Checked per phase before any download or port |
| **R24** | **Old defects still open in the code** that no plan after 206 tracks: M1 undo by title, M7 no pre-roll, M8 quiet speech silent in hands-free, M12 2 s verify on the receiver thread, M13 text-only clipboard | `dictation.rs`, `wakeword_oww.rs` 3238–3290, `keyboard.rs` **[code]** | M1, M12, M13 → F3; M7, M8 → F4 |

---

## 3. Final architecture

### 3.1 Engines and tiers

| Role | Today | After this plan |
|---|---|---|
| Final text, with a Groq key, privacy off | Groq `whisper-large-v3-turbo`, batch | same for English "Most accurate"; `whisper-large-v3` for Indian languages (F5) |
| Live hypotheses | captions only: local sidecar `/stream`, Deepgram, Groq progressive | the same three feed the committer (F4); in-process engine later (F8) |
| Local / offline / privacy | Python sidecar, Moonshine `small_streaming` (~250 MB model, ~300–340 MB process) | sidecar until F8; then Moonshine on `ort` in process if F6 shows the gain |
| Upgrade (tier M) | — | Parakeet TDT 0.6B int8 on `ort` (F13) |
| Indian languages local | — | only if F6 finds a model that fits (F13) |

Tiers (from 213 §2, kept): **S** < 12 GB or < 4 cores or battery saver → Moonshine; **M** ≥ 12 GB, ≥ 4 cores → Moonshine default, Parakeet offered; **G** GPU after a warm-up decode → Later. Detected at model load, overridable in Settings. Memory hygiene from 213 §2 kept (one ORT environment, shared thread pool ≤ min(cores − 1, 4), arena off for ASR, lazy load, unload 90 s after the session).

**Clip is authoritative** (Hex rule, kept): the full audio of each segment is kept until its text is typed; an empty or failed decode of voiced audio is re-decoded by the next engine the route allows.

### 3.2 Live-typing committer (`dictation_live.rs`, engine-independent)

```
hypotheses (every ~0.3–1 s)          endpoint / final transcript
      │                                       │
  agreement: words equal in two         reconcile final with typed:
  hypotheses in a row (Indic marks      prefix → type the rest;
  kept)                                 voice correction → verified erase;
      │                                 other mismatch → chip "Fix it"
  look-ahead: clean(agreed[..n−H]) and
  clean(agreed[..n]) agree on it
      │
  command hold: segment start is a prefix of a command phrase → nothing typed
      │
  Edit::Type(delta)  ──►  insertion executor (F3)       tail ──► pill / caret ghost (F11)
```

* **Agreement** is local agreement over two hypotheses (as captions' `Stability`), on raw words.
* **Look-ahead H = 4 words** **[assumed]**: every clean-up rule (numbers before units, clock times, punctuation words,
  "a full stop") rewrites at most H words ahead. A test enforces that the streamed result equals the batch result on
  the whole corpus (§5.4). Future ITN rules that need longer spans raise `dictation_text::LOOKAHEAD_WORDS`.
* **Command hold**: commands are whole segments (206 §2), so only the *start* of a segment can be a command. While the
  agreed words of the segment are a prefix of a phrase in the grammar, nothing is typed. "the work is done" types at
  once; "done" alone never types.
* **Revisions** (R5): `VoiceCorrection` may erase back to the segment start; `EngineChanged` ≤ 3 words / 30 chars and
  only from F11. Both need: same window handle and control, no keyboard/mouse input since the last insertion
  (`GetLastInputInfo`), and the text before the caret read back as exactly what NEXUS typed. Otherwise: nothing is
  erased; the corrected sentence goes to the chip.
* Per-word rendering hook (identity in Phase 1; romanization from F5) so typed text and revision lengths are in the
  rendered script.

### 3.3 Hands-free segmenter and command grammar (F9)

Kept from 213 §3: Silero VAD with the existing hysteresis; 300 ms pre-roll and 200 ms tail; speech start ≥ 160 ms
voiced; sentence end 720 ms (today `TYPING_SILENCE_CHUNKS = 9` **[code]**), Smart Turn between 600 and 1,200 ms, "I
pause a lot" = 1.2 s; long sentence cut at the quietest 80 ms of the last 2 s after 20 s (today a hard cut at 30 s,
`TYPING_MAX_CHUNKS = 375` **[code]**); half-duplex; earcon mask ~150 ms; drop segments that echo NEXUS's last speech.

Grammar (whole segment, ≤ 5 words, after a pause ≥ 400 ms):

| Phrase | Needs "Nexus" | Effect |
|---|---|---|
| "done", "stop typing", "stop dictation" | no | end the session |
| "scratch that", "delete that", "strike that" | no | undo the last insertion (verified, F3) |
| "new line", "new paragraph" | no | line break per target policy (F3) |
| "send" | **yes, acoustic** (wake hit inside the session, R6) | press the app's send key once |
| "write in Telugu / Hindi / …", "write in English letters" | yes | switch the script for the rest of the session (F5) |
| "convert that to Telugu", "convert all of it" | yes | replace the last / all insertions of the session with the native form (F5) |

Everything else is text. `typing::classify` stays the single source of truth; the committer's hold list is tested
against it.

### 3.4 Indian languages (F2, F5)

Kept from 213 §9: the ASR writes **native script**; NEXUS keeps both forms of each segment; Latin is derived by a
pure, table-driven `translit.rs` (chat style without marks by default, ISO 15919 as an option); "write in Telugu"
swaps in the native form with no conversion; English loanwords written in Indian script are romanized through a small
loanword table ("మీటింగ్" → "meeting"). Changes from 213: v1 runs on Groq sentence-at-a-time (R14, R15); Telugu and
Devanagari first, the other seven scripts after the first two pass review; romanization is applied per committed word
so live typing works unchanged when a live Indic source exists.

### 3.5 Insertion and clipboard (F3)

From 206 §3.1, kept: `text_insert.rs` with a pure `plan(target_class, text, policy)`; Unicode `SendInput` (one batch)
up to 200 **characters**, paste above; line breaks: Shift+Enter in chats, Enter only in documents, never in terminals
(terminals off by default); paste snapshots every clipboard format (images ≤ 20 MB), marks the content to stay out of
clipboard history, restores after the target reads it or 1.5 s, never over a newer copy (generation guard, from Hex
**[hex: `src/paste/clipboard_restore.rs`]**); pre-checks fail open except password/protected/elevated/window change;
verification off the receiver thread, 400 ms; undo record = window handle + control id + typed text (+ native form).
macOS/Linux keep enigo until their own executors are written (Later); Wayland insertion is **[to verify]**.

### 3.6 Microphone robustness (F7)

From 213 P1b: WASAPI fallback for drivers that refuse shared-mode streams (Intel Smart Sound), one recovering stream
with back-off instead of the restart loop, a microphone picker that warns about Bluetooth hands-free mode, and a
"no audio for N s while a capture is open" detector that speaks once. Noise suppression on dictation audio only if F6
shows it helps word error rate.

### 3.7 Settings (new or changed)

| Key | Values (default first) | Phase |
|---|---|---|
| `dictationLive` | `auto` (live when a local stream or Deepgram key is available) / `live` / `accurate` | F4 |
| `dictationLanguages` | `["en"]`; e.g. `["en","te","hi"]` | F5 |
| `dictationScript` | per language: `latin` / `native` | F5 |
| `dictationRomanization` | `chat` / `iso15919` | F5 |
| `dictationEngine` | `auto` / `local` / `cloud` | F8 |
| `dictationPauseMedia` | `false` / `true` | F9 |
| `typingTerminals` | `false` / `true` | F3 |
| `micDevice` | system default / a device id | F7 |
| `holdKey`, `handsFreeKey` | per OS (O6) | F12 |

### 3.8 Privacy

No dictated words in any log line, ever (counts, lengths, reason codes, timings only); a test per new module greps its
log calls. Live hypotheses go to the cloud only when privacy mode is off and a key exists (as `stt_stream` already
enforces). Diagnostic audio is never saved for dictation (206 D6). Caret context is not sent (206 D7). Kept text for
the chip lives in memory for 10 minutes. History, learning from corrections, words on screen: opt-in, Later.

---

## 4. Phase list

Ordered by user value and dependency. Sizes are working days for one developer **[assumed]**. "Parallel" means the
phase touches different files and can run in its own session.

| Phase | What | Files | Done when | Size | Needs | Parallel with |
|---|---|---|---|---|---|---|
| **F0 Baseline here** | Memory line (private bytes of every NEXUS process at dictation start/end); hands-free timing line like the hold one; owner's 20-min script on this laptop | `typing.rs` (log lines), a script `scripts/dictation-mem.ps1` | A table in `docs/testing/dictation/baseline-<date>.md`: idle and dictating private bytes per process, hold p50/p95 release→typed, hands-free end-of-speech→typed, over ≥ 20 holds and ≥ 20 sentences | 1 | — | F1, F2 |
| **F1 Committer + shadow** (§5) | Pure committer; runs in shadow on live captions during dictation: cleaned live text in the pill, counts of what typing live *would* have done | new `dictation_live.rs`; `dictation_text.rs`; `stt_stream.rs`; `typing.rs`; `lib.rs` (one line) | §5.6 | 3–4 | — | F0, F2 |
| **F2 Romanizer** | `translit.rs`: Telugu and Devanagari → Latin (chat, ISO 15919), Hindi schwa rule, loanword table; then Tamil, Kannada, Malayalam, Bengali, Gujarati, Gurmukhi, Odia | new `translit.rs`; wired in F5 (until then called from `dictation_text` for nothing → wire with F5 in the same PR to satisfy the dead-code gate) | ≥ 98 % of a 2,000-word Telugu list and a 2,000-word Hindi list read right by a native reader on 200 samples each **[target]**; every table entry has a test; round-trip ISO 15919 → native exact | 4–5 | — | F0, F1, F3 |
| **F3 Safe insertion** | 206 G2 in full: `text_insert.rs`, character count, Unicode SendInput, full clipboard snapshot + history exclusion + generation guard, target classes (chat Shift+Enter), join from caret context, verified undo by handle, async verify | new `text_insert.rs`; `keyboard.rs`; `dictation.rs`; `desktop_native.rs` | 206 G2 live script passes: an image on the clipboard survives 20 pastes; 0 entries in Win+V; 6 apps × 5 sentences, 0 wrong-window characters; "scratch that" in a second same-titled window deletes nothing | 4–5 | — | F1, F2 |
| **F4 Live typing v1** | Committer drives typing: hold and hands-free; sources: local sidecar stream (started on demand, R19), Deepgram; Groq-only = sentence at a time; tail in the pill; voice corrections erase verified; engine mismatches → chip; Voice Lock gate (R18); pre-roll/tail padding; M8 notice; setting `dictationLive` | `dictation_live.rs`, `typing.rs`, `stt_stream.rs`, `wakeword_oww.rs` (padding, start sidecar), `commands.rs` (setting), Settings UI | In Notepad, Word, Gmail (Chrome), WhatsApp desktop, VS Code: words typed while speaking; typed-word lag p50 ≤ 1.6 s, shown ≤ 0.9 s **[target]**; 50 sentences: 0 command words typed, 0 Enter in chats, 0 erasures after a user click or key; final text equals the batch clean-up in ≥ 95 % of sentences, the rest in the chip | 5–6 | F1, F3, R21 cleared | F5 |
| **F5 Indian languages v1** | Language setting; Groq language per dictation, large-v3 for non-English; both forms per insertion; "write in Telugu", "write in English letters", "convert that / all of it"; unexpected script → chip | `stt_groq.rs`, `stt.rs` (CJK rule per language), `dictation.rs`/`text_insert.rs` record, `typing.rs` classify, `translit.rs`, settings | Live script: Telugu speech → English letters typed; "Nexus, convert that to Telugu" → replaced in Telugu script in Notepad, WhatsApp, Gmail; Hindi the same; English dictation unchanged (208 cases unchanged); commands still decoded with `en` | 4 | F2, F3 | F4 |
| **F6 Bench and corpus** | 213 P0 + L-a + 208 stage 1: harness `scripts/dictation-bench/`, corpus ≥ 4 speakers incl. Indian English, Telugu, Hindi, Hinglish (consent, never committed); engines: Groq turbo/large-v3, Moonshine sidecar, candidate in-process engines, an Indic model; 3 machines (owner, 8 GB 4-core Windows, Apple Silicon) + pre-AVX2 VM | `scripts/dictation-bench/`, `docs/testing/dictation/` | One table per tier and per language picks the engine; WER, names right, latency p50/p95, private bytes, 30-min soak CPU | 3 + owner/volunteer time | corpus (O9) | any |
| **F7 Mic robustness** | §3.6 | `wakeword_oww.rs` capture section or a new `mic_capture.rs` | 2-hour soak on the Smart Sound laptop: no silent capture; unplug/replug a USB mic and a Bluetooth headset: capture recovers ≤ 3 s | 3 | R21 cleared | F5, F6, F8 |
| **F8 Local engine in process** | `asr_local.rs` on `ort` (Moonshine streaming), tiers, lazy load, verified download with SHA-256, sidecar leaves the dictation path | new `asr_local.rs`, `stt.rs` route, `stt_stream.rs` source, `stt_model.rs` | Wi-Fi off, tier S machine: live typing works; ASR ≤ 250 MB private; end of a 5 s sentence → final text p50 ≤ 350 ms; at least 100 MB below the sidecar or 5 s faster cold start, else stop and keep the sidecar **[target]** | 6–8 | F6 | F7, F9 |
| **F9 Hands-free v2** | §3.3: segmenter, Smart Turn, 20 s soft cut, grammar with acoustic "Nexus", half-duplex with queued errors, earcon mask, echo drop, media pause option | `wakeword_oww.rs` (typing capture), `typing.rs`, `dictation_live.rs` | Scripted 10-min session with NEXUS errors, media playing and every command: 0 commands typed, 0 dictated "done"/"send" acted on, 0 echo typed; silent CPU ≤ 3 % of one core | 4–5 | F4 | F8, F10 |
| **F10 Text quality** | Vocabulary with "sounds like" (migrates `dictionary.json`, multi-word keys), Groq prompt from the vocabulary (owned string, no `Box::leak`), "add X to my dictionary", casing (table C of 208), ITN by F6's evidence and O-style decisions | `dictation_text.rs`, new `vocabulary.rs`, `stt_groq.rs`, `dictation.rs` | 208 clear cases ≥ 110 of 124 and table A never regresses; corpus names right ≥ 9/10 on Groq vs baseline; 20 empty holds → 0 typed | 4 | F6 (for ITN order) | F8, F9 |
| **F11 Caret ghost + engine revisions** | `caret.rs` (Win32 caret, UIA caret range; macOS AX; Linux AT-SPI), click-through ghost text window, `EngineChanged` revisions ≤ 3 words / 30 chars | new `caret.rs`, a stage window, `dictation_live.rs` | Same 5 apps: tail drawn at the caret in ≥ 3 of 5 (else pill); 50 sentences: no word revised twice, 0 revisions after user input | 4–5 | F4 | F10 |
| **F12 Keys** | Per-OS hold key (R9), hands-free toggle, Escape cancels, tap / double-tap lock, Paste last dictation, start/stop tones, Copilot hook watchdog | `hotkey.rs`, settings | 2-hour soak no stuck key; macOS default does not clash with Spotlight or input switching | 2–3 | R21 cleared | F10, F11 |
| **F13 Tier M and local Indic** | Parakeet TDT int8 on `ort`, pause pre-decode while holding; a local Indic model if F6 found one | `asr_local.rs` | Tier M: names ≥ Groq on the corpus; ≤ 900 MB; key-up → text p50 ≤ 300 ms for 30 s holds **[target]** | 5 | F8 | — |
| **Later** | AI clean-up with the meaning guard (206 G6); edit selection by voice (G7); snippets, per-app style (G8); History, learning from corrections, words on screen (opt-in); GPU tier; ggml feature; IndicXlit for Latin → native of text not from NEXUS; macOS/Linux native insertion executors | — | — | — | — | — |

Order to start: **F1 now**, F0 and F2 alongside; F3 next; F4 and F5 once F3 lands and the capture-file work (R21) is
committed; F6 runs whenever people and machines are available and must finish before F8. Total main line F0–F12 about
7–9 weeks for one developer **[assumed]**.

---

## 5. Phase 1 (F1): live-typing committer with shadow mode

### 5.1 Why this first

* It is the core of the owner's top wish (live) and the riskiest logic in the whole plan (R1, R4, R5); it should be
  settled and measured before anything types live into someone's app.
* It needs **no new model, download, machine or person**: the inputs are hypothesis streams, which the corpus can
  generate synthetically and the existing local stream produces from Windows-voice speech (`scripts/make-test-speech.ps1`,
  `scripts/measure-live-captions.py`).
* Shadow mode gives real value and real data at once: during dictation with live captions on, the pill shows the
  **cleaned** text that would be typed (confirmed part solid, tail dim), and the log records how often live typing
  would have needed a revision. Nothing is typed differently, so it cannot harm the user.
* It satisfies the dead-code ratchet (R20) with a real caller and avoids every file another session is editing (R21),
  except one line in `lib.rs`.
* Alternatives rejected for Phase 1: the mic fix needs the Smart Sound laptop and `wakeword_oww.rs` (being edited);
  romanization is pure but its value waits for F5's language switch (it runs in parallel as F2); insertion (F3) is
  next but is Windows-API work best done after the committer fixes what the executor must support (small deltas,
  verified erasures).

### 5.2 Files

| File | Change |
|---|---|
| `src-tauri/src/dictation_live.rs` | **new**: committer, revision guard, command-prefix hold, shadow session, tests |
| `src-tauri/src/dictation_text.rs` | add `pub(crate) const LOOKAHEAD_WORDS: usize = 4;` with the rule-span doc; add the `cases.txt` gate and the clean-twice / no-stray-space property tests (208 "Always") |
| `src-tauri/src/stt_stream.rs` | in the `emit` closure of `init`: when a dictation is open, feed `dictation_live::shadow_hypothesis` and emit `stt:partial` with the committer's cleaned text and `stable_words` = committed word count; otherwise unchanged |
| `src-tauri/src/typing.rs` | `deliver_held` and `sentence`: call `dictation_live::shadow_finish(&heard.text, ctx)` before typing; log the report (numbers only). Expose `pub(crate) fn dictation_open() -> bool` (`active()` or a hold that started in a text box) |
| `src-tauri/src/lib.rs` | `pub(crate) mod dictation_live;` |
| `src-tauri/tests/fixtures/live_hypotheses/*.tsv` | hypothesis streams: synthetic (written by hand) and recorded from Windows-voice speech through the local `/stream` (text of the test sentences only; no person's voice) |

No frontend change: `SpeechPill` already draws `{ text, stable_words }` with a dim tail (`partialStableChars`) **[code]**.

### 5.3 Types and functions

```rust
// dictation_live.rs — pure except the shadow slot. No I/O, no clocks: time is passed in.

#[derive(Debug, Clone, Copy)]
pub(crate) struct LiveConfig {
    pub lookahead_words: usize,      // dictation_text::LOOKAHEAD_WORDS
    pub max_engine_revise_words: usize, // 3 (used from F11)
    pub max_engine_revise_chars: usize, // 30
    pub command_hold_words: usize,   // 5
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReviseWhy { VoiceCorrection, EngineChanged }

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Edit {
    /// Append exactly this text (leading space included) after what this segment already typed.
    Type(String),
    /// Erase this many characters (rendered chars) typed by this segment, then type `text`.
    Revise { erase_chars: usize, text: String, why: ReviseWhy },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SegmentEnd {
    /// Text segment; `edits` complete it.
    Text,
    /// Whole segment was a session command (typing::classify said so); nothing was typed.
    Command,
    /// "scratch that" alone: undo the previous insertion (dictation.rs path).
    UndoPrevious,
    /// The final text differs from what was typed beyond what may be revised: put `final_text` in the chip.
    Mismatch { final_text: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Step {
    pub edits: Vec<Edit>,
    /// Not yet typed: shown in the pill (later at the caret). Cleaned as far as it can be.
    pub tail: String,
}

pub(crate) struct Committer {
    cfg: LiveConfig,
    ctx: crate::dictation_text::Ctx,
    leading_space: bool,           // the segment continues earlier text
    prev_norm: Vec<String>,        // previous hypothesis, normalised words
    agreed: Vec<String>,           // raw tokens agreed so far (latest spelling)
    committed: String,             // cleaned text this segment has typed
    first_seen_ms: Vec<u64>,       // per agreed word, when it first appeared (for lag)
    lags_ms: Vec<u64>,             // per committed word: commit time − first seen
}

impl Committer {
    pub(crate) fn new(ctx: crate::dictation_text::Ctx, leading_space: bool, cfg: LiveConfig) -> Self;
    /// One hypothesis of the whole segment so far.
    pub(crate) fn push(&mut self, hypothesis: &str, now_ms: u64) -> Step;
    /// The endpoint: the final transcript of the segment (may come from another engine).
    pub(crate) fn finish(&mut self, final_text: &str, now_ms: u64) -> (Step, SegmentEnd);
    pub(crate) fn committed(&self) -> &str;
    pub(crate) fn lags_ms(&self) -> &[u64];
}

/// Normalised word for agreement: lowercase; keeps letters, digits, apostrophes and EVERY char in U+0900..=U+0DFF.
pub(crate) fn norm_word(w: &str) -> String;

/// Longest common prefix of `a` and `b` that ends on a word boundary (space, line break, or end of both).
pub(crate) fn common_word_prefix<'a>(a: &'a str, b: &str) -> &'a str;

/// True while `words` (normalised, from the segment start) could still become a session command.
pub(crate) fn could_be_command(words: &[String], hold_words: usize) -> bool;
const COMMAND_PHRASES: &[&str] = &[ /* every phrase typing::classify and clean's scratch/new-line treat as a
    whole-segment command, with and without a leading "nexus"/"okay"/"hey" */ ];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RevisionGuard {
    pub same_window_and_control: bool,
    pub user_input_since: bool,
    /// The text right before the caret equals what this segment typed: Some(true/false), None = could not read.
    pub typed_text_verified: Option<bool>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RevisionDecision { Allow, ToChip(&'static str) }
pub(crate) fn decide_revision(edit: &Edit, guard: RevisionGuard, cfg: &LiveConfig) -> RevisionDecision;

// ── shadow mode (the only state; one dictation at a time) ──
pub(crate) struct ShadowReport {
    pub committed_chars: usize, pub final_chars: usize,
    pub engine_revisions: usize, pub voice_revisions: usize, pub mismatch: bool,
    pub lag_p50_ms: Option<u64>, pub hypotheses: usize,
}
static SHADOW: parking_lot::Mutex<Option<(u64 /*stream gen*/, Committer)>>;
pub(crate) fn shadow_hypothesis(gen: u64, text: &str, ctx: impl FnOnce() -> Ctx, now_ms: u64) -> Option<Step>;
pub(crate) fn shadow_finish(final_text: &str, now_ms: u64) -> Option<ShadowReport>;
pub(crate) fn shadow_reset();
```

**`push` algorithm.** (1) Normalise the hypothesis; agreed length `k` = common prefix with `prev_norm`, never less than
the words already committed (committed words are never retracted by `push`); take the agreed raw tokens from the
**new** hypothesis. (2) If `could_be_command` on the agreed words → no edits, tail = cleaned hypothesis. (3) `n` =
agreed count; if `n ≤ H` nothing is safe yet. Else `A = clean(agreed[..n−H])`, `B = clean(agreed[..n])`; candidate
= `common_word_prefix(A.text, B.text)`, with any sentence-final `.?!` at its very end held back (single-line targets
strip it at the end). (4) If candidate starts with `committed` → `Edit::Type(candidate − committed)`. If not: the
change came from a voice correction inside the agreed words (clean dropped earlier words) → `Edit::Revise { why:
VoiceCorrection }` back to the common prefix; any other divergence → no edit now (reconciled in `finish`).
(5) Tail = `B.text` after `committed`, plus the not-yet-agreed raw words.

**`finish` algorithm.** If `typing::classify(final)` is a command or `clean(final).scratch_previous` → `Command` /
`UndoPrevious` (with a `Revise` erasing anything typed, which can only happen if a command hid behind > 5 words: a
test proves it cannot for the current grammar). Else `F = clean(final)`; if `F` starts with `committed` → `Type(rest)`;
else if `clean(final)` dropped words through a correction → `Revise { VoiceCorrection }`; else if the differing part
is within the engine limits → `Revise { EngineChanged }` (in F1–F4 the executor turns this into the chip; F11 may
apply it); else `Mismatch`.

### 5.4 Unit tests (all in `dictation_live.rs` unless noted)

Agreement and look-ahead
1. Two identical hypotheses "please send the report today" → typed "Please send the report" is **not** yet allowed
   beyond `n − H`: with H = 4 only "Please" is typed; after `finish` the whole sentence. (Pins H.)
2. Growing stream, each word arriving twice → committed text grows monotonically and is always a prefix of the batch
   `clean` of the final.
3. Flicker: hypotheses "search for link in", "search for the best pizza", … → "link"/"in" never appear in any `Edit`.
4. Numbers: "it costs five" → "five" not typed; then "dollars and" → final "It costs 5 dollars and …", never "five".
5. Times: "meet at nine fifteen in the morning" → never typed as words; final "Meet at 9:15 in the morning".
6. Punctuation word: "the car came to a full stop" → "a full stop" typed as words; "hello comma world" → "Hello, world".
7. Single-line ctx: no `\n` in any edit; "search for cats." → final edit leaves no trailing period.
8. Continuation: `leading_space = true`, `at_sentence_start = false` → first edit starts with " " and a lowercase
   ordinary word; "GitHub" keeps its capital.

Commands
9. "scratch that" alone → no edits during push; `finish` → `UndoPrevious`.
10. "done" / "stop typing" / "Nexus, send" / "Nexus stop" → no edits; `finish` → `Command`.
11. "done by friday the work is" → typing starts once "by" is agreed (diverges from every phrase).
12. "the work is done" → typed normally; `finish` → `Text`.
13. "new line" alone → held, `finish` types the line break per ctx; "we launched a new line of products" → words.
14. Consistency: every entry of `COMMAND_PHRASES` makes `typing::classify` return a non-text result **or** makes
    `clean` return `scratch_previous` / a lone break; every `typing::classify` phrase is in the list (generated check
    from a fixed list of probes).

Corrections and revisions
15. "send it to Ravi, scratch that, to Priya" with pauses, "send it to Ravi" already typed → `Revise {
    VoiceCorrection }` erasing exactly the typed characters back to the segment start, then "Send it to Priya".
16. "meet at four, no wait, five" → `Revise { VoiceCorrection }`, final "Meet at five".
17. Final from another engine differs in the last word ("Priya" → "Priyah") → `Revise { EngineChanged, erase ≤ 30 }`.
18. Final differs in the first of 12 words → `Mismatch` with the final text.
19. `decide_revision` table: user input since → `ToChip`; window changed → `ToChip`; verification `Some(false)` →
    `ToChip`; `None` + `VoiceCorrection` → `ToChip("cannot check")`; all good + `EngineChanged` over 3 words or 30
    chars → `ToChip`; all good within limits → `Allow`.

Scripts
20. Telugu stream "నాకు రేపు కాల్ చేయి" with the virama word alternating "కాల్" / "కాల" → the word is not agreed
    until two hypotheses match exactly; final text keeps the virama.
21. `norm_word` keeps U+0C4D, U+094D, U+0902; strips ASCII punctuation; lowercases Latin.

Properties (deterministic, no new crates: a small LCG for the jitter)
22. **Streaming equals batch**: for every row of `tests/fixtures/dictation_corpus.tsv` and every *clear* row of
    `docs/testing/dictation-formatting/cases.txt` whose input has no correction phrase: feed word-by-word (each
    prefix twice), then `finish(full)` → `committed == clean(full).text` and zero `Revise`. Rows with corrections:
    zero `EngineChanged`, and the end text equals `clean(full).text`.
23. **Jitter**: same rows; every other hypothesis replaces its last 1–2 words with random corpus words → no noise
    word that never appeared twice in a row is ever typed; end text equals `clean(full).text`.
24. **Look-ahead is enough**: with H − 1 instead of H, test 22 must fail on at least one row (keeps H honest), and the
    constant has a doc line naming the longest rule.

In `dictation_text.rs` (208 "Always")
25. `cases.txt` gate: clear cases passing ≥ the count today (80 of 124 per 208), and every table-A case passes.
    The count may only rise (same ratchet idea as the dead-code baseline).
26. Clean twice: `clean(clean(x).text) == clean(x).text` on the corpus rows (known exceptions listed by row with a
    reason; the list may only shrink).
27. No output ends with a space or contains a double space, on the corpus and 10,000 LCG-generated inputs.

Privacy
28. No `tracing::`/`println!` in `dictation_live.rs` formats a hypothesis, tail, committed or final text (source scan,
    as the existing typing test does).

**Mutations** (each must fail at least one test): commit without agreement (one hypothesis); H = 0; drop the command
hold; allow `EngineChanged` with user input; `norm_word` back to `is_alphanumeric` only; compare bytes instead of
characters in `erase_chars`.

### 5.5 Shadow wiring (behaviour)

* `stt_stream.rs` `emit(gen, text)`: if `typing::dictation_open()` → `dictation_live::shadow_hypothesis(gen, text,
  ctx, now)`; emit `stt:partial` with `text = committed + tail` and `stable_words = word count of committed`. A new
  `gen` replaces the shadow committer. Otherwise the existing `Stability` path is unchanged.
* `typing.rs` `sentence` / `deliver_held`: before typing, `shadow_finish(&heard.text, now)`; log one line
  `[LIVE-SHADOW] hyps=… committed=… final=… engine_rev=… voice_rev=… mismatch=… lag_p50=… ms` (numbers only). Typing
  itself is unchanged.
* `ctx` for shadow: `at_sentence_start` and `single_line` from the same reads `dictation.rs` makes (expose
  `dictation::current_ctx_hint()` returning `Ctx` without the dictionary if needed); the dictionary comes from
  `typing::dictionary(app)`.

### 5.6 Done when

* Tests 1–28 pass; the six mutations each fail a test; `cargo test --lib` green; `cargo check --features mock-wake`;
  repo hygiene, IPC, turn-end and **dead-code** gates pass with no new baseline line.
* Recorded streams: ≥ 30 Windows-voice sentences through the local `/stream` (run with
  `scripts/measure-live-captions.py`-style tooling) replayed through the committer: **0 noise words typed**, end text
  equal to batch clean-up in ≥ 95 % **[target]**, committed-word lag p50 reported.
* Owner, normal use with live captions on (about 10 min of dictation): the pill shows cleaned text during dictation;
  the log has `[LIVE-SHADOW]` lines; their summary (engine revisions per 100 sentences, mismatch rate, lag p50) is
  written into the F1 change record. **Gate for F4:** engine revisions ≤ 5 per 100 sentences and mismatch ≤ 5 %
  **[target]**; otherwise tune H / agreement depth before typing live.

### 5.7 Verify

```
cd src-tauri
cargo test --lib dictation_live
cargo test --lib dictation_text
cargo test --lib stt_stream typing
node ../scripts/dead-code-audit.mjs
node ../scripts/check-repo-hygiene.mjs
```
Then a debug build with `sttLiveCaptions` on, the local server warm, and the owner's 10-minute script.

### 5.8 Out of scope for Phase 1

Typing anything live into an app; changing the insertion path; `caret.rs` and the ghost window; starting the
sidecar for dictation; Groq/Deepgram changes; romanization; any change to `wakeword_oww.rs`, `hotkey.rs`,
`orchestrator.rs`; frontend changes; settings.

---

## 6. Decisions for the owner (merged from 205 D, 206 D1–D9, 208, 213 §8)

| # | Question | Proposal |
|---|---|---|
| O1 | Live default when a Groq key exists | `dictationLive = auto`: live whenever a local stream (or a Deepgram key) is available; Groq-only = sentence at a time with a preview in the pill. "Most accurate" selectable |
| O2 | Who decides the final text in live mode | The live source's own text is final; Groq re-decodes only when the live source fails or returns nothing on voiced audio (clip authoritative). Revisit after F6 if Groq is clearly better |
| O3 | Live typing may start the local speech server (~300 MB while dictating) | Yes, while dictating; stopped 60 s after (until F8) |
| O4 | Hands-free: NEXUS silent during a session, errors at the end | Yes (half-duplex) |
| O5 | "Nexus" required | For "send" and the language commands; not for "done", "scratch that", "new line" |
| O6 | Hold key per OS | Windows: Ctrl+Space (with a clash check against the IME shortcut); macOS: Ctrl+Option+Space **[assumed free]**; Linux: Ctrl+Space on X11, a portal shortcut on Wayland. Hands-free toggle Ctrl+Win+Space (206 D3); Escape cancels |
| O7 | Revisions in the app | Voice corrections: yes, verified. Engine changes: chip in F4, bounded in-app from F11 |
| O8 | Voice Lock for hands-free | Recommended on once enrolled; then a hands-free segment types only after the check passes |
| O9 | Corpus and machines for F6 | Owner + 3 volunteers incl. one Telugu and one Hindi speaker; an 8 GB 4-core Windows laptop, an Apple Silicon Mac, a pre-AVX2 VM |
| O10 | Languages | Dictation language setting; English letters (chat style) by default; native script on request or per language; ISO 15919 as an option |
| O11 | Hindi chat-style details ("aaunga" vs "aunga", schwa deletion) | Owner + one Hindi reader approve 200 samples in F2 |
| O12 | 208 style choices: money, units, small numbers, times without am/pm, spoken symbols | As 208 proposed: ₹500 / $40 / "2 lakh"; 5 km, 16 GB, 32°C; digits from 10; 9:30; symbols only inside addresses |
| O13 | AI clean-up | Rules by default; AI opt-in, Later (206 D2) |
| O14 | Terminals | Off by default; when on, paste only, never a line break (206 D5) |
| O15 | Diagnostic audio for dictation; caret context to the cloud | Never; off (206 D6, D7) |
| O16 | Idle end in hands-free | 30 s, with one "Still typing?" earcon/line before ending (206 D9) |
| O17 | History, learning from corrections, words on screen | Opt-in, Later |
| O18 | Unlock Groq's language for dictation (the English-only "contract" test changes) | Yes for dictation only; commands stay `en` |
| O19 | Local engine for commands too | Not yet; after F8 |

---

## 7. Risks and first measurements

| # | Risk | First measurement (phase) |
|---|---|---|
| 1 | Live typing types wrong words often enough to annoy | Shadow engine-revision and mismatch rates (F1) |
| 2 | Typed-word lag ~1.4–1.6 s feels "not live" | Lag p50 of committed words in shadow (F1); shown-text lag already ~0.8 s **[measured]** |
| 3 | Inserting many small pieces misbehaves in some apps (autocomplete, rich editors, Electron) | F3 six-app script, then F4 with live pieces |
| 4 | The real RAM total is already near the budget before dictation | F0 per-process private bytes |
| 5 | Moonshine's accuracy on Indian-English names is poor, making tier S local weak | F6 names-right per engine |
| 6 | Whisper on Telugu/Hindi: wrong script, low accuracy, translation instead of transcription | F6 (L-a); F5 keeps wrong-script text in the chip |
| 7 | Romanization reads wrong to native readers (loanwords, Hindi schwa) | F2 200-sample review per language |
| 8 | In-process engine saves too little RAM to justify the work | F6 sidecar vs `ort` private bytes; F8 stop rule |
| 9 | `ort` prebuilt binaries missing for a target, or slow without AVX2 | F6 pre-AVX2 VM; CI builds for macOS Intel / Linux arm64 |
| 10 | Echo and earcons typed in hands-free | F9 10-minute soak |
| 11 | Heat/battery in 30–60 min open-mic sessions on 4-core laptops | F6 soak CPU; F9 silent CPU ≤ 3 % |
| 12 | Clipboard restore races in slow apps | F3 WhatsApp/Electron timing; generation guard |
| 13 | Unicode `SendInput` interacts with an active Indian-language IME **[assumed risk]** | F5 live script with the Windows Telugu/Hindi keyboard enabled |
| 14 | Merge conflicts with the uncommitted capture/hotkey work | Phase 1 avoids those files; F4/F7/F9/F12 wait for that commit |

**First three measurements to take, in this order:** F0 memory and timing on this laptop (one day, no new code beyond
two log lines); F1 shadow rates and lag from Windows-voice streams (no person needed); then the owner's 10 minutes of
real dictation with captions on.
