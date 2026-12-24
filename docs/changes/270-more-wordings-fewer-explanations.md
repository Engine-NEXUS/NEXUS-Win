# 270. More wordings are understood, and a request never ends in an explanation

Plan 266, phase 2.

## What was wrong

- Of 93 sentences the owner uses, 31 went to the chat model, which can only talk. "Give Claude this task", "have Codex
  write the tests" and "after cloth has completed, shut down the laptop" (a misheard "Claude") did nothing.
- "Shut the laptop" and "close the laptop" looked for an app called "the laptop". "Open Claude and fix the login bug" looked
  for an app called "claude and fix the login bug".
- "Ask Claude to fix the bug and then run the tests" was refused, because the sentence was cut at "then".
- Every feature repaired misheard names by itself, so the same word worked in one sentence and failed in the next.

## What changed

- **One repair table** (`spoken_names.rs`) for agent names (cloth, cloud, plot → Claude; codecs, kodak → Codex; anti gravity)
  and for "power **of** the laptop". Tasks, watching and connecting all use it. A sound-alike counts only where an agent's
  name can stand: "buy cloth" and "upload it to the cloud" are left alone.
- **Tasks** (`agent_request.rs`): give, hand, assign, send, pass, have, get, let, make, use, start ... on, put ... on, "I want
  Claude to ...", and "open Claude and ...". An agent named without a task is asked what it should do. Everything after the
  agent is its task, also after "and then".
- **A task and a shutdown in one sentence** ("ask Claude to fix the bug and then shut down the laptop") is answered with how to
  say it as two requests. Before, the agent could be told to shut the laptop down, or the task was dropped without a word.
  Doing both from one sentence needs phases 3 and 4.
- **"Connect Claude"** works like "hook up Claude". It still asks before it changes the agent's settings.
- **Asked, not obeyed:** "shut / close / kill the laptop", "laptop off", "laptop band karo", and "when Claude finishes, sit
  down the laptop". A yes to these does not teach the sentence, because "close the laptop" can also mean the lid.
- **"Do that for me"** is a yes to an open question. Without one, NEXUS asks "Shall I type for you, sir?" when the cursor
  is in a text box, else "What should I do, sir?". It never starts typing by itself.
- **Honest answer:** a request that nothing understood gets "I didn't catch that as a command, sir. Please say it again." This
  now also covers turn on / off, connect, mute, lock, assign and a task for an unknown name. Such sentences no longer reach
  the chat model. Your own phrases in `intents.yaml` still come first.
- **List of actions** (`actions.json`, 40 entries): what each does, the values it needs, its risk, example sentences.
- **The chooser** (`action_chooser.rs`): a cloud model picks one action from that list for a request nothing understood. It
  **only writes its choice to the log** and starts nothing. New setting "Test: let the cloud model guess unknown commands",
  **off** by default, never in privacy mode. Each use costs one request of the free daily limit.

## Tested

- All Rust unit tests on Linux, in a copy with the three compile fixes that Linux needs. The same 7 tests fail as in change
  269, in files whose failing parts this change does not touch; everything else passes. Also the three voice integration tests.
- `owner_sentences.rs`: 93 sentences the owner uses, each with its wanted result, and 11 that must start nothing.
- Every example in the list of actions reaches the action it stands for.
- All 1,431 front-end tests, TypeScript, and the gates for settings, commands, turn ends, colours, documents and stray files.
- Unused code: no new finding in a Linux build. The gate itself compares a Windows build and was not run.

## Not tested

- Nothing was compiled or run on Windows, with a microphone, or with a real agent. "Shall I type for you, sir?" needs Windows to
  see the text box; on other systems NEXUS always asks "What should I do, sir?".
- The chooser never talked to a real model: the Groq key available here is rejected. Its reading of answers is unit tested.
  The 200 held-out sentences of step 2.7 do not exist yet, and nobody who wrote the grammar should write them.
- What the agents do with a task (opening visibly, starting without delay) is phase 4 and has not changed.
