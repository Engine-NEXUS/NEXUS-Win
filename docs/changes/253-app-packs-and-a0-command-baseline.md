# 253 — App packs (plan 251 A1) and the A0 command baseline (2026-12-17)

Plan: `docs/features/251-app-and-website-knowledge-plan.md`. Research: `A:\NEXUS\research\nexus-papers\research\app-and-website-knowledge\`.

## What changed

**A1: actions named by data** (`src-tauri/src/shortcuts/packs.rs`, `seed_packs.json`)
- A pack adds actions for one app as `<app>.<action>`. Each action has a chord, a label and a safety level: `safe`, `confirm` or `never`. Each pack also records its `source`, `licence` and when it was `checked`.
- A pack matches the window in front by **exe**, or, in a browser, by the **page host**. The longest host suffix wins, so `mail.google.com` beats `google.com`.
- These are load errors, not silent skips:
  - a browser exe or a terminal/console exe in a pack;
  - one exe or host claimed by two packs;
  - a bad chord, or one chord used twice in a pack;
  - Enter, Delete or Alt+F4 marked `safe`;
  - a missing safety or source;
  - a licence outside MIT / Apache-2.0 / MPL-2.0 / BSD / `own` (so GPL and non-commercial data cannot ship).
- The bundled pack list is **empty**. A2 fills it after chords are checked live.
- Sending uses the router's own gates: `router::front_gates` + `router::checked_send` were split out of `router::run` with no change in behaviour (all existing router tests pass). A pack action therefore gets the same checks as core actions: protected window, elevation, and the same window right before sending.
  - `confirm` actions are never sent without `confirmed = true`.
  - `never` actions are never sent at all.
  - Pack actions are not verified afterwards (`Verified::NotChecked`).
- Reachable today only through the existing dev IPC `shortcut_do`. A non-core id is looked up in packs (`"slack.channel_picker"` or a bare id), and `"pack_actions"` lists what the window in front offers. That path has no confirmation step, so `confirm` actions are refused there. No voice phrase reaches packs yet (that is A3).

**A0 offline half** (`docs/testing/app-knowledge/`)
- 40 commands in 14 apps outside the built-in families were run through `parse_deterministic` with the existing phrasing probe.
- Results: 4 sensible, 3 open-app guesses at Settings pages, 25 no match, 7 wrong intent (in-app features parsed as *launch an app* or *web search*), and 1 destructive.

**Fix found by A0:** "format this file" parsed as a file **delete** of "this file" (`action_kernel/voice.rs`, the wipe verbs). "format" now claims only drives, the laptop or "everything", which are still refused. Otherwise it is not a file command. "format the document" still matches the Documents folder alias and is refused as a wipe: safe, but unhelpful (left for A3).

## Verification
- `cargo test --lib shortcuts::` → 75 passed (12 new in `packs::tests`, including the wrong-window, protected-window, confirm and never cases).
- `cargo test --lib action_kernel::` → 81 passed (1 new).
- The phrasing probe was re-run after the fix: "format this file" → none.
- Gates: IPC contract OK, turn-end OK, repo hygiene OK, dead-code ratchet OK (129 known, none new).
- Full Rust suite not run.

## Not done / not verified
- No live run: no pack exists, and nothing was sent to a real app.
- The A0 live half needs the owner (about 30 min; steps in `docs/testing/app-knowledge/README.md`).
- The page host is read before the router's re-check. The router re-checks the window, not the tab, so a tab switch in the same window between the two reads could match the old site. The gap is a few ms; it is noted here, not fixed.
- The `want` chords in `a0-commands.jsonl` are from memory and are not checked.
