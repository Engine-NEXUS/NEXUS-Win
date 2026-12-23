# 08. Sentence probe: raw results

93 sentences through the real `parse_deterministic` on 2026-12-23 (commit `3e9842b`, built on Linux from a scratch copy,
see [07](07-platform-builds.md)). When it found nothing, the later steps of `try_power_and_howto` were asked: likely
mishearing, how-to card, end-of-day phrase, bare verb.

This tests **text**, not speech. "cloth", "codecs", "tied" and "power of" are words the local engine really wrote for
synthetic clips ([01](01-speech-to-text.md)). Learned phrases from the owner's laptop were not present.

"chat model" means that no action can happen. For "sit on the laptop", "power up the laptop" that is correct.

| Sentence | Result |
|---|---|
| shut down the laptop | shutdown |
| sit down the laptop | asks: shut down? |
| sit down the laptop. | asks: shut down? |
| sit down my laptop | asks: shut down? |
| sit on the laptop | **chat model** |
| shirt down the laptop | asks: shut down? |
| shut on the laptop | close the app "on the laptop" |
| shut the laptop | close the app "the laptop" |
| shutdown laptop | shutdown |
| chat down the laptop | asks: shut down? |
| shot down the laptop | shutdown |
| power off the laptop | shutdown |
| power of the laptop | **chat model** |
| power up the laptop | **chat model** |
| power off my laptop | shutdown |
| please power off the laptop now | shutdown |
| can you power off the laptop | shutdown |
| turn off my laptop | shutdown |
| turn of my laptop | **chat model** |
| switch off the laptop | shutdown |
| switch off the system | shutdown |
| switch off the pc | shutdown |
| close the laptop | close the app "the laptop" |
| kill the laptop | close the app "the laptop" |
| put the laptop to sleep | sleep |
| laptop off | **chat model** |
| laptop band karo | **chat model** |
| restart the computer | restart |
| reboot | asks: restart? |
| type for me | Ghostwriter |
| tied for me | Ghostwriter |
| typed for me | Ghostwriter |
| type this for me | Ghostwriter |
| type it for me | Ghostwriter |
| write for me | Ghostwriter |
| write it for me | Ghostwriter |
| write this down for me | Ghostwriter |
| do that for me | **chat model** |
| do it for me | **chat model** |
| start typing | Ghostwriter |
| start ghostwriter | Ghostwriter |
| ghostwriter | Ghostwriter |
| take dictation | Ghostwriter |
| i want you to type | Ghostwriter |
| type what i say | Ghostwriter |
| please type for me nexus | Ghostwriter |
| can you type for me | Ghostwriter |
| after claude has completed shut down the laptop | watch claude, then shut down |
| after codex has completed, shut down the laptop | watch codex, then shut down |
| after cloth has completed, shut down the laptop | **chat model** |
| when cloth is finished, shut down the laptop | **chat model** |
| when plot is finished, shut down the laptop | **chat model** |
| after codecs has completed, shut down the laptop | **chat model** |
| once claude is done turn off the laptop | watch claude, then shut down |
| once claude is done power off the laptop | watch claude, then shut down |
| when claude finishes sit down the laptop | **chat model** |
| if claude is completed power off my laptop | watch claude, then shut down (only if it ends clean) |
| shut down the laptop after claude completes | watch claude, then shut down |
| shut down the laptop when codex is done | watch codex, then shut down |
| after antigravity has completed shut down the laptop | watch antigravity, then shut down |
| after claude completes the task shut down | watch claude, then shut down |
| wait for claude to finish and then shut down | watch claude, then shut down |
| track claude and shut down the laptop | watch claude, then shut down |
| give claude this task fix the login bug | **chat model** |
| give claude this task, fix the login bug. | **chat model** |
| give codex this task, write the tests | **chat model** |
| give antigravity this task, update the readme | **chat model** |
| give cloth this task, fix the login bug | **chat model** |
| give codecs this task, write the tests | **chat model** |
| give anti-gravity this task update the readme | **chat model** |
| give this task to claude fix the login bug | **chat model** |
| give claude a task | **chat model** |
| assign claude to fix the login bug | **chat model** |
| have claude fix the login bug | **chat model** |
| get claude to fix the login bug | **chat model** |
| let claude fix the login bug | **chat model** |
| make codex write the tests | **chat model** |
| ask claude to fix the login bug | task for claude: "fix the login bug" |
| ask codex to write the tests | task for codex: "write the tests" |
| ask antigravity to update the readme | task for antigravity: "update the readme" |
| tell claude to fix the login bug | task for claude: "fix the login bug" |
| tell claude fix the login bug | task for claude: "fix the login bug" |
| send this to claude fix the login bug | **chat model** |
| use codex to write the tests | **chat model** |
| open claude and fix the login bug | open the app "claude and fix the login bug" |
| open claude and tell it to fix the login bug | open the app "claude and tell it to fix the login bug" |
| start codex on the login bug | open the app "codex on the login bug" |
| open claude | open the app "claude" |
| open codex | open the app "codex" |
| open antigravity | open the app "antigravity" |
| connect claude | **chat model** |
| connect codex | **chat model** |
| hook up all agents | connect all agents |

To repeat: feed the same lines to `parse_deterministic` in a unit test. Plan 266 turns this list into a permanent test.
