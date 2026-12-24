# 268: research and plan for understanding and actions

2026-12-23. Documents only. No code was changed.

- Research, one file per subject: `docs/research/understanding-and-actions-2026-12-23/`.
- Plan: `docs/features/266-understanding-and-actions-plan.md`. Tests: `docs/testing/understanding-and-actions-acceptance.md`.
- The longer version with web sources is in NEXUS-PAPERS, `research/understanding-and-actions-2026-12/`.

**Run:** 93 sentences through the real parser; unit tests of nine groups; Moonshine on 36 synthetic clips; all on Linux in a
scratch copy with three build fixes. Three tests fail there (`agent_hooks`, `agent_watching`); at least two of them because they use Windows paths.

**Not run:** the app, a microphone, Groq (the test key of the work environment is rejected), Windows, macOS, a real agent,
a real shutdown. The owner's log and settings were not seen, so the causes marked "likely" are not confirmed.

Number 267 is used by pull request 127.
