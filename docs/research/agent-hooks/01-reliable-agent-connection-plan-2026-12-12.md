# Coding agents that stay connected: what broke, why, and the plan (2026-12-12)

Owner: "what is the plan, how should we handle this problem, analyse and research". Based on the live test the same day ([run record](../../testing/runs/agent-hooks-live-20261212.md)), the NEXUS code, and coucou (MIT, louis-cfm/coucou), which tracks the same agents.

## 1. What went wrong, all silently

| # | Failure | Effect | Seen |
|---|---|---|---|
| F1 | Agents' hooks ran the **test copy's** script with the test copy's token | the daily NEXUS refused every event (401) from Claude Code, Codex, Antigravity, Copilot | live |
| F2 | "Already connected" checked only that *a* NEXUS hook existed | F1 was never repaired | code |
| F3 | The Codex app rewrote our `notify` into its own helper, with its version in the path; a Codex update deleted that version | Codex reported nothing | live |
| F4 | Codex passes its report as an argument; our script forwards only input | stop arrives without the reply | live |
| F5 | New hooks need the agent restarted (Claude Code, Cursor, OpenCode), a new conversation (Antigravity) or an approval (Codex `/hooks`) | "connected" for days while nothing reports | live + agent docs |
| F6 | Presence by folder: an agent never opened (Cursor) is missed; a leftover folder counts | wrong list | live |
| F7 | The daily copy can only be replaced while it is closed | every rebuild needs the owner to quit NEXUS | today |

None of these produced a message. The owner only learns when a finish is never announced.

**Root causes.** (a) Each NEXUS copy writes its *own* script path and token into the agents' settings, so the copies overwrite each other and a stale path or token breaks everything at once. (b) Other programs and updates change agent settings behind NEXUS's back. (c) NEXUS judges "connected" from files, never from an event actually received.

## 2. How coucou avoids most of this

- **One relay program at a fixed path** (`%LOCALAPPDATA%\…\bin\coucou-hook.exe`), the same for every build. Agents run `coucou-hook.exe --agent <name> <Event>`.
- **No token in any file.** The relay talks to the app over a named pipe `\\.\pipe\coucou-<user SID>`; the pipe is per user account, and the relay checks the pipe's server runs as the same user. Whatever copy owns the pipe receives the events.
- **Never blocks the agent:** 300 ms to connect, 2 s total for normal events, exit 0 with an empty answer when the app is closed. Only permission requests wait.
- **Normalises every agent's field names** in the relay (one place), and reads arguments as well as input.
- **Codex through `~/.codex/hooks.json`**, not `notify`, and tells the user plainly: "Codex runs new hooks only once you trust them: review them once with /hooks". Every agent gets a one-line next step.
- Its tests feed sample payloads; it does not run real agents. Its docs list Codex and Cursor session support as not finished.

## 3. Options

| Option | Fixes | Cost | Risk |
|---|---|---|---|
| A. Keep the script, add checks (done in source today: other-copy repair, Codex hooks.json, stale-path repair) | F1-F3 | small | path/token still per copy; next rewrite by another program breaks it again |
| B. **Stable relay program + per-user pipe** (coucou's way) | F1, F2, F4 for good; F3 mostly | medium: new small exe, pipe server, installer and build copy | the relay must never block an agent; needs the same "server is the same user" check |
| C. **Proven-by-event status** with one reminder a day | F5, makes every other failure visible | small | none |
| D. Restart-to-update for the daily copy | F7 | small to medium | must not lose a running task |
| E. Repeatable live check (stand-in listener + each installed command-line agent, "reply hi") | catches regressions before the owner does | small | uses the owner's agent accounts briefly |

## 4. Plan (recommended order)

1. **P1. Proven-by-event status (C) and Codex double-report guard.** Per agent: *not found / settings written / waiting for restart or approval / reporting (last event time)*. "Reporting" only after a real event. While "waiting", one spoken reminder a day naming the step ("restart Claude Code once", "open Codex and approve the hooks with /hooks"). Shown in Command Hub's agent list (the rows from `agent_connect_status` exist). Codex: ignore a `notify` stop that arrives within 5 s of a `hooks.json` stop for the same agent; drop our `notify` line once `hooks.json` has reported.
2. **P2. Restart-to-update (D).** NEXUS gets a local "quit for update" request on its own port (token-protected, same as agent events); `nexus build --profile personal` asks the running copy to finish its turn and quit, swaps the program, and runs the login task. No manual quit, no killing.
3. **P3. Repeatable live check (E).** `scripts/test-agent-hooks-live.mjs`: listener on a free port, runs each installed command-line agent once in a scratch folder, parses the captured bodies with NEXUS's own parser, writes a run record. Code editors (Antigravity, Cursor) are listed as "needs one message from you".
4. **P4. Stable relay + per-user pipe (B).** `nexus-hook.exe` (small Rust binary in the workspace) at `%LOCALAPPDATA%\NEXUS\bin\`, kept up to date by every start; agents' settings point to it with `--agent <name> <event>`; it reads input and arguments, posts to `\\.\pipe\nexus-agent-<SID>`, 300 ms connect, never blocks; NEXUS's webhook keeps its port for other callers. Test copies listen on a differently named pipe and never write agent settings (their auto-connect is already off). This removes tokens and per-copy paths from agent settings for good.
5. **P5. Presence (F6).** An agent counts as present when its program exists (CLI on PATH, app installed) or its folder shows real use (sessions, logs), not when only our own hook file is there.

P1 to P3 are small and make problems visible quickly; P4 is the structural fix and the biggest piece.

## 5. Not known yet

- Whether Claude Code picks up changed hooks in a running session (its docs say hooks are read at start and external edits must be reviewed in `/hooks`); to be checked live in P3.
- Whether VS Code's Copilot agent reads `~/.copilot/hooks` (the folder was used on 7-8 December; the log shows a hook reload message, not ours).
- How the Codex app reacts to our plain `notify` line after repair: it may wrap it again on its next start (harmless now that the stale path is detected).
