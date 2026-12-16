# 06: Audit of the Antigravity 'NEXUS vs Skydive' report

> **Update 2026-12-16:** the warning below about uncommitted files on `A:\NEXUS` no longer applies. `screen_quick.rs`, `gemini_live.rs`, `media_hold.rs`, `mcp_server.rs` and `feature-ratings.md` were pushed to `main` (f4168cc). The scorecard is real: 69 features, average 3.04.


*Written 2026-12-16. Checks the Antigravity report against primary sources.*

**How this was checked**
- **NEXUS code:** read from `Engine-NEXUS/WINDOWS` at `origin/main` `1db48e8` (the HEAD the report names), plus branch `feat/voice-barge-in` (`f4d7a64`, Dec 14).
- **Skydive:** checked against OpenAI's three official pages:
  - Learn: `learn.chatgpt.com/docs/features/skydive.md`
  - Help: `help.openai.com/en/articles/20001745`
  - Blog: `openai.com/index/meet-skydive/`
- **YouTube:** 12 of the report's video IDs were checked with oEmbed.
- **Not checkable:** the report's uncommitted work on `A:\NEXUS`. That drive isn't mounted on this machine.

Status labels:
- âœ… confirmed in code or an official page
- ðŸŸ¡ stated only by reporters or creators
- âš ï¸ the report's claim is wrong or stronger than the evidence
- â” couldn't check

---

## 1. How accurate is the Antigravity report?

**Overall: mostly accurate.** The code citations are real, the Skydive mechanics match OpenAI's docs, and every YouTube ID I sampled exists with the claimed title and channel. The problems are a few claims stated more strongly than the evidence supports, and numbers that can't be checked.

| Claim in the report | Verdict | Evidence |
|---|---|---|
| NEXUS HEAD is `1db48e8` | âœ… | `origin/main` = `1db48e8` (merge of PR 97, 2026-12-02) |
| Ghost Mode has no vision/OCR path | âœ… | `ghost_center.rs:3`: "No vision/OCR path exists here." |
| 5 TTS engines with Edge as fallback | âœ… | `tts_voice_provider.rs`: `edge` / `kokoro` / `groq` / `elevenlabs` / `openai`, falling back to Edge and then Kokoro |
| Personas jarvis, friday, cortana, samantha, alfred, offline_safeâ€¦ | âœ… | `voice_catalog.rs` (default `jarvis`) |
| TourOverlay draw styles (ring, underline, bracket, circleâ€¦) | âœ… | `frontend/src/stage/annotations/drawKit.ts` `DRAW_STYLES` |
| Installer passed 34/34 checks in a clean Windows Sandbox | âœ… | `AGENTS.md`. **But** the same entry says the app was *never launched after install*, the build is unsigned, and there's no updater. |
| `screen_quick.rs`, `gemini_live.rs`, `media_hold.rs`, `mcp_server.rs`, `feature-ratings.md` (69 features, 3.04/5) | â” | Not on `main` or either voice branch. They exist only as uncommitted work on `A:\NEXUS`. **If that drive fails, this work is lost. Commit or push it.** |
| "Skydive has NO TTS / cannot talk back" | âš ï¸ | No OpenAI page says this outright. All three describe voice as **input** and output as "text, drawings, and annotations". So it's almost certainly true, but it's an inference, not a documented fact. |
| Prices $100 / $200 / $500 / $125 | âš ï¸ | No official page gives prices. Plan names Pro 100/200/500 and Business Premium are âœ…. The dollar figures come from third parties. |
| Requires macOS 26+ | âœ… | Learn and Help |
| Shortcuts: `Ctrl+Space`, `Cmd+D` to switch voice/typing, `Esc` twice to stop | âœ… | Help |
| Action speed: Deliberate / Balanced / Fast | âœ… | Help (Learn calls it "Mouse speed") |
| Model speed: Fastest only on Pro 500 | âœ… | Learn, Help, Blog |
| Usage notices at 10â€“40%; at 50% it pauses and the mic stops | âœ… | Help (once each for the 5-hour and weekly allowances; you must choose to continue) |
| Usage drains even while you're silent | âœ… | Learn and Help |
| Hours per week: 5 / 10 / 25 / 2.7 (Fastest) / 5 | âœ… | Blog |
| Pro not available in EEA/UK/CH; Business Premium works everywhere; Plus excluded | âœ… | Help |
| Pauses before sending or permanently deleting | âœ… | Blog only |
| Moving the mouse or typing pauses Skydive | âœ… | Help: "some actions may continue" |
| "Keep focus in Skydive" setting | ðŸŸ¡ | Appears only in an image caption on Learn; the docs don't explain it |
| "Automatic Memory" toggle | âš ï¸ | Not stated anywhere. Only "reset Skydive's memory" appears (Learn caption). |
| Multilingual (Hindi, Kannada, Russian, Hebrew) | ðŸŸ¡ | Comes from creator videos only; OpenAI lists no languages |
| Works with iPhone Mirroring | ðŸŸ¡ | Creator video (Ishan Sharma) only |
| No pinch-to-zoom; doesn't work while the Mac is locked | ðŸŸ¡ | VentureBeat / MacStories, not OpenAI |
| Safety probe scores (Bio 90.3%, etc.) | â” | From the system-card appendix, which I didn't read |
| 187 videos with 9.4M views | ðŸŸ¡ | All 12 sampled IDs exist and match their title and channel. View counts and what happens *inside* each video weren't checked. |
| Creators had to add their own voice (Max Blade, Alex Volkov) | â” | The videos exist; YouTube pages didn't expose descriptions to automated fetching |

---

## 2. Feature-by-feature table (verified)

| Area | NEXUS (Windows) | Skydive (Mac) | Who leads |
|---|---|---|---|
| **Platform** | Windows 10/11 is primary. Mac and Linux code exists but hasn't been tested live. | macOS 26+ only. Windows is "soon", and upgrading to Pro doesn't unlock it. | **NEXUS**, for now |
| **Price** | $0 app; you bring your own keys (Groq, Gemini, Cerebras) plus a free-tier Worker | Pro 100/200/500 or Business Premium only; Plus excluded | **NEXUS** |
| **Usage limits** | Free-tier daily caps; wake word runs locally at no cost | 2.7â€“25 h/week shared with Codex and Work; **drains while silent**; pauses at 50% | **NEXUS** |
| **How it sees the screen** | Single screenshot â†’ vision model; Ghost Mode reads the UI tree only (no pixels) | Continuous live video of the desktop | **Skydive (big gap)** |
| **Clicking custom UIs** (Photoshop, Premiere, games, canvas apps) | Not in Ghost Mode; the vision click path is tests-only | Core feature | **Skydive (biggest gap)** |
| **Acts while you're still talking** | No: waits for wake word â†’ end of speech â†’ speech-to-text â†’ router | Yes | **Skydive** |
| **Speed controls** | Fixed timeouts and budgets | Action speed (3 levels) + Model speed (Default / Fastest) | **Skydive** |
| **Starting it hands-free** | Wake word "NEXUS" (openWakeWord, 3 stages + cloud verify). Reliability is the weak point. | No wake word; you press a shortcut or click | **NEXUS** in concept |
| **Owner voice lock** | WeSpeaker voiceprint (if the drawer is enrolled) | None documented | **NEXUS** |
| **Speech-to-text** | Deepgram â†’ Groq Whisper â†’ local Moonshine; Hindi/Telugu transliteration; custom vocabulary | Raw audio straight into the model | Skydive for speed; NEXUS for offline and custom vocabulary |
| **Speaking back** | 5 TTS engines, 10 personas, streaming by clause, disk cache | Text, drawings and overlays only (inferred) | **NEXUS** |
| **Interrupting a reply (barge-in)** | Echo cancellation + pause-on-barge; still stalls in loud rooms (plan 249) | You interrupt actions, not speech | Different problems |
| **Pausing your music** | MediaHold (uncommitted, â”) | None documented | **NEXUS** if it ships |
| **Protecting meetings** | `meeting_detect.rs` | None documented | **NEXUS** |
| **On-screen drawings** | 11 SVG draw styles, tour callouts, manual annotation canvas; **not wired to actions** | Draws, writes text and builds custom overlays, then acts on the same spot | **Skydive** |
| **Taking control back** | `Ctrl+Space` cancel, `Ctrl+Alt+X` kill, orb moves away from your cursor | Mouse/typing pauses it, `Esc` twice stops, Stop button | **Skydive** (shared-cursor handling) |
| **File operations** | Action kernel: quarantine trash, undo, protected paths, separate trust for spoken vs copied text | Clicks through Finder, with a pause before permanent deletes | **NEXUS** |
| **Opening apps and shortcuts** | Registry lookup + 23 shortcut actions, zero AI tokens | Clicks through the GUI | **NEXUS** |
| **Hand / gesture control** | Hand Mode (MediaPipe pointer + flick gestures) | None | **NEXUS** |
| **Dictation** | Ghostwriter: filler cleanup, "scratch that", refuses password fields; live-typing branch in progress | Can type on request; no dictation mode | **NEXUS** |
| **Memory** | Encrypted local SQLite, full-text search, PII filter, log of what goes to the cloud | Reset button (Learn); otherwise ChatGPT memory | **NEXUS** for privacy |
| **Works in the background** | Heartbeat digest, Gmail, GitHub, deploy and WhatsApp watchers, leave-by alerts, Telegram bot, webhook | Only while a session is open | **NEXUS** |
| **Coding-agent supervision** | Agent Island: hooks for 13 coding agents, diff panel, allow/deny approvals | Can open Codex or VS Code and type | **NEXUS** |
| **Developer tools** | GitHub actions via `octocrab`, CodeRabbit + AI review, architecture map, reverse-engineering view | Through the GUI only | **NEXUS** |
| **Third-party apps** | MCP client for specific services (Swiggy, WhatsApp, Amazon) + Google OAuth | **Any app it can see**, with no integrations needed | **Skydive** on breadth |
| **Offline** | Wake word, VAD, Moonshine, NLU, OCR, Kokoro | None | **NEXUS** |
| **Safety** | Deterministic: risk tiers, quarantine, trust levels, laptop fingerprint | AI monitors check each action live + pause before send/delete | Each wins a different kind |
| **Privacy** | Crops and redacts before anything leaves the machine | Streams the whole desktop; nothing retained unless flagged | **NEXUS** |
| **Setup** | API keys, Python 3.12 helper processes, enrollment, unsigned installer | Update the app, grant permissions, done | **Skydive (big gap)** |

---

## 3. Where NEXUS is falling behind (ranked by impact)

1. **It can't act on pixels.** Ghost Mode stops wherever the UI tree stops, so creative apps, canvas UIs and games are out of reach. This is Skydive's headline feature and a theme in nearly every demo video.
2. **Voice â†’ action takes several steps.** Wake word, then end-of-speech detection, then speech-to-text, then the router. Skydive starts working mid-sentence. Users feel that difference immediately.
3. **Live reliability.** The wake word, local speech-to-text and voice lock are the weakest-rated pieces. The Dec 15 false wakes after the Groq quota ran out and the 10â€“13 s stalls in loud rooms are exactly the failures that make people stop trusting an assistant.
4. **Setup friction.** API keys, Python helpers and an unsigned installer, against Skydive's one permission prompt.
5. **Pointing and acting are separate features.** You already have a better drawing kit than most products; it just isn't connected to Ghost Mode.

## 4. What already feels great (NEXUS's advantages)

1. **It talks.** Skydive answers in on-screen text. NEXUS speaks with personas, handles interruptions, and pauses your music while it talks.
2. **It runs on Windows today, costs $0, and has no hourly limits.** Skydive's open mic drains a paid allowance even when you're silent.
3. **It works when you aren't using it.** Watchers, digests, the Telegram bot and webhooks. Skydive only works inside an open session.
4. **The developer cockpit.** Agent Island supervising 13 coding agents with approvals has no equivalent in Skydive.
5. **Privacy and safety you can see.** Encrypted local memory, a log of what goes to the cloud, quarantine deletes with undo. Skydive streams your whole desktop, with no way to hide parts of it.

## 5. What to do next
- **Now:** commit or push the uncommitted work on `A:\NEXUS` (`screen_quick`, `gemini_live`, `media_hold`, `mcp_server`, `feature-ratings`). Right now it exists in exactly one place.
- **First priority, reliability:** finish plan 249 parts P1â€“P6, and warn the user *before* the Groq daily limit is hit.
- **Second priority, the biggest gap:** when Ghost Mode can't find a UI element, fall back to vision. Show the TourOverlay ring on the target, then click, with mouse-movement takeover and `Esc` twice to stop. That gives Windows users point-then-act before Skydive reaches Windows.
- **Third priority, the moat:** position NEXUS as **"talks back, runs 24/7, private, free, on Windows."** Lead with Agent Island for developers.
