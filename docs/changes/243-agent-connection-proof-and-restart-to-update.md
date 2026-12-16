# 243 — Coding agents: proof that survives a restart, daily reminder, Codex once; restart-to-update

Date: 2026-12-12/13. Plan: [agent-hooks 01](../research/agent-hooks/01-reliable-agent-connection-plan-2026-12-12.md), phases P1 and P2. Live test that led here: [run record](../testing/runs/agent-hooks-live-20261212.md).

## Before this change (same day, also in this record)

- `agent_hooks::points_at_other_copy`: a hook that runs another NEXUS copy's script counts as missing, so `agent_autohook` reconnects it. The owner's daily copy had been refusing every Claude Code, Codex, Antigravity and Copilot event.
- Codex also gets `~/.codex/hooks.json` (Stop, UserPromptSubmit, SessionEnd, reply on input); a `notify` line whose first program no longer exists (the Codex app pins its version in the path) is rewritten (`codex_notify_target_missing`).
- Daily copy rebuilt and checked live: all agents repointed, a Claude Code start and stop with the reply arrived.

## P1: connected means "has reported"

- `agent_link`: the last report per agent is kept in `agent_last_seen.json` in NEXUS's data folder (agent names and times only), so "reporting" survives a restart; before, every agent looked "waiting" again after each restart. Command Hub > Agent Island shows "last report 14:05".
- A connected agent that has not reported for 2 hours gets one spoken line a day naming the missing step (`reminders`, Low urgency through the proactive policy). Codex's step now says to approve the hooks with `/hooks`.
- Codex double report: once a report has come through Codex's hooks file, a `notify` stop (empty input) is dropped (`is_codex_duplicate`), so a finish is announced once.
- Tests write their record to a temporary file, never to the owner's data folder.

## P2: restart-to-update

- `scripts/update-swap.mjs`: before the compile, the running `nexus.exe` is renamed to `nexus.exe.old-<time>` (Windows allows renaming a running program, not overwriting it); NEXUS keeps running. After a successful build, the running copy of the same profile is asked to quit on `POST /app/quit-for-update` (agent-event token, read from its hook script); it waits until no request is active (at most 20 s) and exits through the normal path; the login task then starts the new program, only if that task runs this very program. A failed build puts the old program back. `--no-restart` builds without asking. Nothing is ever killed: an older copy without the endpoint is told about, and keeps running.
- `webhook.rs`: the endpoint and a watcher thread (`quit_now`).

## Checks

Rust: `agent_link` 9, `agent_hooks`/`agent_autohook` 63, webhook quit test; Node: `update-swap.test.mjs` 7, `contributor-cli.test.mjs` 27; break checks caught (other-copy check, both Codex fixes, the put-back on a failed build). Dead-code, IPC, turn-end, hygiene gates pass; frontend tsc and 170 Command Hub tests pass.

Pre-existing, not from this change: `webhook::agent_event_http_tests::a_click_on_the_bar_still_reaches_the_agent_through_the_same_door` fails when run with the other webhook tests (connection reset) and passes alone; it fails the same with this change switched off.

## Not tried

The once-a-day reminder heard; a restart-to-update with a copy that already has the endpoint (the first one after this build); Codex hooks after `/hooks` approval; Antigravity against the daily copy.
