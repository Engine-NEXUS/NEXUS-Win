# 251 — App and website knowledge: plan (2026-12-17)

**Status (2026-12-17):** A1 built (`shortcuts/packs.rs`, empty pack list); A0 offline half done (`docs/testing/app-knowledge/`), live half needs the owner. Record `docs/changes/253-app-packs-and-a0-command-baseline.md`. A2 harvest script built: 12 candidate packs, 208 actions, none promoted yet (needs a live check per app); `ms-settings:` table built (66 pages, "open bluetooth settings" opens the page; change 255). Record `docs/changes/254-app-shortcut-harvest-script.md`. Source research: `A:\NEXUS\research\nexus-papers\research\app-and-website-knowledge\` (`01-open-source-data-catalog-and-audit-2026-12-17.md`, `02-nexus-integration-implementation-plan-2026-12-17.md`). This plan checks those two papers against the code at `dc80a8d` and reorders their phases K0–K4.

## 1. What the papers say, in short

- NEXUS can already press keys, click, read the screen (UIA, OCR, local and cloud vision) and plan Ghost steps. What it lacks is **knowledge about apps**: which shortcuts each app has, how features work, which Windows settings pages exist, which box to type in.
- They list four kinds of outside sources:
  1. **Shortcut and phrase data** (Talon community, keycut-data, opensky, VS Code defaults, the `ms-settings:` list). Usable directly.
  2. **Screen-grounding datasets** (OmniACT, UI-Vision, ScreenSpot-Pro, OS-Atlas …). Not lookup tables: only for **measuring** or training the local pointer model.
  3. **Website and workflow data** (ARIA patterns, Mind2Web, WALT, Composio/Activepieces). Ideas and connector schemas.
  4. **Other agents' designs** (UFO help-doc retrieval, EYRA numbered screen map, freefall per-app notes, Agent-S memory).
- They warn about licences: Fechin/reference is GPL-3.0, UGround and WebLINX are non-commercial, several datasets have no licence.

## 2. What I checked (2026-12-17)

**Confirmed in the code**
- `shortcuts/seed_windows.json`: 6 families (browser, vscode, explorer, notepad, terminal, console) plus a `*` fallback; 59 bindings; 23 actions.
- `ghost_planner.rs`: `MAX_CONTROLS = 60` control names, each cut to 60 characters.
- `ghost_learning.rs`: 100-entry cap.
- `memcore/store.rs` has FTS5.
- `server/crawler/engine.py` exists.

**Confirmed on GitHub (`gh api`)**
- Licences: talonhub/community MIT, keycut-data MPL-2.0, opensky MIT, UFO MIT, EYRA Apache-2.0, freefall MIT, WALT MIT, Composio MIT, OSWorld-G **Apache-2.0** on GitHub, Fechin/reference GPL-3.0, wonderbread none.
- w3c/aria-practices reports NOASSERTION; it uses the W3C licence.
- Star counts have moved since the papers (opensky 3,319, freefall 19,997). This does not matter for the plan.

**Corrections to the papers**
1. **Actions are a closed Rust enum** (`map.rs`, `Action::ALL: [Action; 23]`). No harvest can add "Slack: next unread channel" until actions can be named by data (`slack.unread_next`). The papers miss this. It is the first piece of work.
2. **A shortcut is useless without a spoken phrase that reaches it.** Plan 103's `lexicon.json` / grammar (U2) is **not built** (`src-tauri/src/cmdu/` does not exist). Talon's phrases are command words ("slack threads", "grab left"), not natural speech, so we write our own phrases.
3. **Talon gives fewer Windows apps than "35–50".** The repo has 15 `*_win.py` files: 1Password, Acrobat Reader, Discord, Eclipse, Kindle, mintty, Notepad++, PowerShell, Slack, Thunderbird, Visual Studio, cmd, plus 3 core files. More apps share a `.py` that matches `os: windows`. Expect about 20–30 apps from all clean sources together.
4. **AUMID launching already exists** (`app_registry.rs` uses `shell:AppsFolder\{aumid}`, as does `command_executor.rs`). Only the `ms-settings:` table is new. Today `ms-settings:` is used once, for the microphone privacy page.
5. **`server/ufo/uia_engine.py` does not exist.** The folder has `controller.py` and `control_filter.py`.
6. **Static app knowledge must not go into `memcore`.** That store is the owner's sealed, wipeable memory. Shipped packs need a separate read-only file. Only the owner's own per-app notes belong in memcore.
7. **OSWorld-G is Ubuntu screenshots**, not Windows (OSWorld runs on Ubuntu). This is my inference: I did not open the images. Use it for icon-only cases, not for Windows chrome.
8. The repo has **no LICENSE file**, only `THIRD_PARTY_NOTICES.md`. The papers' "commercial bundle" column depends on a licence decision for NEXUS itself.

## 3. Plan (reordered)

Each phase states the test that would prove it, and stops if that test fails.

### A0 — Measure before building (about 1 day, needs the owner for 30 min)
- Write about 40 real commands in apps outside the 6 families: Slack, Discord, WhatsApp, Outlook/Gmail, Spotify, Settings, Office, Photoshop, and others.
- Run each through Ghost today in the isolated copy. Label each failure: *no shortcut known*, *wrong control*, *feature unknown*, *box not found*, or *vision miss*.
- **Decides:** whether A4 (how-to notes) is worth building, and which apps get packs first.
- Output: `docs/testing/runs/app-knowledge-baseline-<date>.md`.

### A1 — Actions named by data (2–3 days)
- Keep the 23-action enum as the core. Add an open namespace (`<app>.<action>`, a string) loaded from pack files under `src-tauri/src/shortcuts/seed/`, the layout plan 103 already reserved.
- Each entry carries: `chord`, `exes` and/or `domains`, `safety` (`safe` / `confirm` / `never`), `source`, `licence`, `checked` (app version or date).
- `safety`: anything that sends, deletes, posts, pays or closes unsaved work is `confirm` and goes through the existing confirmation gate. The router's existing checks still apply to every pack action: same window, protected-window and elevation refusal, `no_global` for terminals.
- Website layer: a pack may match a **domain** of the foreground browser tab (`browser_url.rs`), e.g. `mail.google.com`. Domain match beats family match.
- **Test:** loader rejects duplicate chords, unknown keys and missing `safety`/`source`. Resolver tests for exe vs domain vs family precedence. Terminal Ctrl+C / Ctrl+Z still never sent.

### A2 — Harvest script (2 days)
- `scripts/harvest-app-shortcuts.mjs`, run by hand, **not** at build time, so a network change never changes a build. It writes `seed/*.json` with provenance, and a `--check` mode fails CI on drift or bad entries.
- Sources, clean only:
  - Talon `*_win.py` plus `.py` files whose `ctx.matches` includes `os: windows`; only `actions.key("…")` bodies, skipping RPC helpers like `user.vscode(...)`.
  - keycut-data `gmail.yml` and `github.yml`, kept in their own MPL-2.0 file with the header.
  - VS Code default keybindings (MIT).
  - opensky URI/AUMID tables (MIT, already credited).
- Write the `ms-settings:` table ourselves from Microsoft's public page (about 40 common pages: bluetooth, wifi, display, sound, power, updates …) and add a launcher intent "open Bluetooth settings".
- Credit every source in `THIRD_PARTY_NOTICES.md`. Never use Fechin/reference or Raycast scripts.
- **Test:** spot-check 10 random harvested chords by hand in the real apps on this laptop (live evidence, per the ratings rule). Wrong ones get removed, not guessed at.

### A3 — Spoken phrases for pack actions (3–4 days; or fold into plan 103 U2)
- A0 showed the open-app and web-search rules grab in-app phrases ("open the command palette" → launch an app). The pack matcher must run **before** those rules when a pack matches the window in front.
- For each pack action, write 2–4 natural phrases ourselves ("next unread channel", "go to the next unread"), parsed by a small data-driven matcher. It runs **only when the foreground app or domain matches**, before the cloud fallback.
- Feed the same phrases to the Groq STT prompt vocabulary and to `scripts/phrasing_probe`, so they cannot drift (the 103 rule).
- **Test:** held-out phrasings at least 90 % right, wrong action at most 0.5 %. Ambient sentences must not trigger pack actions.

### A4 — Give the Ghost planner what it is missing (2 days)
- Add a short "known shortcuts for this app" list from the matched packs (top ~15, under 400 characters) to the planner prompt, so it can answer with `press` lines instead of hunting for buttons.
- When UIA returns fewer than about 8 names (Electron, canvas), add OCR words as extra names. `ghost_vision` already runs WinRT OCR. This is the EYRA idea without its code.
- Optional later: numbered elements (`#3 button "Compose"`) with a stale-target re-check (freefall `elements.py`). This changes the `ghost_lines` grammar, so it is its own step.
- **Test:** rerun the A0 set. The pass rate must rise, and no new wrong clicks are allowed.

### A5 — How-to notes (only if A0 shows "feature unknown" is common)
- A small read-only pack (`app_knowledge/*.json`, UFO help-doc shape `{app, exes, domains, request, steps[]}`), written in our own words. Never copy vendor doc text; never generate unchecked model text.
- Index it in its own small SQLite FTS5 file or in memory. Give the planner the top 1–2 hints (about 400 characters).
- Owner's per-app rules ("in VS Code use the command palette") go in sealed memcore, freefall `app_notes` style, injected only for that app.

### A6 — Measure the local pointer (1–2 days, needs Ollama installed)
- An offline harness in `dev_tools/` runs `local_pointer` (and OCR + `agree`) on UI-Vision (MIT, 83 desktop apps) and the OmniACT desktop split (MIT). ScreenSpot-Pro only after its licence is checked.
- Report hit rate inside the box, refusal rate and time per image. Nothing is bundled.
- **Decides:** whether the local pointer stays opt-in, and whether fine-tuning (OS-Atlas Windows slice, external GPU) is ever worth it.

### Deferred (no work until a real need appears)
- **SaaS connectors** (Composio/Activepieces schemas): each needs the user's own OAuth app (BYOK). Do one service only when the owner asks for it.
- **WALT** site-tool compiling: needs Playwright and an LLM per site. Owner-specific, not a product default.
- **Mind2Web heuristics for `crawler/engine.py`**: unclear value until the crawler is on a voice path that fails.
- **Any training on OS-Atlas / Jedi / aguvis**: 90–760 GB, external GPU only, after A6.
- **Never:** Fechin/reference (GPL-3.0), UGround and WebLINX (non-commercial), unlicensed datasets in anything shipped.

## 4. Order and size

| Phase | Depends on | Size | Ships to users? |
|---|---|---|---|
| A0 measure | none | 1 d + owner 30 min | no |
| A1 data-named actions | none | 2–3 d | yes (no new actions yet) |
| A2 harvest + ms-settings | A1 | 2 d | yes |
| A3 phrases | A2 (or 103 U2) | 3–4 d | yes |
| A4 planner hints + OCR names | A2 | 2 d | yes, behind a setting |
| A5 how-to notes | A0 result | 3 d | maybe |
| A6 pointer eval | Ollama | 1–2 d | no |

**First step:** A0 and A1 can start in parallel. A2–A4 give most of the gain. A5 and A6 are decided by measurements.

## 5. Open questions for the owner
1. NEXUS licence: there is no LICENSE file. MIT/Apache sources are fine either way. MPL-2.0 data needs its own file and source availability.
2. Which 5 apps matter most beyond the current 6? This sets the A0 command set and the A2 order.
3. Should pack actions that `send`/`post` ask every time (current rule), or may the owner mark some as trusted?
