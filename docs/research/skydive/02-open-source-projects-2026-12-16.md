# 02: Open-source Skydive alternatives, project by project

Everything here comes from each project's README and docs, read on 2026-12-16. **No source code was read.** Star counts are from that day and change quickly. "Windows reuse" notes what NEXUS (Rust/Tauri, Windows) could borrow.

GitHub search for `skydive openai` returned 115 repositories; only page 1 was read. The 12 below are the ones with real substance.

---

## 1. walidboulanouar/freefall ("Freefall"): the best-known one
- **Stats:** MIT · about 11.1k stars / 2.0k forks (its site says "1,200+ stars on day one"; the numbers conflict) · 41 commits.
- **Platform:** macOS 14+. Windows MSI and Linux AppImage are "preview" and unsigned.
- **Origin:** "built in about 30 minutes on launch night, using Skydive itself." The README documents no reverse-engineering method.
- **Architecture:** a Swift/SwiftUI app (`app/`) plus a Python "brain" (`src/freefall`, Python 3.11+). The brain runs as a WebSocket server at `ws://127.0.0.1:8765/v1/session` (`freefall serve`) and holds the planner, decision model, safety gate and task list. There are no vendor SDKs; every provider is a thin HTTP client.
- **Screen:** ScreenCaptureKit. It sends only frames that changed, downscaled and timestamped. `--exclude-app <bundle id>`. Private mode captures only the chosen app and blacks out the rest. Live mode sends about 1 fps while you talk.
- **Voice:** push-to-talk on `Ctrl+Space`.
  - STT options: `openai:gpt-4o-mini-transcribe` (default), `deepseek:asr`, `gemini:*`.
  - On-device via ONNX Runtime: `parakeet:v3` (about 670 MB, recommended), `canary:180m-flash`, `whisper:small|turbo`, and `whisper-local` (a whisper.cpp server bound to loopback).
  - Spoken replies are optional and off by default.
- **How it "acts before you finish":**
  1. The screen is always streamed, so the planner never waits for a capture.
  2. The planner streams **one command per line**, and each line runs as it arrives.
  3. A **decision model** answers typed yes/no questions in parallel: "is this speech for me?", "is the step done?", "is this risky?", "is the plan stale?"
  4. Live mode makes tool calls while you're still speaking.
  - Instant local commands (scroll, tab, zoom, press, click, type, open, "again") take about 1 ms with no model call.
- **Decision-model backends:** `openai:gpt-6-luna` (Decisions API), `structured:<provider>`, `jev`, `nemotron` (Nemotron 3.5 Decision 8B on your own vLLM), or `local` heuristics.
  - Single-run claim: 5 typed judgements in 736 ms, vs 2,619 ms to first text on the Responses API.
- **Providers:** `openai`, `openai-realtime`, `anthropic`, `gemini`, `gemini-live`, `gemini-computer-use`, `openrouter`, `deepseek`, `ollama`, `lmstudio`, `vllm`, `openai-compatible`.
  - Also `chatgpt` (runs the Codex CLI locked down to one tool, so no API key is needed) and `fake:demo`.
- **MCP:** `freefall mcp` (stdio) or `--http 127.0.0.1:8766` with a bearer token. It exposes 8 tools: `freefall_observe`, `run_task`, `task_status`, `tasks`, `act`, `decide`, `point`, `stop`, `set_mode`. Without the app connected it captures the screen itself, but only in dry-run.
- **Overlay:** a companion cursor (Idle / Listening / Thinking / Working / Paused / Error / Done). Guide mode inks point, circle, arrow and highlight. Accessibility elements can be referenced as `#N` and are re-checked just before acting.
- **Modes:**
  - Dry-run.
  - **Background:** acts through Accessibility on the target app only, without moving your pointer.
  - **Drive:** real mouse and keyboard; must be enabled in settings.
  - **Guide:** points only.
- **Safety:** confirms before send, delete, pay or entering credentials. `Esc` twice stops and releases held keys. Your input interrupts Drive. Secure fields are never read. No telemetry. Local JSONL timing logs (six clocks) can be replayed with `freefall replay` / `bench`.
- **Pointer lane:** the Dexter-1 VLA on your own server; about 0.95 s per step on an M1 Pro, about 0.13 s estimated on a 4090.
- **Limits:** Live mode is a preview, and the OpenAI Realtime backend hasn't run against the live API. Background mode is tested only against a fixture app. Not notarized.
- **Windows reuse:**
  - The **decision model as a separate fast lane** (yes/no judgements while the big planner streams).
  - **Running each line as it streams.**
  - Background (accessibility-only) mode vs Drive mode.
  - The MCP tool set.

## 2. wr-web/openskydive ("OpenSkydive"): the deepest teardown, and Windows-first
- **Stats:** Apache-2.0 (its LoRA adapter is under the non-commercial Qwen Research License) · 9 stars · 119 commits · last commit 2026-12-16.
- **Teardown:** `docs/REVERSE_ENGINEERING.md` is summarised in file 01 §2.
- **Architecture:** an Electron/React/TS desktop client (`desktop/`) plus a Python 3.10+ daemon (`openskydive/`, aiohttp, SQLite WAL) plus an inference gateway.
  - Ports: daemon `127.0.0.1:9998`, gateway `:9999`, SGLang `:30000`, vLLM `:8000`.
  - Client ↔ daemon: `WS /ws` plus `/ws/audio` (16 kHz PCM16).
  - Gateway protocol `openskydive.gateway.v1` (`/gateway/v1/ws`): hello/welcome, `session.create` (step|realtime), frame, binary audio, `turn.request|cancel`, `action.result`. Coordinates on the downlink are in **norm1000**.
- **Windows stack:**
  - Capture: **DXGI via `dxcam`**, with `mss` and Pillow as fallbacks.
  - Input: **Win32 `SendInput`**.
  - Takeover: a **`WH_MOUSE_LL` hook** detects the user.
  - `EnumWindows`, a Tk overlay, and an Esc watcher.
  - ASR: sherpa-onnx SenseVoice-Small / Paraformer, plus Silero VAD.
- **Loop:** capture → PlanContext → streaming provider → **incremental JSON action parser** → `TwoTierSafety.assess()` → confirm / execute / ask / done. Actions run while the model is still generating.
  - Actions: `click`, `double_click`, `right_click`, `move`, `drag`, `scroll`, `type`, `key`, `wait`, `annotate` (circle|arrow|rect|highlight|text, ttl), `ask`, `done`, `noop`.
- **Three tiers (`tiers.py`):**
  - **L1 fast gate:** tile diff, keyframes, UI-ready detection; decides wait / continue / cancel.
  - **L2 local policy:** target ≤500 ms; Qwen2.5-Omni LoRA with a compact DSL.
  - **L3 large external model:** used on complexity, failure or timeout. If L2's first token times out, it falls back to L3.
- **Streaming vision (`streaming.py`):** a 64×40 grayscale signature and a 16×10 tile grid. UI state moves initial → changing → settling → ready. Keeps a ring of 3 keyframes. Capture at 1–30 fps.
- **Models:**
  - **Omni-VLA LoRA on Qwen2.5-Omni-3B** (r=16, α=32; audio and vision towers frozen). `huggingface.co/rui232/openskydive-omni-3b-lora-v2`.
  - Next-action exact match went from 8.3% to 95.8% (23/24); closed loop from 0/8 to 7/8. This was on its own virtual desktop, a small held-out set. VideoCUA exact match is only 6.2%.
  - The compact DSL runs at 218–304 ms per call on vLLM.
  - Grounding: Holo 0.8B / "Grounding Head v5 524K".
  - Training data: VideoCUA, GroundCUA, NightWatch, AgentNet, OpenCUA, ProCUA-SFT.
- **Safety (`SAFETY.md`):**
  - **Tier 1** is a regex and label policy with categories: catastrophic (blocked), destructive, external, financial, system, sensitive_app.
  - **Tier 2** is a text-only reasoning monitor (8 s timeout) returning `{decision: allow|confirm|block}`. When the two tiers disagree, the stricter wins (block > confirm > allow); Tier 2 can never loosen Tier 1.
  - **Interrupts:** a mouse move over 16 px pauses (resumes after about 0.7 s idle); `Esc` twice; `Ctrl+Shift+X`.
- **Virtual desktop:** a 1280×800 Pillow-rendered desktop (Notes, Files, Messages, Photos) used for demos and benchmarks, so it needs no keys.
- **Stated gaps:**
  - It uses WebSocket + JPEG instead of WebRTC.
  - No true omni audio+video token streaming.
  - **No Windows UIA yet.**
  - No biometric approval.
  - Small models misclick.
- **Windows reuse:**
  - **dxcam / DXGI, SendInput, the WH_MOUSE_LL takeover hook.**
  - The three-tier L1/L2/L3 router.
  - The tile-diff "UI ready" detector.
  - The block > confirm > allow safety rule.
  - The virtual desktop for testing without risk.

## 3. colonelpanic8/freefall: an unofficial native **Rust** client that talks to the real Skydive
- **Stats:** MIT · 46 stars · Rust (edition 2024) plus a Kotlin Android app · Linux, Windows, Android.
- **What it does:** connects to the real Skydive service at `https://chatgpt.com/realtime/sd` using **your** Codex sign-in. The protocol is in file 01 §3.
- **Windows stack:**
  - Capture: DXGI/GDI (with cursor), multi-monitor.
  - Input: **`enigo` (SendInput)**.
  - Overlay: a **native Win32 layered window per monitor** (`WS_EX_LAYERED | WS_EX_TRANSPARENT`), drawn with `tiny-skia` and `cosmic-text`.
  - Audio: **`cpal` WASAPI**, with WASAPI loopback for system audio.
- **Wake word:** an offline streaming **Zipformer keyword spotter on `tract-onnx`** ("hey freefall" / "stop freefall", about 17 MB, SHA-256 checked).
- **Process split:** `freefall.exe` plus `freefall-rtc.exe`, framed as length-prefixed JSON + JPEG in and JSON lines out. Needs a `webrtc-sctp` patch (`reserve-stream-zero.patch`, webrtc-rs 0.17.4).
- **Parent planner (optional):** tools `set_directive`, `message_skydive`, `wait_for_update`, `ask_user`, `finish_task`.
- **Safety:** `Esc` twice; Allow/Deny confirmations, and headless runs fail closed.
- **Warnings it gives:** "Unofficial client", undocumented service, Skydive-enabled Codex account required, uses your quota.
- **Windows reuse:** the overlay recipe, cpal, and the tract-onnx keyword spotter (NEXUS already uses tract for openWakeWord). **Don't ship its token reuse**; see file 05.

## 4. weishuyue/SkydiveKit: **Rust + Tauri on Windows** (closest to NEXUS's stack)
- **Stats:** MIT · 26 stars · v0.3.1 · Windows x64 (unsigned preview) plus a browser playground.
- **Capture:** the visible part of the **foreground client area** on one monitor, in physical pixels (`src-tauri/src/desktop/win.rs`). No clipboard.
- **Actions:** left click, text (≤512 characters), Tab/Enter/Escape/Backspace/arrows, vertical scroll. Rust validates the shape, bounds and allowed keys.
- **Loop:** one structured action per fresh image.
  - **Single-use ticket that expires 120 s after capture**; dispatch consumes it.
  - **Foreground identity check** before dispatch: window handle, process, title, rectangle, and no covering window.
  - **Pixel-drift check:** any change within 24 px of the target is rejected; elsewhere one changed box up to 3×40 px is tolerated (a blinking caret).
  - A readback screenshot follows each action.
- **Providers:**
  - Local commands (a Rust parser, no model).
  - **Find text** via **Windows OCR** (needs an OCR language pack).
  - Ollama `qwen3-vl:4b`; DeepSeek Flash; OpenAI Responses with `store:false`.
- **Takeover:** mouse movement or `Esc`; holding `Esc` through a countdown cancels.
- **Latency:** one live trial took 19.4 s. "We have no head-to-head speed or accuracy results."
- **Windows reuse (highest):**
  - The **ticket + drift + foreground-identity** safety pattern, as a direct guard for NEXUS Ghost vision clicks.
  - The Windows OCR controller.
  - Read `src-tauri/src/desktop/win.rs`, `vision.rs`, `lib.rs`.

## 5. lymvista/DeskDive: native **Rust**, 16 MB single binary
- **Stats:** MIT OR Apache-2.0 · 157 stars · v0.2.0 · Linux X11 tested; Windows/macOS present, Wayland behind a feature flag.
- **Measured** on Linux X11 with an i9-14900KF and RTX 4090:
  - Capture: 5.74 ms p50 / 8.71 ms p95 (MIT-SHM).
  - Focus check: 2.3 µs.
  - 20-step GUI loop: 49 ms per step.
  - HUD Stop acknowledgement: 10.7 ms.
  - Dexter pointer step: 24.8 ms.
  - VLX verification: 404 ms.
  - DeepSeek time to first token: 1.36 s.
  - Gemini first audio: 2.4–3.0 s.
- **Voice:** Gemini 4 Live (16 kHz in / 24 kHz out), OpenAI-compatible STT, local Whisper.
- **Models:** DeepSeek, Gemini Live, Ollama, OpenAI-compatible, `SteelmanLabs/Dexter-1-0.8B`, `omlab/VLX-Decide-1.0-2B`.
- **Safety:** mouse movement past a deadband pauses; `Esc` twice; destructive clicks go to **Reviewing behind a local Confirm button that MCP cannot clear**.
- **MCP:** `deskdive mcp` (stdio JSON-RPC) and `--print-config`, plus `skills/deskdive/SKILL.md`, `doctor --json`, `bench --json`.
- **Windows reuse:**
  - A confirm gate that only a local click can clear. Apply this to NEXUS's `mcp_server.rs`.
  - The doctor/bench JSON pattern.
  - A latency budget to aim for.

## 6. Valen-Team/open-skydive ("Open Skydive")
- **Stats:** Apache-2.0 · 99 stars · v0.4.0 · Electron (Node 22).
- **Platforms:** macOS DMG (ad hoc), Windows EXE (**"not tested on Windows"**), Linux deb (X11 only).
- **Perception:** screenshots → DeepSeek vision. **Local Tesseract OCR** for labels.
- **Dual mode:** asks the model again to localise the target on the same screenshot, and **cancels the click if the two answers disagree**.
- **Voice:** local streaming ASR (134 MB pack, English and Mandarin). A stable clause can start a step while you keep talking. **A newer request cancels the queued actions.**
- **Overlay:** click-through, drawing labels, ellipses, rects, arrows and paths. Guide mode refuses any action.
- **Safety:** clicks, text, keys and drags are reviewed by default. Pointer movement pauses. `Esc` once interrupts; `Esc` twice exits. Stop invalidates outstanding approvals.
- **MCP:** `docs/mcp.md` (Claude Code / Codex / Cursor).
- **Teardown:** `docs/observations.md` (see file 01).
- **Windows reuse:** the **Dual-mode second-opinion click check**, and cancel-on-new-utterance.

## 7. Abhishek764/opensky ("OpenSky"): **Windows is the primary target**, with a documented UIA design
- **Stats:** MIT · 24 stars · a Python engine (`src/opensky`) plus an Electron shell, talking over **JSON lines on stdin/stdout** (`opensky engine`).
- **Windows stack:**
  - Capture: `mss`.
  - Input: `pyautogui` plus `pynput`.
  - **Per-monitor DPI awareness.**
  - **Its own windows are hidden from its screenshots** (probably `SetWindowDisplayAffinity`).
  - **UI Automation:** a numbered list of buttons, fields, links, tabs and menus is sent with each screenshot, and **the model clicks by number**. Measured at **9 ms per UIA press vs 365 ms per mouse click**. Password fields are never read.
- **Screen:** a JPEG at 1280 px wide (about 70 ms / 140 KB at 1080p, vs PNG 210 ms / 450 KB). Waits for the screen to settle (up to 1.5 s). An optional coordinate grid overlay. Coordinates map as `real_x = monitor_left + image_x × scale`.
- **Voice:**
  - **Parakeet TDT 0.6B v3** locally, about 0.1 s for a short command on a laptop CPU (vs Whisper base.en at 0.55 s).
  - **Early transcription at a pause, discarded and re-run if you keep talking.**
  - Optional "Sky" wake word, and a cloud STT fallback.
- **Providers:** any OpenAI-compatible endpoint with vision + tools (OpenAI, Anthropic, Gemini, xAI, Groq, Mistral, Together, OpenRouter, Ollama, LM Studio). Also **`chatgpt` via a warm Codex app-server**, `opencode` and `gemini-cli`.
- **Safety:**
  - A review is triggered when the model flags `sensitive:true`, on destructive shortcuts, when opening executables, or on shell-destructive text.
  - **Controls named Send / Delete / Pay / Submit always ask.**
  - Takeover: the cursor outside its own moves by more than 40 px. Corner failsafe. `Esc` twice.
- **Latency:** local shortcuts about 1 ms; a named-control press 80–150 ms; a model step 4–5 s.
- **Windows reuse (very high):**
  - **The numbered UIA list next to the screenshot.** NEXUS already has UIA in `desktop_control.rs`, so it only needs to send the list along with the vision frame.
  - Always-ask on Send/Delete/Pay/Submit.
  - Parakeet plus the early-transcript pattern.
  - DPI awareness and hiding its own windows from capture (NEXUS already has `WDA_EXCLUDEFROMCAPTURE`).

## 8. saadkamal/opensky ("Opensky"): the most polished UX
- **Stats:** MIT · 1.4k stars / 254 forks · v0.7.0 · Electron (Node 24) · signed Mac (notarized) and Windows builds.
- **Windows:** "can't control elevated windows". The capture and input APIs aren't documented (they're in `app/`).
- **Local command router:** scroll, click, type, press, label, screenshot, record (1–15 s WebM), open. **"scroll down" takes 266 ms median from end of speech to first changed pixels** (M3 Max).
- **"Point to"** checks the active window locally before sending any screenshot.
- **Voice:** whisper.cpp as a localhost server on `:8178` (base 148 MB / small 488 MB). Early transcription during pauses. Fast modes cut the end-of-command pause from 360 to 260 ms.
- **Providers:** ChatGPT via Codex sign-in, Gemini Live (AI Studio/OpenRouter), OpenAI Realtime `gpt-realtime-2.1`, OpenRouter, DeepSeek, Vercel AI Gateway, OpenAI-compatible, Ollama `qwen3-vl:2b-instruct`, MiniCPM-o 4.5 Live.
- **Author's measurements (via 36Kr):**
  - Point-to accuracy: Qwen3-VL 2B 7/7 in 1.14 s; 4B 2.33 s; 8B 4.94 s; Gemma 3 4B 1/7.
  - Gemini Live: 1.16–1.31 s to first action.
  - **About $3.08/hour** for full-screen streaming to a cloud realtime model.
  - Takeover on mouse movement over 6 px.
- **Safety:** Allow once / Cancel. `Esc` stops. **Warns that Live modes share the mic and screen even when you're silent.**
- **Windows reuse:**
  - **Qwen3-VL 2B as a local pointer** (7/7 in 1.14 s), a strong candidate for NEXUS's vision fallback.
  - The local-first "point to".
  - The 260 ms end-of-command pause.

## 9. icodehq/icode-dive ("iCode Dive"): voice harness for coding agents
- **Stats:** Apache-2.0 · 441 stars · v0.1.1 · a **Go sidecar** plus Electron/React, over JSON-RPC 2.0 NDJSON on stdio.
- **Voice:** hold `Ctrl+Shift+Space`. 16 kHz PCM16 via AudioWorklet, energy VAD, whisper.cpp server fetched with a pinned SHA-256.
- **What it drives:** Claude Code, Codex, OpenCode, Pi. Captures the active window only; its own UI is excluded from screenshots.
- **Safety:**
  - dry-run / review / auto modes; a **Confirm Pill** with countdown; `Esc` twice.
  - Action and rate limits.
  - Guards against no-change, repeated calls and repeated clicks.
  - Single-use approval IDs.
  - Keys stored with **DPAPI** on Windows.
- **Non-goal it states:** "reverse-engineering closed services or reusing private OAuth tokens."
- **Windows reuse:** the loop guards and single-use approvals. This is the closest overlap with NEXUS's Agent Island, so it's a **competitor to watch**.

## 10. zicojiao/opendive ("OpenDive"): Swift, macOS 14+, prototype
- **Tool:** a single `computer(commands)` tool with a grammar close to Skydive's:
  - Movement and input: `open`, `url`, `move X,Y [fast|balanced|deliberate]`, `click [btn] [N]`, `drag`, `hold`/`release`, `scroll`, `type`, `press`, `wait`, `display`.
  - Safety: `confirm MS X,Y TEXT` (a cancellable countdown).
  - Drawing: `rect`/`line`/`arrow`/`circle`/`label`.
  - Status: `say`, `done`.
  - Coordinates on a **0–1000 grid**.
- **Model:** Gemini Live (`gemini-4-live`), captions by default.
- **Reuse:** a reference grammar if NEXUS adopts a line DSL.

## 11. Steelman-Labs/open-skydive: Python + MLX, Apple silicon only
- Tap right Option to talk. STT: Parakeet / GigaAM / Whisper (MLX). A planner via the Responses API, plus the **Dexter-1 0.8B VLA** for mouse actions (about 700 ms or more over the WebSocket).
- **Reuse:** the planner + small VLA executor split.

## 12. nafisfaysal/OpenSkydive: Swift, macOS 14+
- **Capture:** ScreenCaptureKit, up to 6 fps, keeping only the newest frame.
- **Grounding:** AX focus + roles (capped at 24 labels / 45 ms), plus **Apple Vision OCR** numbered labels.
- **Measured** on an M4 Pro:
  - "Click Star" via labels: **65 ms**; via OCR: 88 ms.
  - Qwen + Dexter: 2.49 s.
  - Hold-to-talk STT: 104 ms.
  - Cold start: 14.6 s.
- **Modes:** Guide / Review / Assist; 12-step limit.
- **Reuse:** **label first, vision only as a fallback** (65 ms vs 2.5 s), and its latency method (`Latency.swift`).

---

## Patterns that appear in almost every project
1. **Local command router first** (about 1 ms): scroll, click, type, press, open. NEXUS already has this (regex + shortcuts).
2. **Accessibility / OCR labels before vision:** 9–88 ms vs seconds. NEXUS has UIA and WinRT OCR but doesn't pair them with vision yet.
3. **Stream actions as the model writes them**, line by line or with an incremental JSON parser.
4. **Early transcription at a pause, discarded if the user keeps talking.**
5. **Takeover when the mouse moves more than 6–40 px; `Esc` twice stops; held keys are released.**
6. **Always confirm sending, deleting, paying or entering credentials.** Single-use approvals that expire.
7. **Hide your own UI from capture.**
8. **Expose an MCP server** so coding agents can drive the computer.
9. **Nobody matches Skydive's 30 fps omni stream.** Gemini Live is about 1 fps and the clones react in more than 1 s, vs Skydive's 502 ms.
