# 217 — Agent watch sidecar: from 2 to 5 stars (plan only)

Date: 2026-12-07. Status: plan, nothing built. Current rating: 2.0 (tests only, never run live).
Feature: "Agent watch sidecar (spawn + watch CLIs)" — `src-tauri/resources/agent_watch_sidecar/`
(`server.cjs`, `package.json`, `server.test.cjs`, `lifecycle.test.cjs`), `src-tauri/src/agent_watch.rs`,
`orchestrator.rs::run_coding_agent_task` / `agent_watch_adapter_for` / `start_review_recreation`,
`frontend/src/settings-sidebar/AgentWatchSection.tsx`. Design history: doc 122.

## 0. What the code does today (read 2026-12-07)

- "Ask claude/codex/... to X" -> `run_coding_agent_task` -> `agent_watch::start_watch` -> lazy `npm install`
  (no lockfile, caret ranges `pty-manager ^1.12.1`, `coding-agent-adapters ^0.18.0`) into the sidecar folder
  -> spawns `node server.cjs` on fixed port 39222 with a 64-hex per-run token, parent-PID watch and stdin lifeline
  -> `POST /watch` spawns the CLI in a PTY with a vetted approval preset (default `edit`, `autonomous` refused,
  enforced both in Rust `safe_agent_preset` and in `server.cjs`) -> Rust polls `GET /watch/:id` every 3 s and
  feeds `agent_lifecycle_runtime::owned*` -> the lifecycle registry holds keep-awake (`sync_awake`) and speaks
  the finish through `proactive_policy` (one publisher shared with the hook path).
- On failure `run_coding_agent_task` falls back to `coder::dispatch_to_agent` (spawn or clipboard).
- Foreground-review recreation (`start_review_recreation`) also uses `start_watch("codex")`, with no fallback.

## 1. What 5 stars means (measurable)

| # | Criterion | Measure |
|---|-----------|---------|
| C1 | Starts reliably | 10/10 voice "ask claude to <task>" runs in a real project start the CLI in that project folder within 20 s (cold, deps present) |
| C2 | Finish told correctly | 10/10 real runs: exactly one spoken finish line; **0 false "done"** while the agent still works; median finish-to-speech <= 6 s |
| C3 | Waits are surfaced | a real login/permission prompt produces "needs your input" within 10 s, 3/3 |
| C4 | Safe by construction | no request without token+Host is ever served (test + log); no CLI ever launched with a skip-permissions flag (test asserts argv per adapter); voice start asks once before running |
| C5 | No leftovers | after NEXUS exit (clean, crash via `taskkill /F`, and sidecar kill) no `node.exe` sidecar and no agent child tree remains within 10 s, 3/3 each |
| C6 | Install is reproducible | `npm ci` from a committed lockfile with `--ignore-scripts` except an allow-listed node-pty step; hashes pinned; works offline from a cached tarball set or fails with one clear spoken line |
| C7 | Honest when unavailable | no Node / no npm / install fails / port taken -> one spoken reason, Settings shows it, fallback path named; never a silent hang |
| C8 | Resource bounded | sidecar idle <= 60 MB RSS, per watch <= +15 MB plus the agent itself; watch records pruned after 1 h |
| C9 | Live evidence | owner-run log excerpts (`[AGENT-WATCH]`, lifecycle receipt) for C1-C5 on the current build, recorded in `docs/testing/runs/` |

3 stars = C4, C6, C7 green in tests and mutation checks. 4 stars = C1, C2, C5 seen live for at least Claude Code and Codex.
5 stars = all of C1-C9 live, two more adapters live, no open blocker.

## 2. Gap list (from the code)

**Blockers (the path does not work as shipped):**
1. **Health check can never pass.** `is_sidecar_responsive()` sends a raw `GET /health` with `Host: 127.0.0.1`
   (no port) and **no `x-nexus-token`**; `server.cjs` checks Host and token first and answers 403. So
   `start_watch` always returns "sidecar did not start in time", `list_watches` is always empty, and every voice
   task silently falls back to the old spawn/clipboard path. The Settings panel can never show a watch. Added when the
   token hardening landed; no Rust test covers it. (Likely why it was "never run live" successfully.)
2. **`SIDECAR_RUNNING` never resets when Node dies.** A crash leaves the flag true; `ensure_sidecar_running`
   returns early forever (until the 10-minute idle check, which only runs when no watch is active).
3. **No workdir = the sidecar folder.** With no detected project, `workdir` is `None` and pty-manager uses the
   sidecar's cwd, i.e. the NEXUS install/resources folder. An `edit`-preset agent would edit NEXUS's own files.
4. **Install target may be read-only.** `npm install` writes `node_modules` into `<exe>/resources/agent_watch_sidecar`;
   a per-machine install under Program Files is not writable. Untested.

**Security:**
5. Token + Host check are sound (timing-safe compare, 32+ chars, loopback bind). But port 39222 is fixed: a squatter
   that binds first receives the token and can fake "done"/"blocked" results. Fix: random port chosen by the sidecar,
   written to stdout, read by Rust; or a named pipe.
6. `readBody` is unbounded (memory only; token holder only). Cap at 64 KB.
7. Approval presets: `edit` default is good, but whether each adapter maps `edit` to a real non-skip flag set is
   assumed from upstream, not tested. OpenCode historically got `--dangerously-skip-permissions` without a preset.
   Need an argv snapshot test per adapter and version.
8. No spoken confirmation before a voice sentence starts an agent with write access (Architect centre has no confirm
   kind for `CodingAgentTask` in the code I read). AGENTS.md already flagged this.
9. `env: { ...process.env }` passes NEXUS's whole environment (incl. any keys set there) to the agent. Allow-list.

**Supply chain / install:**
10. No lockfile, caret ranges, install scripts run (node-pty compiles or downloads a prebuilt). Any upstream publish
    changes what runs on the owner's machine. `ensure_deps_installed` checks only that `node_modules/pty-manager` exists
    (a half-finished install passes). No offline path. Node found only on PATH (no registry/`%ProgramFiles%\nodejs` probe),
    `npm.cmd` not resolved next to the found node.

**Process cleanup (Windows):**
11. Idle kill uses `child.kill()` (TerminateProcess) on node only: ConPTY children (claude spawns node/git subprocesses)
    are orphaned. NEXUS hard crash relies on stdin EOF / parent-PID poll -> `manager.shutdown()` with a 1.5 s cap; whether
    pty-manager kills the whole tree on Windows is unverified. Fix: put the sidecar in a Windows Job Object with
    `KILL_ON_JOB_CLOSE` (children inherit it), owned by NEXUS.
12. `stop_watch` stops the session but nothing proves the agent's grandchildren exit.

**Completion accuracy:**
13. "done" comes from upstream `task_complete` regexes on PTY output (duration-summary / prompt return). Interactive CLIs
    return to their prompt after every answer, so a multi-turn task can be reported done early. Process exit 0 is reliable
    only for non-interactive modes. Need per-adapter: run non-interactive (`claude -p`, `codex exec`, `gemini -p`) where the
    CLI supports it, so exit = done; treat output regex as "probably idle" that only completes after the hook or exit
    confirms, matching the lifecycle's "two signals" rule.
14. `KNOWN_ADAPTERS` lists cursor/trae/windsurf/vscode/terminal, which `server.cjs` does not register (400, falls back),
    and `antigravity`/`generic` adapters never complete (`isResponseComplete` false) and may not have a launch command.
    `agent_watch_adapter_for` uses substring `contains` (e.g. "agy" inside other words). The orchestrator comment says
    "six tools"; the code says fourteen.
15. Polling every 3 s while the lifecycle also gets hook events for the same session can double-count; the lifecycle
    de-duplicates by owned-watch identity, but the hook event from a sidecar-spawned Claude carries no watch id
    (`NEXUS_WATCH_ID` is set in env but the hook script does not forward it). Possible duplicate or mismatched receipt.

**Keep-awake, memory, UX:**
16. Keep-awake comes from the lifecycle registry (`sync_awake`), correct; `ACTIVE_WATCHES` stores `None` leases (dead field).
17. `watches` map never pruned (64 KB output each); fine for a session, unbounded for 24x7.
18. Settings panel can only stop watches; no "start", no reason when unavailable beyond one string; no per-watch output tail.
19. Tests: 5 node tests need `node_modules` (server.test spawns the real server which `require`s pty-manager) — they cannot
    run on a clean checkout; `lifecycle.test.cjs` uses mocks. No Rust test for the HTTP client, health check, crash restart.

## 3. Decision: keep, but narrow it and run it under the hook-based lifecycle

Options:
- **Retire**: the hook path (`agent_hooks`, `agent_lifecycle`, `watch_runner`, `power_plan`) already watches sessions the
  owner starts himself, with richer completion evidence. But hooks cannot *start* an agent; without the sidecar,
  "ask claude to X" falls back to fire-and-forget spawn (no PTY, no "needs input" signal) or clipboard.
- **Merge fully into Rust** (native ConPTY): removes Node/npm and the supply chain, but reimplements upstream adapters.
  Too large for the value now.
- **Keep, narrowed (chosen)**: the sidecar's only job becomes "start a CLI in a PTY in the right folder and report process
  state (started / waiting for input / exited with code)". **Completion authority moves to the existing lifecycle**:
  done = hook Stop (with the watch id forwarded) or process exit of a non-interactive run; output regex alone never says
  "done". One speaker (lifecycle `deliver`), one keep-awake holder (lifecycle `sync_awake`).

User-visible behaviour after the plan:
- "Nexus, ask Claude to add tests to the parser" -> "Start Claude Code in <project> with edit permission?" -> "yes" ->
  "Started, sir." -> laptop stays awake -> "Claude Code finished, sir." (or "needs your input" / "stopped with an error").
- No project detected -> "Which project, sir?" (never runs in NEXUS's folder).
- No Node -> "I need Node.js to run Claude for you, sir; I've copied the task instead." (existing clipboard fallback).
- Agents the sidecar cannot start (Cursor, Trae, Windsurf, VS Code, Antigravity) are not offered through it.
- Exiting NEXUS stops the agents it started (told once at exit if any were running).

## 4. Phases

### P0 — Make it work at all (blockers 1-3, 14) — ~0.5 day
Files: `agent_watch.rs` (health check via `reqwest` with token and `Host: 127.0.0.1:39222`, or raw request with both;
reset `SIDECAR_RUNNING` when `try_wait()` shows exit or health fails twice; respawn), `orchestrator.rs`
(`agent_watch_adapter_for`: exact token match against a sidecar-supported list; refuse `workdir == None` -> ask),
`KNOWN_ADAPTERS` split into `SIDECAR_ADAPTERS` (claude, gemini, codex, aider, hermes, opencode) and UI-only names.
Tests: Rust test with a tiny local TCP server asserting the health request carries the token and `Host` with port
(mutation: drop the header -> test fails); `try_wait`-based restart test with a fake child; adapter-match table test
("strategy" must not match `agy`); `start_watch` refuses `None` workdir.
Live (owner): `node --version`; say "ask claude to list the files in this project" in a test repo; read `[AGENT-WATCH]` and
lifecycle lines. Evidence to move: none yet (stays 2) unless the live run shows start + finish -> 3.5.

### P1 — Reproducible, safe install (gaps 4, 10) — ~1 day
Files: `package.json` (exact versions), new committed `package-lock.json`, `agent_watch.rs::ensure_deps_installed`
(`npm ci --ignore-scripts --no-audit --no-fund`, then run only node-pty's prebuild step; verify lockfile integrity; install
into `%LOCALAPPDATA%\com.nexus.assistant\agent_watch_sidecar\` copied from resources, never into the install dir; write a
`.installed` marker with the lock hash; resolve `npm.cmd` beside the found `node.exe`; probe `%ProgramFiles%\nodejs`),
`scripts/check-installer-pins.mjs` (add the lock hash), `THIRD_PARTY_NOTICES.md` (pty-manager, coding-agent-adapters, node-pty).
Optional offline: `scripts/vendor-agent-watch.mjs` packs the tarballs once for an air-gapped install.
Tests: pure test for the install-decision function (marker missing / hash mismatch / ok); `check-installer-pins` selftest
with a tampered lock (mutation: skip hash check -> fails). Live: fresh `%LOCALAPPDATA%` folder, first voice task installs,
second does not; disconnect network on a clean folder -> one spoken reason. Evidence: install log lines + timing.

### P2 — Security hardening (gaps 5-9) — ~1 day
Files: `server.cjs` (listen on port 0, print `PORT=<n>` once; body cap 64 KB -> 413; env allow-list: PATH, SystemRoot,
TEMP/TMP, USERPROFILE, APPDATA, LOCALAPPDATA, HOME, the agent's own config vars, `NEXUS_WATCH_ID`; no NEXUS keys),
`agent_watch.rs` (read the port from stdout, keep it in a static; token unchanged), `center.rs`/`orchestrator.rs` (confirm
once before `CodingAgentTask` starts a sidecar run: read back agent, folder, preset; uses the existing confirmation flow),
new `server.argv.test.cjs` (for each adapter and each preset, assert the generated argv contains no
`--dangerously-skip-permissions` / `--yolo` / `--full-auto`-equivalent; snapshot per locked version).
Mutations to kill: token check removed; Host check removed; `autonomous` allowed; env passthrough restored; body cap removed.
Live: owner checks Task Manager command line of the started agent (no skip flag); `curl http://127.0.0.1:<port>/health`
without token -> 403. Evidence -> 3 stars possible after P0-P2 with tests + mutations, 3.5+ with the live check.

### P3 — Process cleanup on Windows (gaps 11, 12, 17) — ~1 day
Files: `agent_watch.rs` (create a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, assign the node child right after
spawn; handle held by NEXUS so a NEXUS crash closes it), `server.cjs` (prune finished watches after 1 h; on `stop` also
call `manager.kill` fallback after 3 s), `lib.rs` exit hook (stop watches, say one line if any ran).
Tests: Windows-only integration test (ignored by default) spawning `node -e` that spawns a grandchild, closing the job,
asserting both gone; pure prune test in `lifecycle.test.cjs`. Mutation: skip job assignment -> grandchild survives -> fails.
Live: start a long Claude task, then (a) quit NEXUS from the tray, (b) `taskkill /F /IM nexus.exe`, (c) kill only the node
sidecar; `Get-Process node, claude` after 10 s shows nothing NEXUS started. Evidence: process lists before/after.

### P4 — Completion accuracy under the lifecycle (gaps 13, 15, 16) — ~1.5 days
Files: `server.cjs` (per-adapter launch mode: non-interactive where the CLI has one — verify each flag against the CLI's
own `--help` at implementation time; report `task_complete` as `idle_hint`, not `done`), `agent_watch.rs` (map
`idle_hint` -> `Kind::Busy`/no-op; only exit or hook Stop completes), `agent_hooks.rs` hook scripts forward
`NEXUS_WATCH_ID` as `owned_watch` so the hook Stop and the sidecar exit join one receipt; remove dead lease field.
Tests: Rust lifecycle tests: idle hint alone never completes; hook Stop with matching watch id completes once; exit 0 after
hook Stop -> one receipt, one line; exit non-zero -> Failed; wait -> "needs input" once. Node test with a fake PTY emitting a
prompt-return mid-task -> status stays working. Mutations: treat idle hint as done -> test fails; drop watch-id join -> two
receipts -> fails. Live: a two-step Claude task that pauses at a permission prompt (C3) and a long one (C2), 10 runs.
Evidence: C1-C3 counts in `docs/testing/runs/agent-watch-sidecar-live-<date>.md` -> 4 stars (Claude + Codex).

### P5 — UX, memory, breadth — ~1 day
Files: `AgentWatchSection.tsx` (reason card when unavailable with a fix hint, last 20 output lines per watch, preset shown),
`agent_watch.rs` (`[AGENT-WATCH]` one-line summary per watch: adapter, ms to start, outcome, ms finish-to-speech), RSS log on
idle. Tests: vitest for the reason/empty/list states. Live: Gemini CLI and one of Aider/OpenCode run end to end; RSS
measured. Evidence: C8 numbers + two extra adapters -> 5 stars when C1-C9 all hold on one build.

Total ~6 days of work plus owner live sessions after P0, P2, P3, P4, P5.

## 5. Risks and what only the owner can verify

- Real agent runs need each CLI installed and signed in (Claude, Codex, Gemini accounts/API keys). Nothing here can prove
  login-prompt detection, real completion timing, or argv of a CLI version that is not installed.
- Upstream adapters may change prompt regexes or preset-to-flag mapping between versions; the lockfile freezes this, but
  every upgrade needs the argv snapshot test re-run and a live recheck.
- node-pty native binary on Windows ARM or unusual Node versions may need a compiler; plan says fail clearly, not build.
- Job Object assignment can fail if NEXUS itself runs inside a job without breakaway (some terminals); then fall back to
  tree-kill by PID walk and log it.
- Confirm-before-start adds one turn; owner may want a setting to skip it for `readonly`.
- Retiring the regex "done" may make some interactive runs report only on exit; acceptable (no false done) but slower.
- Rust test runs flash terminals on this laptop: warn the owner before a full suite.

## 6. Ratings checklist (log each with `node scripts/feature-ratings.mjs set "Agent watch sidecar (spawn + watch CLIs)" ...`)

- [ ] After P0 live run (start + finish seen in logs): `--stars 3 --evidence live --what "health check fixed; first live start/finish" --saw "<log lines>"`
- [ ] After P1+P2 tests, mutations and live 403/argv check: `--stars 3.5 --evidence live`
- [ ] After P3 cleanup live (3 exit modes, no leftovers): `--stars 4 --evidence live` only if C1/C2 also seen for Claude and Codex
- [ ] After P4 10-run counts (0 false done, C3 3/3): `--stars 4.5 --evidence live`
- [ ] After P5 two more adapters + RSS numbers, all C1-C9 on one build: `--stars 5 --evidence live`
- [ ] Each entry says what was not tested (adapters not installed, offline install, ARM).
