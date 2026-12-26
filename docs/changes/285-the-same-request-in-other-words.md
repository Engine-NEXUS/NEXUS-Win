# 285: The same request in other words, and the laptop itself (2026-12-26)

The owner: "Whatever command it might be, if that command means that feature, that feature should work. It shouldn't say
I don't know this, I can't do that for you, though the meaning is the same." And: "It is still working even though I have
closed something. Check others."

## What was wrong

- Every feature has its own grammar with a few sentences. Any other wording went to the chat model, which can only talk.
  Of 915 everyday sentences (`src-tauri/tests/fixtures/wordings/wordings.txt`), 518 reached the right place. "Can you
  pause the music", "check my email", "track Claude" and "which agents are running" did not.
- NEXUS could not change the volume or the brightness, and did not know the time, the date, the battery, the free space
  or the memory of the laptop. The chat model answered instead: "I don't have access to your hardware details, sir".
- A loose grammar took any words as a name: "show me my chat with mom" was an app called "me my chat with mom".
- A sentence nothing understood could be answered with "On it, sir" or "Right away, sir", although only a chat model got it.
- The same mistake as with closed agents (change 283) in two more places: the agent-watch helper that an earlier NEXUS
  left behind, and the admin model, counted as running for the rest of the session after they had stopped.
- The delay log timed a notice ("Claude Code has finished") as the answer to a command that had been cancelled, which
  looked like answers of 14 to 25 seconds.

## What changed

- `rephrase.rs` (new): takes off the words around a request ("can you ... for me please", "I want you to ..."), then one
  rule for the whole sentence gives a sentence the grammars know. It runs when no grammar matched, and before the
  loose ones. It does nothing itself, and a name in the result is always one the user said. Confirmations (send, merge,
  shut down) are untouched, because the known sentence takes the normal way.
- `laptop.rs` (new): volume, mute and brightness, answered from what was read back afterwards; time, date, battery, storage,
  memory, processor, graphics card, Windows version, network, address, uptime.
- "What is my locker number" is read from the saved memory on the laptop. "Keep in mind that ...", "make a note
  that ..." save it.
- "Which agents are running" gives the live state of all of them.
- "Find report.pdf" looks in Downloads, Desktop and Documents.
- Weather goes to a web search. The chat model now gets the current date and time, and is told to say when it cannot know
  something live.
- Wi-Fi, Bluetooth, dark mode, night light and airplane mode open the Windows page for them: NEXUS does not switch them.
- Spoken alarms (change 262), saved unfinished on `wip/spoken-alarms-and-screen-tour`, are brought in.
- "Minimize Spotify" minimizes that app; "open the recycle bin" opens the folder. NEXUS never empties it.
- The local speech engine is told the names it must know (Claude, Codex, Antigravity, WhatsApp ...). "Track Claude" came
  back as "track clod" and "Codex" as "codec"; ten ordinary sentences with "cloud", "cloth" and "code" stayed as said.
- Any sentence with the letters "list" opened the pull requests ("play my playlist", "she is a journalist"). Now only the
  word "list", in a sentence about pull requests or about nothing else.
- "On it, sir" is no longer said to a sentence that was not understood as a command.
- The agent-watch helper and the admin model are looked at again before they count as running.
- A cancelled capture no longer counts as a turn in the delay log.

## So that it stays right

`wordings::every_wording_reaches_its_feature` runs these sentences through the real parser on every CI run:

| File in `src-tauri/tests/fixtures/wordings/` | Sentences | Right on the first try | Now |
|---|---|---|---|
| `wordings.txt`, the list the rules were written for | 954 | 518 of 915 before the change | all |
| `unseen.txt`, written before the parser had seen them | 187 | 166 of 188 (88 percent) | all |
| `unseen-2.txt`, a second such set, written later | 131 | 121 of 131 (92 percent) | all |
| `mentions.txt`, talk that only contains a command word | 70 | 69 of 70 did nothing | all |

The honest number for a wording nobody thought of is the first try of the last blind set: about 9 in 10, not all. A
sentence that is missed goes into `wordings.txt`, and the rule for its family is widened. "What did mom say" was taken out
of `unseen.txt`: it stays talk on purpose.

"Let me know when Claude is done" has a result of its own in these files (`only tells`), so it can never again become the
plan that shuts the laptop down without a test failing.

## Tested

- The four sets above, and 119 sentences that were really heard in the owner's room (they stay on the laptop): apart from
  greetings, only "Open the whatsapp never switch" started something.
- 40 commands spoken by two Windows voices through the real local speech engine: all 80 reach the feature the written
  sentence reaches.
- The facts about the laptop, read on the owner's laptop. Volume and brightness were read, not changed.
- Unit tests of the changed modules, the frontend tests, and the CI checks that can run on this laptop.

## Live, in the isolated copy of the full app (2026-12-26, 33 typed turns, two rounds)

The first round found three faults that no unit test had shown:

- "Brightness up" made the screen brighter and then said it had not: Windows reports the old level for a moment. It now waits
  up to 1.2 seconds for the new one.
- "Keep in mind that my locker number is 42" was saved, but "what is my locker number" looked under another name, and the
  question went to the cloud model. It is now answered from the laptop (`core_value_spoken`).
- "Minimize character map" was not understood, because only a short list of apps was known. Any app name works now, and the
  answer says so when no such window is open. Checked with a real window.

The second round was right on all turns: volume and brightness up and down, saved facts, alarms set, listed, cancelled and
stopped. The alarm rang, was silent while NEXUS spoke, and stopped on "stop the alarm". Spoken answers started 0.2 to 0.6
seconds after the text was ready (once 1.1, the first one after the start).

## In the daily copy

Built from this checkout (identity 716041bb6c4a5500) and started at 22:18. The local speech engine that runs with it hears
"Track Claude", "Is Codex still working" and "Stop tracking Claude" as said.

## Not tested live

- No command was spoken aloud by a person to this version yet, and the test copy was muted, so nobody has heard the alarm.
- Opening and closing an app in other words: typed test turns leave that step to the screen, only a spoken one does it.
- Local speech recognition takes about 2.4 seconds for a short command on this laptop (six recordings, quiet machine). Turning
  speaker recognition off did not help. The cloud engine is the quick one, and the saved Groq key is refused (401).
