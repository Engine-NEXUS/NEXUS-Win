# Coding-agent hooks, live test on the owner's laptop (2026-12-12)

Owner: "test everything, not only Antigravity, then we can plan the rebuild".

## Method

The owner's daily NEXUS (personal build, `target-personal`) holds port 39220, so the test did not use it. Every script-based agent hook pointed at the contributor test copy's script, so that script was swapped for a recorder that posts to a stand-in listener on 39299, and restored afterwards (hash checked). Each agent got one "reply hi" prompt in an empty scratch folder; Antigravity was sent "gi" by the owner (code editors take only clicks from the test tool). Captured bodies were run through `agent_hooks::parse_event` (`live_captured_hook_bodies_parse`, ignored test, `NEXUS_HOOK_BODIES`).

## Results

| Agent | Live result | NEXUS parse |
|---|---|---|
| Claude Code (CLI) | start (UserPromptSubmit), stop with `last_assistant_message`, session end | Start; Stop tail "hi"; `end` is read by `agent_monitor` |
| OpenCode (desktop's CLI, test copy of the plugin) | start, stop with reply and `status: succeeded` | Start; Stop tail "hi", ok |
| Antigravity (app, global `~/.gemini/config/hooks.json`) | PreInvocation start, Stop with `fullyIdle: true`, `terminationReason: NO_TOOL_CALL`, PostToolUse; transcript file present | Start; Stop fully idle (tail read later from `transcriptPath`); `posttool` read by `agent_monitor` |
| Codex (app's `codex.exe exec`) | **nothing**: `notify` was rewritten by the Codex app into its own helper whose path names Codex 26.1120, removed by the update to 26.1123. With `notify` pointed at the script: a stop arrives but with an empty body (Codex passes the JSON as an argument; the script forwards only stdin). Codex's newer `~/.codex/hooks.json` was read but not run: Codex runs new hooks only after the owner approves them once with `/hooks` | Stop, no tail |
| Copilot | not installed: only VS Code's `copilot` placeholder; NEXUS still counted it and wrote a hook | — |
| Cursor | installed, never opened (no `~/.cursor`), never hooked | — |
| Kilo | not installed; a leftover plugin file | — |
| Gemini CLI, Aider, Windsurf, Kiro, Trae | not installed | — |

## Defect found and fixed in source

The owner's daily copy received no events from Claude Code, Codex, Antigravity or Copilot: their hooks run the contributor test copy's script, which sends that copy's token (fingerprints differ), and the daily copy answers 401. "Already connected" only asked whether a NEXUS hook existed. New `agent_hooks::points_at_other_copy` (path compare with JSON/TOML escaping folded, long or 8.3 form) makes `agent_autohook` reconnect such an agent to this copy. Two tests; both fail when the check is disabled. OpenCode and Kilo plugins already carried the daily token (their token check existed).

## Ideas taken from coucou (MIT, louis-cfm/coucou)

Coucou's tests also feed sample payloads rather than run agents, and its docs list Codex and Cursor session support as not yet done. Useful: Codex through `~/.codex/hooks.json` (JSON on stdin, Claude-like events, one `/hooks` approval), a small relay program instead of a `.cmd` script, one plain next step per agent.

## Not tested

The daily copy receiving events (needs the rebuild), Codex hooks.json after approval, Cursor, Copilot CLI, permission cards, several agents at once.

## Later the same day: fixes built into the daily copy and checked live

- Codex: also connected through `~/.codex/hooks.json` (Stop, UserPromptSubmit, SessionEnd; reply on input), and a `notify` line whose first program no longer exists is now "outdated" and rewritten (`codex_notify_target_missing`). Tests: 2 new, both fail when the fix is disabled. Copilot detection left as is: `~/.copilot` holds real session logs from 7-8 December.
- Daily copy rebuilt (`personal c5b3699d5f2a498c`; the owner asked for NEXUS to be closed for it) and started by its login task. Within 40 s its auto-connect rewrote Claude Code, Antigravity, Codex (both files) and Copilot to the daily copy's script; no agent points at the test copy any more.
- Live: `claude -p "reply hi"` -> the daily copy logged `agent event: claude Start` and `claude Stop ... text=2B`.
- Still open: Codex's hooks run only after the owner approves them once with `/hooks`; a Codex finish may be reported twice until then (notify + hooks); Antigravity and Codex not yet re-run against the daily copy.
