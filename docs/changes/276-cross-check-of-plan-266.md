# 276: Cross-check of plan 266

2026-12-24. The whole branch of [plan 266](../features/266-understanding-and-actions-plan.md) was read again, and about 80
everyday sentences were put through the real grammar, many in wordings that no test had.

## What was wrong

- **"Cancel the shutdown" did not cancel a waiting plan.** Only "cancel the shutdown *plan*" did; the short form counted only
  during the last countdown. Said earlier it went to the chat model, and the laptop would still have gone off.
- "Shut down the laptop in ten minutes" looked for an app called "the laptop in ten minutes".
- "Hand this over to Claude", "pass this task on to Codex", "Claude, fix the login bug", "let Claude work on this", "have Codex look
  into ..." and "assign Claude to the header bug" reached the chat model instead of the agent.
- "Let me know when Codex finishes" started no watch, and "is Claude still running?" went to a model that cannot know it.
- "Type for me dear John" typed the words "for me" too, and typed text lost its capital letters.
- "Fix the tests in the src folder" asked for a project called "src", although the project was open in front.
- `scripts/ci-local.mjs` left out the desktop-control checks, one of the two that had been red on GitHub (change 275).

## What changed

| Said | Now |
|---|---|
| "cancel the shutdown", "don't shut down my laptop" | the waiting plan is dropped (`power_plan.rs`) |
| "shut down ... in ten minutes / at 10 pm" | "I can't do that at a set time": nothing is planned, nothing is closed (since [change 280](280-shut-down-at-a-set-time.md) it is planned) |
| "when everything is finished, shut down the laptop" | asks whether all agents are meant |
| the hand-over sentences above | open the agent with the task (`agent_request.rs`) |
| "let me know when Codex finishes" | the watch starts |
| "is Claude still running?", "what is Codex doing?" | answered from the agent's own reports, or "isn't connected to me" (`agent_monitor.rs`) |
| "type for me dear John" | types "dear John", with the capitals speech-to-text wrote |
| "... in the src folder" | the project in front, if it really has that folder; otherwise a question |

- `ci-local.mjs` runs the desktop-control checks, and the two workflows that GitHub starts only for a pull request (agent watch,
  contributor setup). The pull request of this branch found one more miss of the same kind: the agent-watch harness did not know
  `coder` and `agent_task` (change 272), and could not compile the "whole night" tests (change 271), which need the whole app.
  It has stubs now, and those tests stand in a module of their own that the harness leaves out; the app's test run includes them.
- `AGENTS.md`: the GitHub result of a push has to be read before the work counts as done.

## Tested

- New tests for every line of the table; all Rust tests on Linux (4,392 listed, none failed, 52 skipped on purpose), the
  integration tests, 1,439 frontend tests, the desktop-control harness and the gates.
- Windows is compiled and tested by GitHub on the pushed commit.

## Not tested

- Nothing here was spoken into a microphone or run on a real Windows desktop.
- The Windows installer: GitHub builds it only on `main` or when started by hand.
