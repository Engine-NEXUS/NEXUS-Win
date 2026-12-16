# 231 — NEXUS as a tool server for coding agents (2026-12-05)

Plan: [210](../features/210-24x7-agent-execution-plan.md), phase P4, steps 4.1 to 4.3. Skills (4.4) are deferred (decision D7).

## What it is
A coding agent you set up yourself (Claude Code, Codex and others that speak the Model Context Protocol) can ask NEXUS three small things. It is **off by default**; nothing listens while it is off.

| Tool | Gives | Limits |
|---|---|---|
| `get_active_context` | app, window title and trimmed address of the window in front | a private window is refused with nothing about it |
| `search_memory_redacted` | saved facts matching a query of 2 to 200 characters | personal data masked, sensitive keys left out, no history or profile, written to the cloud-send log, does not count as a use |
| `send_plain_notice` | NEXUS says "A message from <caller>: <text>" | 300 characters, 6 an hour, 20 s apart; never read as a command; through the proactive policy, so it can wait for a quiet moment |

There is **no tool that drives the screen**, runs a command, sends a message or changes a setting or schedule. A test holds the list of tools and the list of protocol methods.

## Protection
* Loopback only, `127.0.0.1:39223`, path `/mcp`, POST with JSON only.
* A token of its own in the Windows keychain; it can be replaced.
* `Origin` (if present) and `Host` must be this machine, checked before the token.
* Headers and body up to 16 KB each, chunked bodies refused, 8 connections, 120 requests a minute.
* Protocol: the stateless 2026-07-28 revision (`server/discover`, version and method in headers and body checked against each other) and the earlier handshake revisions 2025-03-26 to 2025-11-25.

## Files
`src-tauri/src/mcp_server.rs` (new), `memcore/mod.rs` (`search_facts_redacted`), `commands.rs` (setting `mcpServer`), `lib.rs`, Command Hub: Actions and Permissions card (`ToolServerCard.tsx`, `toolServerModel.ts`) and a Features row.

## How to use it
Command Hub: switch on the Features row, then copy the setup line from the card on Actions and Permissions. It has this shape:

```
claude mcp add --transport http nexus http://127.0.0.1:39223/mcp --header "Authorization: Bearer <token>"
```

## A crash found on the way
The first build subtracted 60 s from `Instant::now()` to make the first check run at once. On Windows that panics when the PC has been up for less than that, so the login copy of NEXUS crashed 24 s after launch on 2026-12-05, even with the switch off. No time is subtracted now, and a test holds that. A start right after a real reboot has not been tried.

## Checks
* Break checks: 25 rules broken on purpose, each caught by a test. Three were missed on the first run (header size limit, no extra method, chunked body) and one older test read its own source and could not fail; all four tests were strengthened.
* Rust (release): 3981 library and 21 integration tests passed with `admin-brain` (59 ignored); 3968 library tests passed with `owner-laptop`.
* Quick gates, IPC contract, frontend type check, tests and build, dead-code check and agent harness passed. `check-feature-registry` fails on `pauseMediaWhileSpeaking`, which belongs to the pause-media work (227), not to this one.

## Not done
* **No live run:** no real agent has called the server and the switch has not been turned on in the app.
* Nothing is committed.
