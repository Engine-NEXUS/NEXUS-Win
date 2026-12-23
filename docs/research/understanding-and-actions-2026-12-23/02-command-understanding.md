# 02. Command understanding

## What the owner sees

- "Power off the laptop" gets an explanation of how to do it.
- "Type for me" or "do that for me" does not start Ghostwriter.
- The same feature works with one wording and not with another.

## How it works today

`intent_parser.rs::parse_deterministic` (about 13,700 lines in the file) tries hand-written grammars one after another. If
none matches, `orchestrator.rs::try_power_and_howto` tries how-to questions and likely mishearings of "shut down". If that
fails too, the sentence goes to the **chat model**, which can only talk. That last step is why a command turns into an
explanation.

## What 93 sentences did

All results are in [08](08-sentence-probe-results.md). Grouped:

| Group | Works | Does not |
|---|---|---|
| Shut down | shut down, power off, turn off, switch off, shot down | "power **of** the laptop", "turn **of** my laptop", "laptop off" → chat |
| Misheard shut down | sit down, shirt down, chat down → NEXUS **asks** "Did you want me to shut down?" | |
| Close / shut the laptop | | "shut the laptop", "close the laptop" look for an **app** called "the laptop" |
| Typing | all 16 tested wordings start Ghostwriter | "do that for me", "do it for me" → chat |
| After the agent | 11 wordings with the right name | every one with "cloth", "codecs", "plot", and "... **sit down** the laptop" → chat |
| Give a task | "ask / tell X (to) ..." | **every** other wording: give, assign, have, get, let, make, send, use → chat |
| Connect an agent | "hook up all agents" | "connect Claude", "connect Codex" → chat |
| Open and do | | "open Claude and fix the login bug" looks for an app called "claude and fix the login bug" |

So in the current code "power off the laptop" and "type for me" **do** work when heard correctly. If they fail on the
laptop, the words were heard wrong ([01](01-speech-to-text.md)) or the installed copy is older than this code. The log line
of such a turn shows which.

## Root causes

1. **Every feature repairs mishearings by itself.** "ask cloth to ..." is repaired (`hear_claude`, only after ask, tell or
   run with). `watch_power.rs` repairs only "cloud". The two do not share anything, so the same word works in one sentence
   and fails in the next.
2. **Lists of wordings, not meanings.** Task giving accepts three verbs. Nobody thought of "give".
3. **The last step cannot act.** When the grammars fail, a model that has no actions answers. It should first be asked
   *which NEXUS action was meant*.
4. **Greedy app opening.** "open X" takes the rest of the sentence as the name of an app.

## Design

Four layers. Each sentence stops at the first layer that is sure.

```
heard text
  1  repair      one shared table for names and small words, used by every grammar
  2  grammars    today's code, unchanged where it works
  3  catalogue   choose ONE action from a fixed list, or "none", or "not clear"
  4  chat        only when layer 3 says it is a question or small talk
```

### Layer 1: shared repair

- Agent names by sound: cloth, cloud, clod, plod, plot, claw → Claude; codecs, codex's, kodak's, cadets → Codex;
  anti gravity, anti-gravity → Antigravity.
- Only in a place where an agent name can stand: after give, ask, tell, after, when, once, wait for. "Buy cloth" and
  "upload it to the cloud" must stay as they are. The existing tests for this are kept and moved.
- "power / turn / switch **of** the laptop" → "off".
- The original text stays in the log next to the repaired text.

### Layer 2: missing wordings

- Tasks: give, assign, hand, send, pass, have, get, let, make, use, start, put ... on; and "open X and ...".
- "shut / close the laptop" is **asked**, not obeyed: it can mean the lid.
- In "after Claude ... sit down the laptop" the second half uses the same loose matching as a direct command, and asks.

### Layer 3: a catalogue of actions

One data file lists every action: its name, what it does, ten to twenty example sentences, the values it needs, and its
risk. It serves three uses: the model's fixed list of choices, the test set, and the help page.

When layers 1 and 2 find nothing, a small fast model is asked to choose from this list. Rules:

- The answer must be one entry of the list, `none`, or `unclear`. Anything else counts as `unclear`.
- The values it returns (agent, task, app) must be words of the sentence. Invented values are thrown away.
- The model only **chooses**. The normal Rust code acts, with its normal checks.
- It is asked only when the sentence looks like a request, because the free chat limits are small too (about 100 requests a
  day for each model).
- Without internet, or after 1.2 seconds, NEXUS says "I didn't catch that as a command, sir" and does not explain how to do
  it by hand.

### How sure must NEXUS be?

| Risk | Examples | Layer 2 | Layer 3 |
|---|---|---|---|
| Harmless | open an app, show PRs, start typing | do it | do it |
| Changes something | close an app, give an agent a task | do it | say what will happen, then do it |
| Hard to undo | shut down, restart, delete, send, merge | today's rules | always ask |

### "Do that for me"

The sentence has no content of its own. If NEXUS has just offered something, it means yes. If a text field is in front, NEXUS
asks "Shall I type for you, sir?". Otherwise it asks "What should I do, sir?". It must not start typing by itself, because
in most situations the sentence means something else. The owner asked for Ghostwriter here; a "yes" could be remembered for
this exact sentence, as shutdown phrases already are.

## What must not change

- "Type for me" wordings stay in `typing_request.rs` only.
- Ghost mode obeys at once and without the wake word.
- No sentence that failed to match may claim that something was done.
