# 05: Lessons for NEXUS and a phased plan

## 1. Where NEXUS stands (details in files 03 and 04)
- **Already has what the clones are building:**
  - Local fast commands (regex + 23 shortcuts).
  - UIA control (Ghost, `desktop_control.rs`).
  - WinRT OCR (`ocr.rs`).
  - An MCP server (`mcp_server.rs`).
  - Hiding its own windows from capture (`WDA_EXCLUDEFROMCAPTURE`).
  - The TourOverlay draw kit (11 styles).
  - Encrypted memory.
  - **Speech output.** Skydive documents none, and most clones have none.
- **Missing, and present in Skydive or the clones:**
  1. A vision fallback inside Ghost Mode (`ghost_center.rs`: "No vision/OCR path exists here.").
  2. Point-then-act: TourOverlay isn't wired to Ghost.
  3. Streaming actions while the model is still generating.
  4. Acting before the user finishes speaking (plan 199 is drafted locally, not committed).
  5. Pausing Ghost when the mouse moves, and `Esc` twice.
  6. A continuous or change-gated screen stream (Gemini Live exists, but streaming frames was unreliable).
  7. Single-use, expiring approvals, plus pixel-drift and foreground checks before clicking.

## 2. What to borrow, mapped onto NEXUS files

| # | Borrow | From (license) | NEXUS target | Why |
|---|---|---|---|---|
| B1 | **UIA numbered element list sent with the screenshot; the model clicks by number** | Abhishek764/opensky (MIT) | `ghost_center.rs` + `desktop_control.rs` + `vision.rs` | 9 ms UIA press vs 365 ms pixel click; falls back to pixels only when there's no element |
| B2 | **Label first, OCR second, VLM last** | nafisfaysal (MIT), SkydiveKit (MIT) | Ghost resolution order: UIA → `ocr.rs` → vision | 65 / 88 / 2,490 ms |
| B3 | **Local VLM pointer, Qwen3-VL 2B** (via Ollama), cloud as backup | saadkamal/opensky (MIT) | new `vision_local` provider in `vision.rs` | 7/7 targets in 1.14 s, private, no quota |
| B4 | **120 s single-use action ticket + foreground identity + pixel-drift check** before any vision click | SkydiveKit (MIT, Rust/Tauri) | new guard before `live/commands/mouse.rs` dispatch; record in `action_kernel` | Stops clicking the wrong thing after the screen changed |
| B5 | **Dual-localisation check**: ask twice, cancel if the answers disagree | Valen-Team (Apache-2.0) | vision click path, first version only | Cheap accuracy guard while the model is weak |
| B6 | **Takeover hook**: `WH_MOUSE_LL` / cursor moved >16–40 px outside our own moves pauses; resume after about 0.7 s idle; release held keys | wr-web (Apache-2.0), Abhishek764 | Ghost executor + `orbDodge` | Matches Skydive's "user input wins" |
| B7 | **`Esc` twice within 1 s = stop everything**; held-key release | all of them | `hotkey` module next to `Ctrl+Alt+X` | Standard across products now |
| B8 | **Stream actions** (incremental JSON / line DSL; run each action as it is parsed) | wr-web, walid freefall | `ghost_center.rs` compound runner (currently `" then "` split, max 5) | Big perceived speed-up |
| B9 | **Separate fast "decision" lane**: yes/no judgements (is this for me? step done? risky? plan stale?) | walid freefall (MIT) | `directed.rs` + barge classify + a new step-done check | Lets the big model plan while small calls keep it safe |
| B10 | **Early transcript at a pause, discarded if speech continues** | Abhishek764, saadkamal, Valen | `stt.rs` / `wt-dictation-live` committer / plan 199 | Starts work before end of utterance without a realtime model |
| B11 | **Parakeet TDT 0.6B v3** as a local ASR option (~0.1 s short command on CPU) | Abhishek764 / walid freefall | alongside Moonshine (2.5★) | Local STT is a weak row in the scorecard |
| B12 | **Tile-diff "UI ready" detector** (64×40 signature, 16×10 grid, changing → settling → ready) | wr-web (Apache-2.0) | `screen_tour.rs` hash cache → change-gated frames for Gemini Live | Send frames only on change; know when to act next |
| B13 | **L1 / L2 / L3 router with a 500 ms budget** | wr-web | 9Router + regex/NLU already ≈ L1/L3; add an L2 local policy later | Cost/latency tiering |
| B14 | **Always ask on controls named Send / Delete / Pay / Submit** | Abhishek764 | `action_kernel` risk tier for Ghost | Deterministic, model-independent |
| B15 | **MCP confirm that only a local click can clear** | DeskDive (MIT/Apache) | `mcp_server.rs` when it gains write tools | Coding agents can't approve their own actions |
| B16 | **Win32 layered click-through overlay per monitor** (`WS_EX_LAYERED \| WS_EX_TRANSPARENT`, tiny-skia) | colonelpanic8/freefall (MIT) | only if the WebView2 stage is too slow for live ink | Native ink with no WebView cost |
| B17 | **Virtual desktop for safe benchmarks** (1280×800 Pillow scene) | wr-web (Apache-2.0) | `examples/*_probe` harnesses | Score the vision click path without touching the real PC |
| B18 | **Usage meter that pauses at 50%** with a prompt | Skydive (behaviour, not code) | Groq 100/day limit awareness (change ee9fbdf) | Avoids the Dec 15 false-wake cascade |

Licenses: MIT and Apache-2.0 code can be copied with attribution. The **wr-web LoRA adapter is under the non-commercial Qwen Research License**, so don't ship it.

## 3. Things not to do
- **Don't build on the unofficial Skydive client approach** (colonelpanic8/freefall). It reads the ChatGPT/Codex OAuth token from `~/.codex/auth.json` and calls the undocumented `chatgpt.com/realtime/sd` and `backend-api/codex/responses`.
  - It probably conflicts with OpenAI's terms.
  - It breaks whenever the client version changes (`26.1213.1002518`).
  - It needs a $100+/month plan per user.
  - Even iCode Dive lists this as an explicit non-goal.
  - Use it only to **study** the protocol.
- **Don't promise Skydive-level speed with Gemini Live.** It's capped around 1 fps, and clones measure more than 1 s reactions vs Skydive's 502 ms. NEXUS should win on **local fast paths + UIA + speech + privacy**, not on raw video.
- **Don't stream the full desktop by default.** Cloud streaming costs about $3/hour (saadkamal estimate), and it erodes NEXUS's privacy advantage. Use change-gated, cropped and redacted frames (`screen_quick.rs` already crops and strips URLs).

## 4. Phased plan (proposed; each phase ends with live tests and a scorecard update)

**S0: Safety basics (small, do first)**
- B7 `Esc` twice, B6 takeover hook, B14 named-control always-ask.
- Done when: an `Esc` press while Ghost is running stops within 100 ms and releases held keys (live test). Mouse movement over 16 px pauses Ghost.

**S1: Ghost vision fallback**
- B1 + B2 + B4 + B5. Resolution order: UIA name → UIA numbered list + screenshot → WinRT OCR text → cloud VLM pointer. Draw a TourOverlay ring on the chosen point, wait 400 ms, then click.
- Done when: Ghost can click a canvas or custom-widget target (e.g. a Paint toolbar button, a web game button) in 8 of 10 live tries, with zero clicks on a changed screen (drift guard). The "Vision-grounded click" rating rises from 2.5 to 3.5.

**S2: Local pointer model**
- B3: Qwen3-VL 2B via Ollama, opt-in, with cloud fallback.
- Done when: p50 under 1.5 s on the owner laptop, 7 of 10 correct.

**S3: Stream actions and the decision lane**
- B8 + B9: a streaming parser in the compound runner, plus a small yes/no "step done / risky / for me" lane.
- Done when: a 3-step command's first action starts before the model finishes the plan (logged `[LAT]`).

**S4: Act while speaking (plan 199)**
- B10 + B11: early transcript at a pause, routed to the fast lane, discarded on resume. Parakeet as an option.
- Done when: "open notepad and type hello" starts opening Notepad before the utterance ends, in a live test.

**S5: Change-gated live vision**
- B12: send frames to Gemini Live only on UI change, cropped and redacted. Live annotations go through TourOverlay.
- Done when: a live question about a video or animation is answered correctly with no more than 1 frame per second sent.

**Later:** B13 L2 local policy; B15 MCP write tools; B16 native overlay; B17 virtual desktop benchmark.

## 5. Positioning
NEXUS's pitch against Skydive, from the evidence:
- It **runs on Windows today.**
- It **talks back.**
- It's **free / BYOK with no hourly limit.**
- It **works in the background** (watchers, digest, Telegram).
- It **supervises coding agents.**
- It **keeps your screen private** (crop and redact before anything leaves).
- After S1, it also **clicks anything on screen.**
