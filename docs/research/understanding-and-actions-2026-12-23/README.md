# Understanding and actions: what is broken, why, and what to do (2026-12-23)

The owner reported that several features feel broken: speech is written down wrong, clear commands get an explanation
instead of an action, "shut down when Claude has finished" never shuts down, tasks do not reach the coding agents, the
failed-PR panel opens in the middle, and NEXUS uses its own message box instead of the computer's.

One document per subject:

| # | Document | Owner's complaint |
|---|---|---|
| 01 | [Speech to text](01-speech-to-text.md) | "shut down" is heard as "sit down"; words come out very wrong |
| 02 | [Command understanding](02-command-understanding.md) | many wordings, one meaning; an answer instead of the action |
| 03 | [Agent finished, then shut down](03-agent-finish-and-shutdown.md) | NEXUS says it will, and never does |
| 04 | [Connecting agents and giving them tasks](04-agent-connection-and-dispatch.md) | "give Claude / Codex / Antigravity this task" |
| 05 | [Failed-PR panel and sidebar position](05-pr-panel-and-sidebar-position.md) | must open on the right, without an extra message |
| 06 | [Native notifications](06-native-notifications.md) | use the message centre of Windows, macOS and Linux |
| 07 | [Building on every platform](07-platform-builds.md) | found on the way: the code does not compile on Linux |
| 08 | [Sentence probe: raw results](08-sentence-probe-results.md) | 93 sentences through the real parser |

What to do about it: [plan 266](../../features/266-understanding-and-actions-plan.md).
How we will know it works: [acceptance tests](../../testing/understanding-and-actions-acceptance.md).
The longer research with its web sources is in the separate repository NEXUS-PAPERS, folder
`research/understanding-and-actions-2026-12/`. Web sources are kept only there.

## The short version

| Symptom | Main cause | How sure |
|---|---|---|
| Words very wrong | When Groq refuses, every command goes to the small local engine, which made 50 % word errors on the owner's commands (Groq large: 0 %). Nothing tells the owner; Settings still says the key is active. | Route and silence: read in the code. That it is happening on the owner's laptop now: **likely, not confirmed**; needs the log |
| Action missed although heard almost right | The grammars know exact wordings. "power of the laptop", "give Claude this task", "after cloth has completed ..." all fall through to the chat model | Proven by running the parser |
| No shutdown after the agent | `watchPower` is `off` unless switched on, and then nothing is watched. Several more conditions can stop it when it is on | Default: proven. The owner's setting: **unknown** |
| Tasks do not reach agents | "give ..." is not in the grammar at all; Antigravity only gets a clipboard copy; no agent opens a window | Proven |
| PR panel in the middle | `Some("center")` is written into five calls | Proven |
| Extra PR message | The watcher publishes a notification **and** opens the panel | Proven |
| Own message box | `notifyToast` is on by default and wins while the owner is present. macOS and Linux have no native path at all | Proven |

## What was and was not tested

- Run: the real parser on 93 sentences; nine groups of Rust unit tests; the local speech engine on 36 synthetic clips.
- These ran on Linux from a **scratch copy** with three small build fixes ([07](07-platform-builds.md)). The repository's
  code was not changed.
- **Not run:** the app itself, a microphone, a real shutdown, a real agent, Windows notifications. The owner's laptop was
  not reachable from this session.
- **Not run:** Groq speech-to-text. The test key of this work environment was rejected (401). That key says nothing about
  the key on the owner's laptop.
