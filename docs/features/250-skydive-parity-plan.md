# 250: Skydive parity: reuse the open-source code, then go further (plan, 2026-12-16)

## Status
- **P0 + P1 built** (change 249, branch `feat/skydive-parity`, PR 103). Not run live yet.
- **P2 built** (change 250, branch `feat/skydive-p2`, stacked on P1). Run live through the test harness; not yet by voice in the app.
  - Ghost's fallback order is: a looser accessible-name match (with rects), then OCR, then the vision model, cross-checked against both.
  - Each click shows the ring for 400 ms, then checks drift, the foreground window and the floor rule, then presses.
  - Live, outside the app: 10 of 10 Verified clicks on the canvas fixture, 0 wrong clicks; an off-by-one landing at 200 % scaling was found and fixed (`mouse::move_exact`).
  - Changes from the plan: the numbered UIA list is used as a cross-check signal rather than sent to the model as numbered choices (no prompt change), and freefall's UIA reader was not vendored because NEXUS's `screen::list_actionables` already returns names with rects.
- **P3 built** (change 251, branch `feat/skydive-p3`, stacked on P2). It adds the local pointer (Qwen3-VL 2B through Ollama, opt-in `localPointer`, loopback only), asked before the cloud and checked against the screen in the same way. Accuracy is not measured: Ollama is not installed here.
- **P4 + P5 + P6 built** (change 252, commit `be5ca62` on `feat/skydive-p4`, stacked on P3). All opt-in (`ghostPlanner`, `actWhileSpeaking`). Not run live.
  - Changes from the plan: P5 starts only `open <app>` early; P6 keeps Gemini Live frames on demand (realtime video frames got no answer live) and adds a settle-wait between planner steps.
  - P5 live test (2026-12-19, change 260): **not passed**, 0 of 10 early starts on battery. Stays off. P4 and P6 not run live yet.
- **Changes from the original plan:**
  - The freefall `ff_win` vendor crate (UIA reader, `#N` re-check) moves to **P2**, where it is first used. P0 copied only what P1 uses, plus the SkydiveKit ticket and drift check (with their tests) that P2 needs.
  - "Always ask" on Send/Delete/Pay is a **refusal** for now ("I'll leave that press to you"), matching Ghost Mode's existing rule. Asking by voice comes with P2's point-then-click ring.

## Context
OpenAI Skydive (released 2026-12-14, macOS only) lets a model drive the desktop from a live screen stream while the user talks. Within 48 hours, 12 open-source clones appeared. The research on branch `skydive` (`docs/research/skydive/`) found that NEXUS leads on voice output, watchers, coding agents, privacy, cost and Windows support. It falls behind on four things: clicking anything on screen, point-then-act, acting while the user is still speaking, and taking control back.

The user wants these gaps closed **by copying the clones' working code (MIT or Apache-2.0) and improving it, not by rewriting it from scratch**. New code should be written only for things no clone does well. The result should be measured against the clones.

I read the actual source of 8 repositories through `gh api`, pinned to the commit SHAs below. The NEXUS code map comes from an Explore pass over `A:\NEXUS\NEXUS`.

## Summary of the research docs (01–06)
- **01, how Skydive works:** GPT-6.1 Terra receives continuous H.264 video and Opus audio over WebRTC. Commands travel back over a JSON data channel as a small line language (`move X,Y`, `click`, `type`, `confirm`, `box`, `label`…), carrying pixel coordinates and freshness stamps. Accessibility (AX) trees are used alongside the pixels. Client-side safety covers sensitive-app lists, physical-input takeover, double-Esc stop and Touch ID confirmation; heavy classifiers run on the server. Measured response is 502 ms to first click, against more than 1 s for the clones.
- **02/03, the 12 clones:** most share the same pattern. A local command router (~1 ms), then accessibility or OCR labels (9–88 ms), then a vision model (1–2.5 s). Actions are streamed as they are parsed, with early transcripts, mouse takeover, double-Esc, confirmation before send/delete/pay, the clone hidden from its own captures, and an MCP server.
- **04, scorecard:** NEXUS averages 3.04★; Skydive is estimated at about 3.8★ on the rows it covers. The largest gaps are acting while you talk (−5), setup, end-of-speech detection, live screen understanding, clicking anything, draw-then-act, and breadth of apps.
- **05, plan sketch:** phases S0–S5, plus a list of things not to do. Don't reuse ChatGPT tokens through the unofficial `colonelpanic8/freefall` client. Don't promise Skydive-level speed through Gemini Live. Don't stream the full desktop by default.
- **06, audit:** the earlier Antigravity report holds up overall. A few claims were overstated (no official pricing; "no TTS" is an inference, not documented).

## Findings that change the original S0–S5 plan
1. **`walidboulanouar/freefall` already contains MIT-licensed Rust** under `clients/windows`, `clients/core` and `clients/brain/{lines,gate}` (commit `30085234`). That covers UIA with pointer-free pattern actions, `#N` element re-checks, tagged SendInput with low-level hooks, the double-Esc kill switch, Windows.Graphics.Capture, the line parser, and safety rules backed by a parity test. **We vendor this instead of porting Python.**
2. **Takeover was removed from NEXUS on 2026-09-27 after two live misfires** (`ghost.rs:4-18`, `:378-393`). The likely cause was that NEXUS could not tell its own injected input from the user's. The freefall and SkydiveKit fix is an exact `dwExtraInfo` tag on everything NEXUS injects, with any untagged event counted as the user. Takeover therefore comes back **opt-in, armed only while Ghost is acting**, with a replay test of the two misfire scenarios before it can be switched on.
3. **The vision click already exists in NEXUS**, at `orchestrator::run_click_element` (~L10375) using `vision::locate_with_fallback`. It just isn't on the Ghost path (`ghost_center.rs:3`). `screen::list_actionables()` (`screen.rs:148`) already returns UIA elements with rects. `ghost::point_at_target` exists but nothing calls it.
4. **There are bugs in the clones that we fix as we copy:**
   - freefall's double-Esc only works while its own window has focus. Ours will be a global hook.
   - DeskDive's local-only Confirm can be pressed by an injected click, and its point clicks skip review. We reject injected input on the confirm control and classify point clicks by the UIA name under the point.
   - SkydiveKit's occlusion check counts our own click-through overlay as a covering window, and its drift check fails on any animation. We skip our own and `WS_EX_TRANSPARENT` windows and mask regions that are already animating.

## What we copy (with attribution) and from where

| Piece | Source (license, SHA) | Into NEXUS | Changes we make |
|---|---|---|---|
| UIA reader + pattern actions + `#N` re-check (±1 px, role/name) | freefall `clients/windows/src/win/{ax,uia}.rs`, `clients/core/src/session.rs` L531-599 (MIT, `30085234`) | new workspace crate `src-tauri/vendor/ff_win` (own `windows-sys` version; NEXUS stays on `windows` 0.36) | Key element identity on UIA `RuntimeId` so `#N` survives scrolling |
| Tagged SendInput + WH_MOUSE_LL/WH_KEYBOARD_LL hook thread + double-Esc | freefall `clients/windows/src/hooks.rs`, `clients/core/src/safety.rs` (MIT); DeskDive `desktop/win32/input.rs` (MIT) | new `src-tauri/src/ghost_guard.rs`; hook into `hotkey.rs` next to Ctrl+Alt+X | Make it global; release held keys and buttons on stop; reuse the "NXCP"-style tag from `copilot_hook` |
| Single-use 120 s action ticket | SkydiveKit `src-tauri/src/lib.rs` L57-159 + tests (MIT, `100c7473`) | `src-tauri/src/ghost_ticket.rs` | Release the lock before SendInput; random ticket IDs; typed errors |
| Foreground identity / input owner / occlusion / pixel drift | SkydiveKit `desktop/win.rs`, `desktop.rs` L56-129, `ffi.rs` (MIT) | `ghost_ticket.rs` checks, called before `mouse::click_at_checked` | Skip own and transparent windows; noise threshold and mask for animating areas; raw BGRA, no PNG |
| OCR "find text" matcher | SkydiveKit `ocr.rs` L25-111 (MIT) | extend `ocr.rs` (we already have the WinRT path) | Tile images above 2,600 px; return every match with its box |
| Line grammar + parser + StreamGuard | freefall `clients/brain/lines` (Rust, MIT); `brain/stream_guard.py` (port, ~120 lines) | `ghost_center.rs` compound runner | Run lines as they arrive; start the risk check for each line as soon as it is parsed |
| Safety gate + normalizer + floor rule | freefall `clients/brain/gate` (Rust) + `decide/local.py` normalizer; opensky (Abhishek) named-control regex; openskydive `SENSITIVE_APP_PATTERN`, block>confirm>allow | new risk tier in `action_kernel` for Ghost steps | Classify by the UIA name **under the click point**, not the model's label |
| Screen-change detector + settle timing | openskydive `streaming.py` L66-231 (Apache-2.0, `2ca2fcf0`); opensky `tools.py` settle constants | `vision.rs`/`screen_quick.rs` change gate for Gemini Live and post-action settle | Mask the cursor and caret; feed it UIA events (see below) |
| Versioned early transcript + adaptive noise VAD | opensky `voice.py` L40-129, `engine.py` L355-381 (MIT) | `stt_stream.rs` (partials already exist) + `wakeword_oww.rs` endpointer | Use the Silero VAD and Smart Turn we already have, not energy-only detection |
| Stable-clause start (140 ms) + cancel on new speech | Valen `desktop/voice-flow.mjs` (Apache-2.0, `41af203f`) | orchestrator turn start | English-first veto words; CancellationToken checked after every await |
| Decision lane (is this for me / step done / risky / plan stale) | freefall `decide/` contract + thresholds (MIT) | `directed.rs` + new `decide.rs` | Fail closed; local heuristics offline |
| Six-clock JSONL timing + replay | freefall `clock.py` (MIT) | `ghost_timing.rs` → `docs/testing/runs/` | — |
| Local pointer (Qwen3-VL 2B via Ollama) prompt + parser | saadkamal `app/local-vision.js` L75-95, L229-233 (MIT) | new provider in `vision::locate_with_fallback` | Opt-in; check the model card licence before documenting it |

**Not copied:** freefall `auth.rs`/Codex planner/`/realtime/sd` (ChatGPT token reuse). openskydive LoRA adapters (Qwen Research License, non-commercial). The k2-fsa KWS and Parakeet weights stay out until their licences are checked.

**Attribution:** each copied file keeps an upstream header (repository, path, SHA, licence, "modified by NEXUS"). Each source gets a row in `THIRD_PARTY_NOTICES.md` in the same change. Apache-2.0 sources keep their NOTICE text and a changed-files statement.

## New features no clone does well (built ourselves, to compare against)
1. **Grounding that cross-checks different signals.** Agree UIA rect, OCR box and VLM point, with a tolerance scaled to the target's size. Valen asks the same model twice, so its two answers share the same mistakes.
2. **UIA events for "something changed / step done"** (FocusChanged, StructureChanged, window opened), as well as pixel diffs. Nobody subscribes to these.
3. **Checking results from data, not pixels.** Read `ValuePattern` back after typing and the toggle/expand state after an action. This extends `desktop_control::verify()`.
4. **Undo journal for Ghost steps**, reusing the Action Kernel undo (prior field value, clipboard, window placement).
5. **Elevation and secure-desktop detection.** Report "that window is running as admin" instead of failing silently.
6. **Speaking each risky step and confirming by voice** (Voice Lock + `UserVoice` origin). No clone talks back.

## Phases (each ends with a live test plus `node scripts/feature-ratings.mjs set …`)

**P0: Vendor and attribute (½ day).** Add the `ff_win` vendor crate and copied files with headers and `THIRD_PARTY_NOTICES.md` rows. Confirm that `cargo build` and the edition-2024 toolchain work (freefall needs Rust 1.85+). Add the six-clock timing log.

**P1: Safety basics (S0).** `ghost_guard.rs`: global double-Esc within 1 s, which stops Ghost, TTS and the orchestrator and releases held keys. Tagged injection plus opt-in takeover (deadband 16 px, never auto-resume, armed only while Ghost acts). Named-control always-ask plus the floor rule in `action_kernel`.
- Done when: double-Esc stops a running 5-step Ghost task in under 100 ms (from the `[LAT]` log), and replaying the two September misfire scenarios produces zero false pauses.

**P2: Ghost vision fallback + point-then-click (S1).** `ghost_center::run_query` order is: learned/UIA name, then numbered UIA list (`list_actionables` + ff `#N`), then OCR matcher, then `locate_with_fallback`, then cross-signal agreement. Then issue a ticket, check drift and identity, draw a ring through `ghost::point_at_target` (wiring up the dead code), wait 400 ms, and click.
- Done when: a Paint toolbar button and a canvas web-game button are clicked correctly in 8 of 10 live tries, with 0 clicks after the screen has changed. "Vision-grounded click" rating goes from 2.5 to 3.5.

**P3: Local pointer (S2).** Qwen3-VL 2B through Ollama, opt-in, with cloud fallback.
- Done when: p50 is under 1.5 s and 7 of 10 points are correct on the owner laptop.

**P4: Streamed actions + decision lane (S3).** Line parser and StreamGuard in the compound runner; the 5-step cap stays for spoken " then " commands. Parallel risk check per line. Step-done comes from UIA events plus ValuePattern readback.
- Done when: the first action of a 3-step command starts before the plan has finished streaming, as shown in `[LAT]`.

**P5: Act while speaking (S4, the −5 gap).** Versioned early transcript at a pause, the stable-clause gate, and cancellation on new speech.
- Done when: in a live run of "open notepad and type hello", Notepad starts opening before the utterance ends.

**P6: Change-gated live vision (S5).** The diff detector plus UIA events gate frames to Gemini Live (≤ 1 fps), cropped and redacted.

**Later:** MCP write tools with a confirm that only a non-injected local click can clear; native Win32 overlay if WebView2 ink is too slow; the virtual-desktop CI fixture from openskydive.

## Critical files
`src-tauri/src/ghost_center.rs`, `ghost.rs`, `hotkey.rs`, `desktop_native.rs`, `desktop_control.rs`, `screen.rs`, `vision.rs`, `ocr.rs`, `live/commands/mouse.rs`, `action_kernel/{mod,policy}.rs`, `stt_stream.rs`, `directed.rs`, `orchestrator.rs` (`run_click_element`, `run_ghost_center_task`), `frontend/src/stage/main.tsx` (ghost:point), `src-tauri/Cargo.toml`, `THIRD_PARTY_NOTICES.md`, `AGENTS.md` + `docs/features/250-…-plan.md` + `docs/changes/249-…md` (repo convention).

## Verification
- Unit tests come over with each copied module (SkydiveKit ticket and drift tests, freefall virtual-desktop and hook tests, the gate parity test).
- Offline harness: extend `scripts/desktop-control-harness` to cover the new resolution order.
- New probe `dev_tools/ghost_vision_probe.rs` (read-only), which scores the vision fallback against `docs/testing/desktop-control/fixture.html`.
- Live runbook runs per phase, with JSONL timing in `docs/testing/runs/`, followed by a re-rating in `feature-ratings`.
- Head-to-head: run the same 10 tasks through NEXUS and through Abhishek opensky (Windows-native, MIT), comparing success, p50 latency and wrong clicks.
- Work goes on a new branch `feat/skydive-parity`, off `main` and separate from the current `fix/ci-agent-watch-harness-and-mutations` work.
