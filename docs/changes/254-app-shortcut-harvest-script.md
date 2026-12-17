# 254 — App-shortcut harvest script (plan 251, A2) (2026-12-17)

Plan: `docs/features/251-app-and-website-knowledge-plan.md`. Builds on change 253 (app packs).

## What changed

- `scripts/harvest-app-shortcuts.mjs` (run by hand, never at build time) reads two pinned open-source sources and writes **candidate** app packs:
  - `talonhub/community` (MIT): Windows key bindings of 10 desktop apps.
  - `pawamoy/keycut-data` (MPL-2.0): Gmail and GitHub web shortcuts.
- Pins: `scripts/harvest-sources.lock.json` records a commit and a SHA-256 per file. A changed file fails the run. `--refresh-lock` moves the pins on purpose.
- Output:
  - `src-tauri/src/shortcuts/candidates/harvested_packs.json` (MIT)
  - `src-tauri/src/shortcuts/candidates/harvested_packs_mpl.json` (MPL, its own file)
  - `docs/testing/app-knowledge/harvest-report.md`: what was kept, and every dropped entry with its reason.
- **NEXUS does not load candidates.** `promote <app> --checked "<what you pressed, where, when>"` copies one app into `seed_packs.json` or `seed_packs_mpl.json`. It refuses without the note, because a harvested chord is not trusted until someone pressed it in the real app.
- `--check` rebuilds from the pinned sources and fails on drift.
- `packs.rs` now loads `seed_packs.json` and `seed_packs_mpl.json` together; an app, exe or host may appear only once across both. Both files are still empty.
- `THIRD_PARTY_NOTICES.md` has a row for each source.

## Rules the harvester applies

- **Talon.**
  - Only `def name(): actions.key("...")` with exactly one key press and no arguments is taken.
  - Each `@<context>.action_class` is checked against that context's own `matches`, so a mac-only context inside a shared file is skipped. `*_mac.py` and `*_linux.py` files are skipped.
  - Windows files win over generic ones.
  - Exes come from `app.exe` regexes and `app.name: X.exe`; web hosts come from `browser.host`.
- **Chords.**
  - Key sequences (`ctrl-k ctrl-w`, Gmail's `g i`), macOS `cmd`, and shifted symbols (`?`, `#`) are dropped.
  - A literal `+` gets Shift added. Without it, Gmail's "mark important" would type `=`.
- **One chord bound to two actions** (Discord's Esc = "mark read" and "decline call"): both are dropped and reported. Guessing which one is right would not be honest.
- **Never targeted:** browsers and terminals (from `seed_windows.json`) and password managers.
- **Safety.** Enter, Delete and Alt+F4 are always `confirm`, and so is any action whose name contains a send/delete/archive/remove/leave/call/mute/... word stem. Everything else is `safe`. Review this when promoting.

## Result (pinned commits d020b816…, d5668c02…)

12 candidate packs, 208 actions:

| Pack | Actions |
|---|---|
| Slack | 36 |
| Discord | 23 |
| Obsidian | 4 |
| Notepad++ | 16 |
| Thunderbird | 1 |
| SumatraPDF | 6 |
| Acrobat Reader | 10 |
| Visual Studio | 19 |
| Kindle | 2 |
| Eclipse | 19 |
| Gmail | 53 |
| GitHub | 18 |

Teams is dropped: Talon defines it for Linux only. The report lists every drop.

## Verification

- `node --test scripts/harvest-app-shortcuts.test.mjs`: 10 passed.
- 4 mutations killed: the per-context OS filter, Shift for `+`, dropping duplicate chords, and the blocked-exe filter.
- `--check` passes.
- Rust `cargo test --lib shortcuts::`: 77 passed (2 new: `harvested_candidates_pass_the_loader`, `two_files_cannot_claim_the_same_app_exe_or_host`).

## Not done / not verified

- **No chord has been pressed in a real app.** Every candidate says "not checked live".
- Some upstream data already looks wrong:
  - Acrobat `zoom_in = Ctrl+0`: Acrobat uses Ctrl+0 for "fit page".
  - Acrobat `page_rotate_right = Ctrl+Shift+0`.
  - Gmail single-key shortcuts need Gmail's own "Keyboard shortcuts on" setting.
  - A single-key web shortcut typed while a text box has focus types the letter instead.
- These are exactly what the live check before `promote` is for.
- Not built:
  - VS Code defaults (they are spread across TypeScript sources; plan 103 E4 reads the user's own keybindings instead);
  - the `ms-settings:` table and its "open Bluetooth settings" intent;
  - spoken phrases for pack actions (A3).
