# 266: understanding and actions, implementation plan

2026-12-23. Status: phases 1 to 5, 6.1 to 6.4 and 7 are built and cross-checked ([change 276](../changes/276-cross-check-of-plan-266.md)), not yet tried on the laptop. Research: [understanding-and-actions-2026-12-23](../research/understanding-and-actions-2026-12-23/README.md).
Tests: [acceptance](../testing/understanding-and-actions-acceptance.md). Fits under
[plan 264](264-stability-first-plan.md) (repair before new features) and does not repeat [plan 265](265-faster-responses-plan.md) (speed).

## Goal

A sentence that means a NEXUS action leads to that action, or to one short question. Never to an explanation, and never to a
promise that is not kept.

## Order

| Phase | Subject | Size | Depends on |
|---|---|---|---|
| 0 | Look at the laptop | 15 minutes, owner | |
| 1 | Speech to text | medium | 0 |
| 2 | Understanding | large | 1.1 |
| 3 | Agent finished → shut down | medium | 2.1 |
| 4 | Tasks for agents | large | 2.1, 2.2 |
| 5 | PR panel | small | |
| 6 | Native notifications | large | 7 for Linux |
| 7 | Linux build | small | |

5 and 7 are small and independent. They can go in at any time. One pull request per numbered step.

## Phase 0: look before repairing

Four answers decide what matters most. The owner can read them, or a session with access to the laptop.

| Question | Where | Meaning |
|---|---|---|
| Is the Groq key still accepted? | log: `[REFUSED]`, "falling back to local", "Groq refused lately" | if refused: a new key is the biggest single improvement |
| Is unattended shutdown allowed? | Command Hub, Agents, "Shut down when an agent finishes" | `off` explains the missing shutdown |
| Which version is installed? | Settings | older than 2026-12-22 lacks pull requests 119 to 126 |
| Did the owner approve NEXUS's hook in Codex? | `/hooks` inside Codex | without it Codex reports nothing |

## Phase 1: speech to text

| Step | Change | Files | Done when |
|---|---|---|---|
| 1.1 | A rejected key or a spent limit is visible in Settings and is said once a day. `groqKeyHint` gets the states "rejected" and "limit reached until ..." | `cloud_refusals.rs`, `commands.rs`, `keyHints.ts` | a wrong key shows red within one command |
| 1.2 | Saving a key tests it with one free request (the list of models) | `api_keys.rs`, Settings | a wrong key is refused with a clear sentence; no internet does not block saving |
| 1.3 | "Last command: heard by ..." in Settings and in the turn log | `stt.rs` (`mark_path`) | each of the four ways is named |
| 1.4 | Large model over its **limit** → turbo → local. Turbo is used for commands only while enough requests are left for the wake check. A rejected **key** still skips both | `stt.rs::choose_route`, `cloud_refusals.rs` | unit tests for every combination; privacy mode never leaves the device |
| 1.5 | Ask Moonshine for the size in the setting; show the real one; correct the memory figures | `server/stt_server.py`, `stt_model.rs`, `lazy_stt.rs` | the path contains the name in the setting |
| 1.6 | Record 60 owner commands. Compare: Groq large, turbo, Deepgram with keyterms, Moonshine; each with and without a short hint | `scripts/dictation-bench/` | a table; then decide on the hint and on Deepgram |

**State 2026-12-23:** 1.1 to 1.5 are built ([change 269](../changes/269-speech-engine-visible-and-turbo-fallback.md)), not yet
run on the laptop. For 1.5, medium is now the honest default and small is a choice. 1.6 needs the owner's recordings.

## Phase 2: understanding

| Step | Change | Done when |
|---|---|---|
| 2.1 | `spoken_names.rs`: one repair table for agent names and for "of" → "off". Used by tasks, watching, hooks. `hear_claude` and the "cloud" rule in `watch_power.rs` move there with their tests | "after cloth ..." and "after codecs ..." work; "buy cloth", "upload to the cloud" unchanged |
| 2.2 | Task wordings: give, assign, hand, send, have, get, let, make, use, start, "open X and ...". Connecting: "connect X" next to "hook up X" | the 19 failing task sentences of the probe work, and "connect Claude"; "give me a minute", "tell Priya to call", "let me ..." do not match |
| 2.3 | "shut / close the laptop" asks. Loose shutdown also in the second half of a watch sentence | probe |
| 2.4 | "do that / do it for me": yes to an open offer, else one question | never starts typing by itself |
| 2.5 | The 93 sentences become a permanent test with the wanted result for each | part of CI |
| 2.6 | `actions.json`: the catalogue. Start with the 40 actions used most | every entry has examples, values and a risk; a test compares it with `ParsedIntent` |
| 2.7 | The chooser: fixed list, checked values, 1.2 s limit, asks for risky actions. First only **logged**, then switched on | at least 95 % right on 200 held-out sentences, and **no** wrong risky action |
| 2.8 | When nothing matches a request-like sentence, say so. No how-to text unless a question was asked | "power off the laptop" can never end in an explanation |

**State 2026-12-23:** built ([change 270](../changes/270-more-wordings-fewer-explanations.md)), not yet tried on the laptop. Of 2.7
only the logging part exists, off by default. Switching it on for real still needs a working key, D6, and the 200 held-out sentences.

## Phase 3: agent finished, then shut down

| Step | Change |
|---|---|
| 3.1 | When the setting is off, ask "Allow it this once, sir?". Yes arms this plan only. A new plan, a restart or the time limit ends the permission |
| 3.2 | New first words: "I'll shut down when ..." or "I won't shut down: ..." |
| 3.3 | Check the chain when the plan is made; name one thing to fix |
| 3.4 | Card with the state and a cancel button |
| 3.5 | Test on Windows what a terminal does when it is asked to close; then allow closing the finished agent's own terminal |
| 3.6 | Reason for every ending in the log, and said at the next start |
| 3.7 | One test from the sentence to the shutdown call, with a simulated clock and a simulated Windows |

Unsaved work is never closed by force. The 30 second countdown stays.

**State 2026-12-24:** built ([change 271](../changes/271-shutdown-after-an-agent-keeps-its-word.md)), not yet tried on the laptop.
Open: 3.5, which needs a Windows computer. Windows that may ask to save are not looked for in 3.3.

## Phase 4: tasks for agents

| Step | Change |
|---|---|
| 4.1 | `coder/registry.rs`: one table of agents. `agents.rs`, `agent_hooks.rs`, `agent_watch.rs` and the speech grammar read it |
| 4.2 | By hand on Windows: `claude "..."`, `codex "..."`, `agy -i "..."` in a terminal. Is the text sent at once? Umlauts, quotes, line breaks, long text? Write the versions down |
| 4.3 | Visible start in the project folder, program and arguments separate, no shell |
| 4.4 | What "this task" means: words, selection, clipboard after reading back, or a question |
| 4.5 | Which project: front window, last used, or a question |
| 4.6 | The owner's words unchanged; template optional |
| 4.7 | Report only what was seen; a sentence after 10 seconds without a start report |
| 4.8 | Command Hub: per agent found, signed in, connected, last report, can take tasks; test button |
| 4.9 | The background way: `claude -p` gets the edit mode; Codex `workspace-write`; Antigravity `accept-edits` |

No agent is started with its checks switched off. Extend `BYPASS_FLAGS` with the current names.

**State 2026-12-24:** built ([change 272](../changes/272-give-an-agent-a-task.md)), not yet tried on the laptop. 4.2 was
done on Linux and under Wine, not on Windows; Antigravity's `agy` was not tried at all. In 4.5 the last project is offered in
the question, never used without a yes. In 4.6 the template is gone from tasks, not optional.

## Phase 5: PR panel on the right, one sign only

| Step | Change |
|---|---|
| 5.1 | `sidebar_geometry`: no side given = right, for every view. Remove the five `Some("center")`. `set_sidebar_dock` passes "center" on |
| 5.2 | Content that changes in an open panel does not move it |
| 5.3 | Failed PR: panel first. Opened → history only. Not opened → one notification |

**State 2026-12-24:** built ([change 273](../changes/273-pr-panel-at-the-right-one-sign.md)), not yet tried on the laptop. As proposed in
D2, nothing is spoken when the panel opens. The stack view of "reverse engineer this" still asks for the left.

## Phase 6: native notifications

| Step | Change |
|---|---|
| 6.1 | Windows: tag and group, removal, native way as default; change the saved `notifyToast` once |
| 6.2 | Linux over D-Bus with `zbus`; ask the service what it can do |
| 6.3 | macOS with Apple's interface; permission at the first real alert |
| 6.4 | Clicks after NEXUS was closed (Windows) |
| 6.5 | Remove the own window, its page, events and settings |

6.5 only after 6.1 to 6.3 were seen working on real machines.

**State 2026-12-24:** 6.1 to 6.4 are built ([change 274](../changes/274-native-notifications.md)). The Linux part ran against a real
notification service in a container; Windows was only compiled and macOS only type-checked. 6.5 is open.

## Phase 7: Linux build

Fix three places, mark Windows-only tests, add a Linux job to CI ([07](../research/understanding-and-actions-2026-12-23/07-platform-builds.md)).

**State 2026-12-24:** built ([change 275](../changes/275-linux-build.md). All Rust tests pass on Linux and the app starts there in a
container. A real Linux desktop was not tried.

## Decisions for the owner

| # | Question | Proposal |
|---|---|---|
| D1 | May a spoken "yes" allow one shutdown although the setting is off? | yes |
| D2 | Should a failed PR still be **spoken** when the panel opens? | no; speak only when it cannot open |
| D3 | Agents visible in a terminal, or in the background? | visible |
| D4 | Deepgram as a second cloud engine (own key, free starting credit)? | decide after 1.6 |
| D5 | Local engine: medium or small? | medium |
| D6 | May the chooser (2.7) send unmatched sentences to the cloud model? They go there today as chat | yes, not in privacy mode |

## Risks

| Risk | Answer |
|---|---|
| Wider wordings catch normal sentences | a list of sentences that must **not** match, next to those that must |
| The chooser is wrong | fixed list, values from the sentence, risky actions always ask, logged first |
| Free limits run out sooner | the chooser runs only when the grammars fail; every refusal is visible after 1.1 |
| Several sessions edit `orchestrator.rs`, `intent_parser.rs`, `commands.rs` | new code in new files; pull requests 117, 127, 94 and 93 are open: merge order first |
| Agents change their options | the table holds the tested version; the test button shows a break |

## When is it done?

When the [acceptance tests](../testing/understanding-and-actions-acceptance.md) were run on the owner's laptop. Unit tests alone
do not raise a rating above 3 stars.
