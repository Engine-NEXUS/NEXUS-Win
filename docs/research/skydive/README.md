# OpenAI Skydive research: how it works, open-source clones, lessons for NEXUS

Branch `skydive`. Researched 2026-12-14 to 2026-12-16. Pick up from here.

OpenAI Skydive launched on 2026-12-14. It's a mode in the ChatGPT desktop app on macOS that streams live screen video plus microphone audio into GPT-6.1 Terra, and the model drives the mouse and keyboard while you talk. Within 48 hours, developers had pulled apart its app bundle and protocol and published at least 12 open-source alternatives. This folder collects all of that and maps it onto NEXUS.

## Files

| File | What it covers |
|---|---|
| [01-how-skydive-works-2026-12-16.md](01-how-skydive-works-2026-12-16.md) | Official facts, then everything found by taking the app bundle apart and watching its traffic: the app's components, WebRTC transport, codecs, the data-channel events, the command language the model sends, overlays, safety, settings keys, endpoints, and the safety appendix numbers |
| [02-open-source-projects-2026-12-16.md](02-open-source-projects-2026-12-16.md) | Each of the 12 open-source projects in detail: language, how it captures the screen and sends input, ASR, models, action loop, safety, MCP, latency, limitations |
| [03-project-comparison-matrix-2026-12-16.md](03-project-comparison-matrix-2026-12-16.md) | One table comparing Skydive, all 12 clones and NEXUS |
| [04-nexus-vs-skydive-stars-2026-12-16.md](04-nexus-vs-skydive-stars-2026-12-16.md) | 48 features, each rated out of 5 for NEXUS (from `docs/testing/feature-ratings.md`) and for Skydive (estimated) |
| [05-lessons-and-plan-for-nexus-2026-12-16.md](05-lessons-and-plan-for-nexus-2026-12-16.md) | What to borrow from which project, mapped onto NEXUS files; the risk of using the unofficial client; a phased plan |
| [06-antigravity-report-audit-2026-12-16.md](06-antigravity-report-audit-2026-12-16.md) | Fact-check of the earlier Antigravity report: what held up and what was overstated |
| [sources.md](sources.md) | **Every link used**: official pages, press, repos, docs files read, YouTube videos, plus pages that failed to load |

## How much to trust each source

- **Official:** openai.com, learn.chatgpt.com, help.openai.com, deploymentsafety.openai.com. Read directly.
- **Bundle teardown:** `wr-web/openskydive` `docs/REVERSE_ENGINEERING.md` and `Valen-Team/open-skydive` `docs/observations.md`. These come from analysing ChatGPT `26.1212.21740` / Skydive `26.1213.1002518` without running it. They are the projects' own claims; we haven't checked them against the bundle ourselves.
- **Traffic / protocol:** `colonelpanic8/freefall` `docs/protocol.md`. An unofficial client that really connects to `https://chatgpt.com/realtime/sd`. The protocol is undocumented and depends on the app version.
- **Press:** Engadget, VentureBeat, MacRumors, 9to5Mac, 36Kr/QbitAI. The 36Kr piece has some garbled passages and conflicting model names.
- **Repo READMEs:** what each project says about itself. Almost no source code was read; only READMEs and docs.

## Where to continue
1. **Read the source** of the three projects most relevant to Windows/Rust:
   - `weishuyue/SkydiveKit`: `src-tauri/src/desktop/win.rs` and `vision.rs`
   - `colonelpanic8/freefall`: the Windows overlay, cpal, and tract-onnx keyword spotting
   - `Abhishek764/opensky`: `src/opensky/elements.py` (UIA element list)
2. Fetch the docs we skipped (listed under "Not yet read" in `sources.md`), especially `wr-web/openskydive` `docs/FULL_DUPLEX.md` and `docs/LATENCY_AND_TIERS.md`.
3. Start phase S1 in file 05: Ghost's vision fallback plus the TourOverlay point-then-click flow.
