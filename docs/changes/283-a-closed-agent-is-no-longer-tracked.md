# Change 283: a closed agent is no longer tracked

Date: 2026-12-26. Reported by the owner: "Even if I close the program, it is still showing that agent is being tracked."

## What was wrong

Agents report a start and a finish through their hooks. A program that is closed, killed or crashes reports nothing, and
nothing looked whether it was still there. Three places went on believing it was working:

| Place | Until |
|---|---|
| Agent Island and its screen hold (`agent_monitor`) | 15 minutes without a message |
| Shared task lifecycle, which keeps the laptop awake (`agent_lifecycle`) | 6 hours |
| "Is it still working?" when a shutdown plan starts (`agent_hooks`, `orchestrator`) | the next stop, or a restart of NEXUS |

`SessionEnd` (Claude Code, Codex) told only the island. Antigravity, Gemini CLI and Cursor have no such message at all.

## What changed

- **`agent_gone.rs` (new).** A hook message comes from `curl`, which the agent started through a shell. While the message is
  open, NEXUS reads which process sent it and follows its parents back to the agent, then keeps a handle on exactly that
  process. About 2 s after it ended, all three places let go of the session. Two windows of one agent are told apart, and a
  leftover helper that only carries the agent's name (`codex-windows-sandbox-service.exe`) does not count.
- A process is trusted to be the agent only when it is still there 3 s after its message, because a hook can be sent by a
  short-lived helper. When no process is found, nothing is concluded and the old time limits apply.
- `SessionEnd` now goes to all three places too.
- **Closed is not finished.** No completion is announced, and a finish that was reported before the program closed is still
  told. A session that is opened again counts again.
- **Shutdown plans.** When every unfinished agent of a plan has been closed for a minute, NEXUS says "... was closed before it
  finished, sir, so I've stopped waiting and left your laptop on." and ends the plan. It waited for hours before.
- A watch on a desktop agent says that it was closed, not that it stopped with an error.

## Tested

- Live in the whole app, isolated copy (`scripts/test-closed-agent-e2e.mjs`), with two programs named `codex.exe` that report
  through that copy's own hook script: NEXUS found both processes; closing one dropped it after 3.6 s while the pill stayed for
  the other; closing the second dropped it after 2.7 s, the pill went away, the screen hold was released and nothing was
  announced as finished. "When Codex is done, power off the PC" (power commands switched off in that copy), then Codex closed:
  after 65 s "Codex was closed before it finished, sir, so I've stopped waiting and left your laptop on.", and the plan ended.
- In the daily copy since 2026-12-26 (identity 374f6a663ad386b4).
- With real programs (`closing_the_real_program_ends_its_tracking`, run by hand because it takes 10 s): two programs named
  `codex.exe` sent their start through the real hook script and `curl`. Both stayed tracked while open and quiet; the closed
  one left after 2.3 s and the other stayed; after closing both nothing was left.
- 624 Rust tests of the agent, watch, webhook, power, session and orchestrator modules; the 133 offline agent-watch tests
  and 7 contract tests; three repository gates and the dead-code ratchet. The full Rust suite was not run again.

- `scripts/agent-watch-mutations.py`: 8 of 8 removed safety rules are noticed by the tests, among them the new "closed is not
  finished". Its "durable claim" rule now names the exact line, because the new code contains the same statement.

## Not tested

- A real Claude Code, Codex or Antigravity window being closed. The way back from the message to the
  program was recorded for Claude Code only.
- Agents that run as administrator or inside WSL: their process cannot be opened, so the old time limits apply.
- Pressing Esc in an agent ends its turn without a message while the program stays open. That still waits for the old limits.
- Linux and macOS have no process check; `SessionEnd` works there as on Windows.
