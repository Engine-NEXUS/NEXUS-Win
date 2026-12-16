# 04: NEXUS vs Skydive, rated out of 5

> Copied from the session report of 2026-12-16. NEXUS stars come from `docs/testing/feature-ratings.md` (2026-12-11, at `main` f4168cc). Skydive stars are estimates from OpenAI's docs, press and demos, not hands-on use. Re-rate after phases S0–S5 in file 05.


*Written 2026-12-16.*

**Sources**
- **NEXUS code:** `Engine-NEXUS/WINDOWS` `main` at `f4168cc` (54 commits newer than the previous check), read from a separate checkout at `D:\WINDOWS-main-research`.
- **NEXUS stars:** taken from the repo's own `docs/testing/feature-ratings.md` (Dec 11). Under that file's rules, a feature with only automated tests is capped at 3â˜…. Today's commits (smart wake check, barge-in pause, Groq limit awareness, answer window) are "not run live" in their change records, so they haven't raised any stars yet.
- **Skydive stars:** my estimate from OpenAI's three official pages (Learn, Help, Blog) plus press and creator demos. **Nobody here has used Skydive hands-on.**

**Legend:** âœ— = not offered Â· â˜… = rating Â· ðŸ§ª = tests only Â· ðŸ”´ = live run Â· ðŸ‘ = seen in real use Â· *(est)* = my estimate (no scorecard row)

| # | Feature | NEXUS | Skydive | Gap | To get NEXUS to 5â˜… |
|---|---|---|---|---|---|
| **Getting it** |||||
| 1 | Platform | Windows-native; Mac/Linux code untested â€” **3.0** *(est)* | macOS 26+ only, Windows "soon" â€” **2.0** | +1.0 NEXUS | Signed installer; launch-after-install test |
| 2 | Cost / who can get it | $0, bring your own keys â€” **4.5** *(est)* | Pro 100/200/500 or Business Premium; no Plus; Pro blocked in EU/UK/CH â€” **1.5** | +3.0 NEXUS | Keep it free; add a no-keys starter mode |
| 3 | Usage limits | Groq 100/day limit caused false wakes; limit awareness just added â€” **3.0** *(est)* | 2.7â€“25 h/week, **drains while silent**, pauses at 50% â€” **2.0** | +1.0 NEXUS | Run the new Groq limit warning live |
| 4 | Setup | Keys, Python helpers, voice enrollment; Hub 4.0 ðŸ‘ðŸ”´ â€” **2.5** *(est)* | Update the app, grant permissions â€” **5.0** | âˆ’2.5 | One-click setup with free-tier keys built in |
| **Voice input** |||||
| 5 | Hands-free start (wake word) | "NEXUS" â€” **2.0** ðŸ”´ (7/15 caught) | âœ— shortcut/click only | NEXUS-only, but weak | Retrain with the new 500-take kit (`nexus.candidate.onnx`), then retest |
| 6 | Owner voice lock | **2.5** ðŸ§ª | âœ— | NEXUS-only | Enroll and test live |
| 7 | Speech-to-text accuracy | Groq cloud **4.0** ðŸ”´ Â· local Moonshine **2.5** ðŸ”´ | Audio straight into the model; multilingual in demos â€” **4.5** | âˆ’0.5 | Deepgram streaming; faster Moonshine |
| 8 | End-of-speech detection | **2.5** ðŸ§ª | Handled by the model â€” **4.5** | âˆ’2.0 | Run Smart Turn live; tune with real recordings |
| 9 | Ignoring TV / side talk | Directed-speech gate **2.5** ðŸ”´ | Model decides who it's being spoken to â€” **4.0** | âˆ’1.5 | Finish plan 249 P1â€“P6 |
| 10 | **Acts while you're still talking** | âœ— (plan 199 is drafted locally, not yet started) | **5.0** | âˆ’5.0 | **Build plan 199** |
| 11 | Hotkey | `Ctrl+Space` **3.5** ðŸ‘ | `Ctrl+Space`, `Cmd+D`, `Esc` twice â€” **5.0** | âˆ’1.5 | Add a double-`Esc` panic stop and a voice/type switch |
| **Voice output** |||||
| 12 | **Talks back** | Edge TTS **4.0** ðŸ”´ Â· Kokoro offline **2.5** ðŸ”´ | âœ— (text + drawings only) | **NEXUS-only** | Make Kokoro faster than real time |
| 13 | Personas | **3.0** ðŸ§ª | âœ— | NEXUS-only | Test each persona live |
| 14 | Interrupting replies (barge-in) | Orb/turn lifecycle **3.5** ðŸ”´; Dec 16 barge work not live | Interrupts actions, not speech â€” **4.5** | âˆ’1.0 | Run the AEC/barge changes live and read the `[AEC]` logs |
| 15 | Volume lease / pause music | Volume lease **3.5** ðŸ‘ Â· MediaHold new, not rated (~2.5) | âœ— | NEXUS-only | Rate MediaHold live |
| 16 | Captions | **2.5â€“3.0** ðŸ§ª | On-screen text â€” **4.0** | âˆ’1.0 | Run live |
| **Seeing the screen** |||||
| 17 | **Live screen understanding** | Screen analysis/tour **3.0** ðŸ§ª; fast screen + Gemini Live new, not rated | Continuous video â€” **5.0** | âˆ’2.0 | Run Gemini Live with screen frames |
| 18 | **Clicking anything on screen** | Vision-grounded click **2.5** ðŸ§ª; Ghost has no vision path | **4.5** (some 3D/puzzle failures in demos) | âˆ’2.0 | Ghost â†’ vision fallback |
| 19 | Drawing and teaching on screen | Tour overlay with 11 draw styles; inside the 3.0 ðŸ§ª row | Draws, then acts on the same spot â€” **5.0** | âˆ’2.0 | Connect TourOverlay to Ghost: point, then click |
| 20 | Offline OCR | WinRT OCR â€” **3.0** *(est)* | âœ— | NEXUS-only | â€” |
| **Doing things** |||||
| 21 | Drive the PC by voice | Ghost **3.5** ðŸ”´ | **5.0** | âˆ’1.5 | Add vision fallback |
| 22 | Multi-step commands | "X then Y" **3.0** ðŸ”´ (max 5 steps) | Open-ended plans â€” **4.5** | âˆ’1.5 | Let the planner re-plan after each step |
| 23 | Speed of actions | Opening apps **4.0** ðŸ”´, regex parser **3.5** ðŸ”´ | 17â€“26Ã— faster, about 2 min per OSWorld task â€” **5.0** | âˆ’1.0 | Stream actions; cache UI-tree lookups |
| 24 | Open / close / focus apps | **4.0** ðŸ”´ | Through the GUI â€” **3.5** | +0.5 NEXUS | â€” |
| 25 | File operations | Action Kernel **4.0** ðŸ”´ | Finder GUI + pause before delete â€” **2.5** | +1.5 NEXUS | Test undo live |
| 26 | Dictation | **3.5** ðŸ”´ | Types on request, no dictation mode â€” **2.0** | +1.5 NEXUS | Merge `wt-dictation-live` |
| 27 | Hand / gesture control | **3.0** ðŸ”´ | âœ— | NEXUS-only | Test gestures and clicks live |
| 28 | Power / keep-awake | Keep-awake **4.0** ðŸ”´ Â· shutdown flow **2.5** ðŸ§ª | âœ— | NEXUS-only | â€” |
| 29 | Taking control back | `Ctrl+Space` cancel **3.5**; orb moves away from your cursor | Mouse takes over, `Esc` twice, Stop â€” **5.0** | âˆ’1.5 | Pause Ghost when the mouse moves |
| **Memory and background** |||||
| 30 | Memory | **3.5** ðŸ”´ (encrypted, ranked recall) | Reset option only documented â€” **3.0** | +0.5 NEXUS | Hybrid search (plan 209) |
| 31 | Learns your habits | Routines/corrections **3.0** ðŸ§ª | Custom instructions â€” **2.5** | +0.5 NEXUS | Run live |
| 32 | Background watchers | Mail **3.0** ðŸ”´ Â· notifications **2.5** ðŸ‘ Â· briefing **3.5** ðŸ”´ Â· leave-by **2.5** ðŸ§ª | âœ— | **NEXUS-only** | Make the deploy watchers reliable |
| 33 | Remote control | Telegram / webhook / Device Links **2.5** ðŸ§ª | âœ— | NEXUS-only | Run Device Links live |
| 34 | Meeting protection | Not rated, ~**3.0** *(est)* | âœ— | NEXUS-only | Add a scorecard row |
| **Developer tools** |||||
| 35 | Coding-agent supervision | Sidecar **3.5** ðŸ”´ Â· hooks **3.0** ðŸ§ª Â· tracking **3.0** ðŸ§ª | Drives Codex through the GUI â€” **2.0** | +1.5 NEXUS | Hooks proven live (change 243 did Claude Code) |
| 36 | GitHub by voice | **3.0** ðŸ§ª | Through the browser â€” **2.5** | +0.5 NEXUS | Run live |
| 37 | Reverse-engineer a site | **4.0** ðŸ”´ | Via DevTools clicks â€” **2.5** | +1.5 NEXUS | â€” |
| 38 | Architecture map | **3.0** ðŸ§ª | âœ— | NEXUS-only | â€” |
| 39 | MCP server for coding agents | New, not rated | âœ— | NEXUS-only | Rate it |
| **Apps and integrations** |||||
| 40 | Breadth of apps | MCP connectors **3.0** ðŸ§ª, Google **3.0** ðŸ”´ | **Any app on screen â€” 5.0** | âˆ’2.0 | Vision fallback gives breadth for free |
| 41 | Music | **3.0** ðŸ”´ (Hindi/Telugu matching) | Clicks Spotify â€” **3.5** | âˆ’0.5 | Spotify Web API live test |
| 42 | Maps / places | **3.5** ðŸ”´ | Through the GUI â€” **3.0** | +0.5 NEXUS | â€” |
| 43 | Calendar / mail | **3.0** ðŸ”´ | Through the GUI â€” **4.0** | âˆ’1.0 | Run add-event live |
| 44 | Documents | Reader D0, not rated (~**2.5**) | Edits Docs/Sheets via the GUI â€” **4.0** | âˆ’1.5 | Document Studio D1 |
| **Trust** |||||
| 45 | Safety on actions | Action Kernel **4.0** ðŸ”´ + trust barrier | AI monitors + pause before send/delete â€” **4.5** | âˆ’0.5 | Semantic check before vision clicks |
| 46 | Privacy | Keychain / PII filter / sealed memory **3.0** ðŸ§ª | Streams the whole desktop; nothing kept unless flagged; can't hide parts â€” **2.5** | +0.5 NEXUS | Run the redaction live |
| 47 | Offline | Kokoro 2.5 / Moonshine 2.5 / NLU 3.0 â€” **2.5** | âœ— | NEXUS-only | â€” |
| 48 | Resource use | **3.5** ðŸ‘ | Inside ChatGPT, cloud-side â€” **4.0** *(est)* | âˆ’0.5 | â€” |

## Scorecard
- **NEXUS:** 68 rated features averaging **3.04â˜…**. 4 are seen in real use, 35 run live, 29 tests only.
- **Skydive:** over the 30 rows where it offers something, my estimates average **about 3.8â˜…**. It offers **nothing** in 16 rows where NEXUS does: wake word, voice lock, talking back, personas, music pause, OCR, hand control, power, watchers, remote control, meeting protection, architecture map, MCP server, offline, and more.

**Where the gaps are:**
- **Biggest gaps (âˆ’2 or worse):**
  1. Acting while you talk
  2. Setup
  3. End-of-speech detection
  4. Live screen understanding
  5. Clicking anything on screen
  6. Drawing then acting
  7. Breadth of apps
- **Biggest NEXUS leads:** cost, talking back, watchers, file safety, coding agents, Windows.

## Fastest way to raise NEXUS's average
1. **Run live tests on the 29 tests-only features.** Their stars are capped at 3 until that happens, so testing is the cheapest jump in the scorecard.
2. **Plan 249 + wake-word retrain.** Lifts rows 5, 8 and 9 from 2.0â€“2.5 to 3.5+.
3. **Ghost â†’ vision fallback, connected to TourOverlay.** Lifts rows 18, 19, 21 and 40, closing the four biggest Skydive gaps at once.
4. **Plan 199, acting while you speak.** Closes the only âˆ’5 gap.
5. **One-click setup.** Lifts row 4.
