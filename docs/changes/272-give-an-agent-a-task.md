# 272. "Give Claude this task" opens Claude and it starts

Plan 266, phase 4.

## What was wrong

- Claude and Codex worked invisibly through a helper that needs Node.js and a 68 MB download. Antigravity got nothing but the
  clipboard, although its command line takes a task.
- The user's words were wrapped in a long template asking for "exhaustive unit tests", also for "update the readme".
- "This task" was never looked for: without words, NEXUS only told the user how to phrase it. Without a project in front it gave up.
- NEXUS said "I have started" as soon as a process existed.
- Three lists of agents, which did not agree.

## What changed

- **A window that starts by itself** in the project folder: Claude, Codex, Antigravity, Gemini and OpenCode. No shell command is put
  together from speech; the task is one argument. NEXUS answers none of the agent's safety questions.
- **The user's own words**, with their capital letters. Only a text that begins like an option or a command (`-`, `/`, `!`) gets
  "Task: " in front.
- **"This task"**: the words, else the selected text, else copied text after reading its beginning back, else "What should Claude
  Code do, sir?", and the next sentence is the task. Copied text under four words is ignored: it could be a password.
- **Which project**: one named at the end ("... in the zync project"), else the editor in front, else a question that offers the last
  one. Only a folder with exactly that name counts, never a similar one.
- **Only what was seen**: "Opening Claude Code in zync, sir." After ten seconds without the agent's own report NEXUS says that it cannot
  see it start, that it is not signed in (Claude, Codex), or that its window closed again. If all went well it says nothing more.
- **In the background** stays: "..., and do it in the background". Aider and Hermes always work that way. Without the helper
  the agent's own background mode is used, with file changes allowed unless the policy says read-only.
- **One table**: `coder/registry.rs`. The list of forbidden options has the current names.
- **Command Hub**, Agent Island: what a task does for each agent, and a Test button that opens it in an empty folder and asks for
  one word.

A trap on the way: NEXUS sends its own output to its log file, and a child inherits that. The agent would have drawn its screen
into the log and found no keyboard. It is now started without handles to inherit.

## Tested

- The real programs on Linux with a stand-in server and no account: Claude Code 2.1.358, Codex 0.180.0, Gemini CLI 0.74.1 and
  OpenCode 1.19.6 sent a task with quotes, `&`, `%PATH%`, umlauts, a line break and a leading option by themselves and unchanged.
  In a trusted folder Claude and Codex needed 0.3 and 0.7 seconds. In a new folder both first ask whether to trust it.
- The starter itself, built for Windows and run under Wine as NEXUS does it (output going to a log): the agent has its own window
  with a keyboard, the log stays clean, the task is one argument, and nothing in it runs. With an `.exe` it arrives unchanged.
- New unit tests for the table, the start, the folders, the questions and every spoken line. All Rust unit tests on Linux: the
  same 7 fail as in changes 269 to 271. All 1,436 front-end tests, TypeScript and the gates.
- Unused code: no new finding in a Linux build. The gate itself compares a Windows build and was not run.

## Not tested

- **Nothing ran on real Windows**, with a real account, or by voice. The two-second goal was not measured.
- **Antigravity's `agy`** was not tried; its options come from its documentation.
- Behind a `.cmd` file (agents installed with npm) a line break becomes a space. Under Wine, text between two `%` signs was also
  lost there. Whether real Windows does the same is not known.
- Reading the selected text, and the Test button, need Windows.
- Folder names are compared as written. A project whose name speech-to-text spells differently is asked about.
