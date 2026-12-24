# 04. Connecting agents and giving them tasks

## What the owner wants

"Give Claude this task", "give Codex this task", "give Antigravity this task": the agent opens and starts at once.

## Two different things that look like one

| | Direction | State today |
|---|---|---|
| **Connection** (hooks) | the agent reports to NEXUS: finished, needs you | built for 12 agents; found and connected automatically (`agent_autohook.rs`) |
| **Task** | NEXUS gives the agent work | works for few agents, invisibly |

An agent can be shown as connected and still not be able to take a task. The Command Hub does not say this.

## What happens to a task today

| Agent | Path | Result |
|---|---|---|
| Claude | background helper (Node), started with the task | works in the background; **no window opens** |
| Codex | same helper; the task is typed into a hidden terminal | same; needs approval of hooks once |
| Aider, OpenCode, Gemini, Hermes | same helper | same |
| **Antigravity**, Cursor, Windsurf, Trae | copied to the clipboard | the owner has to paste it |

And before all this, "give ..." is not understood (see [02](02-command-understanding.md)).

Further findings:

- "Connect Claude" and "connect Codex" are not understood; only "hook up ..." is.
- The helper needs Node.js and downloads about 68 MB on first use. The first task therefore cannot start "without delay".
- Without a detected project folder NEXUS refuses. That is right: the agent would otherwise work inside NEXUS's own folder.
  But it should ask which project, and offer the last ones.
- The owner's words are wrapped in a long English template that asks for "exhaustive unit tests" and "cargo test", also for
  "update the readme". It changes the task and costs the owner's agent credits.
- That template has many lines and is typed into Codex's terminal. If Codex takes the first line break as "send", it starts
  with only the title. **Not tested.**
- `coder/agents.rs` says that Antigravity's options are not verified. They are documented now.

## What the agents offer (checked 2026-12-23)

| | Claude Code | Codex | Antigravity |
|---|---|---|---|
| Visible window with a first task | `claude "task"` | `codex "task"` | `agy -i "task"` |
| In the background | `claude -p` | `codex exec` | `agy -p` |
| May it change files in the background by default? | **no**, since 2.1.302 it starts in manual mode | **no**, read-only | yes, inside the project |
| Allow file changes, checks stay on | `--permission-mode acceptEdits` | `--sandbox workspace-write` | `--mode accept-edits` |
| Link that opens it | yes, waits for Enter | yes (desktop app), waits for Send | none documented |
| Reports the end of a turn | Stop hook | Stop hook, after approval | Stop hook, with "fully idle" |

Two results matter:

1. **Links are not enough.** Both links fill in the text and wait for a key press. "Automatically" needs a real start with the
   task on the command line. Typing the Enter key for the owner would work around a safety step, so NEXUS does not do that.
2. **The background start of Claude outside the helper cannot edit files by itself** (`claude -p` with no permission mode).
   It can finish without having changed anything. The helper sets "edit"; the direct path does not.

Whether `codex "task"` sends the text at once or only fills it in is not stated in what we read. Test it first.

**Tested 2026-12-24** (Linux, stand-in server, no account): Claude Code 2.1.358, Codex 0.180.0, Gemini CLI 0.74.1 and OpenCode
1.19.6 send the task by themselves and unchanged. Claude and Codex first ask whether a new folder may be trusted, and wait.

## Design

1. **One table of agents**, used by speech, hooks, tasks and the Command Hub: names and mishearings, program, visible start,
   background start, link, hook, what was tested and on which version.
2. **Visible by default.** Open a terminal in the project folder with the agent and the task. The owner sees it work, can
   answer its questions and can go on typing. The background way stays as an option ("in the background").
3. **Start without a shell.** The task is one argument, never part of a command line that is put together as text. This keeps
   the rule about shell strings and stops a spoken sentence from becoming a second command.
4. **Safety checks stay on.** `BYPASS_FLAGS` stays, with the new names of these options added.
5. **The owner's words, unchanged.** Add only the project folder. The template becomes an option.
6. **What is "this task"?** In this order: words after the name; selected text; the clipboard, only after reading its first
   words back; otherwise ask "What should Claude do, sir?" and take the next sentence as the task.
7. **Which project?** The front window, then the last project used, else a short list. Never guess for a task that edits.
8. **Report what was seen.** "Claude is working on it" only after the process runs **and** its start report arrived. After ten
   seconds without one: "Claude opened, but I can't see that it started."
9. **Test button per agent** in the Command Hub: found, signed in, connected, last report, can take tasks. It opens the agent
   with a harmless task in an empty folder.

## Speed

Goal: the window is visible within 2 seconds of the end of the sentence. This is a goal, not a measurement. It needs
no Node.js on the visible path, and the project folder found before the sentence ends.
