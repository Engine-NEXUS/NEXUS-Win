# App knowledge — A0 baseline (plan 251)

Plan: `docs/features/251-app-and-website-knowledge-plan.md`.

## Files
- `a0-commands.jsonl` — 40 commands in apps outside the 6 built-in families (Slack, Discord, WhatsApp, Gmail, Outlook, GitHub, YouTube, Spotify, VS Code, Settings, Explorer, Word, Excel, Teams).
  - `kind`: `shortcut` (one key chord would do it), `feature` (several steps), `settings` (an `ms-settings:` page), `type` (pick the right box), `click`.
  - `want` is the **expected** chord or step, written from memory. It is **not checked**. A2 checks chords live before any of them ship; wrong `want` entries get fixed here.
- `a0-parser-<date>.jsonl` — what today's first parser stage (`parse_deterministic`) does with each command. It is produced by the existing probe:
  ```powershell
  $env:NEXUS_PROBE_IN="$PWD/docs/testing/app-knowledge/a0-commands.jsonl"; $env:NEXUS_PROBE_OUT="$PWD/docs/testing/app-knowledge/a0-parser-2026-12-17.jsonl"; cargo test --manifest-path src-tauri/Cargo.toml --test phrasing_probe -j 2 -- --ignored --nocapture
  ```

Paths must be absolute: cargo runs the test from `src-tauri/`.

## Offline result, 2026-12-17 (first parser stage only, no model, no app)

Of 40 commands, the first parser stage did something sensible with **4**:
- `type see you at five` (type_text)
- `pause the video` (media key)
- `search my mail`
- `search github`

**3** more are open-app guesses at "bluetooth / display / wifi settings". Whether the app list resolves them to the Settings page is not known.

The rest fall into three groups:

| What happened | Count | Commands |
|---|---|---|
| No match (goes on to NLU/brain/cloud) | 25 | Discord ×3, WhatsApp ×2, Gmail ×3, Outlook ×3, GitHub tab, YouTube full screen/captions, Spotify ×2, VS Code sidebar, Windows update, Explorer ×2, Word ×2, Excel ×2, Teams |
| **Wrong intent: an app launch for an in-app feature** | 7 | "open the channel switcher", "go to the next unread channel", "show my threads in slack", "start a new chat", "open the command palette", "show the terminal" (all OpenApp), and "find a file in this repo" (web Search) |
| **Wrong and destructive: file delete** | 1 | "format this file" → FileAction **delete** "this file". **Fixed in this change**: "format" now claims only drives/laptop/everything (`action_kernel/voice.rs`, test `format_means_wipe_only_for_drives_and_everything`) |

Reading: packs alone are not enough. The parser's open-app and search rules grab in-app phrases first, so A3 has to run the pack matcher **before** those rules when a pack matches the window in front. Otherwise "open the command palette" keeps trying to launch an app called "command palette".

Not measured here: what NLU, the brain or the cloud planner do with the 25 misses, and what the app registry does with the 7 wrong open-app targets. That is the live half.

## The live half (needs the owner, about 30 min)
1. Run each command by voice in Ghost mode with the app in front, using the isolated copy or the daily copy.
2. Label each result in a copy of the file: `ok`, `no_shortcut_known`, `wrong_control`, `feature_unknown`, `box_not_found`, `vision_miss`, or `wrong_action`.
3. Count the labels per `kind`. This decides A5 (how-to notes) and the order of packs in A2.
