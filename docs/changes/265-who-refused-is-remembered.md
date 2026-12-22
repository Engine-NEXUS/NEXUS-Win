# 265: NEXUS remembers which cloud service refused (2026-12-22)

Step 2 of the faster-responses plan (`docs/features/265-faster-responses-plan.md`).

## What was wrong

When a cloud service refuses (daily limit used up, key rejected), asking it again costs a round trip and gets the same
answer.

- **Commands** uploaded every sentence to Groq first, even while Groq was refusing, and only then used the local engine.
- **Answers** forgot a refusal at once. Every question asked the refusing model again before the next one.
- **The wake check** did remember, but in one shared note. Groq counts its limits per model, so the note mixed up the
  wake check's model with the commands' model. A refusal by Deepgram also counted as one by Groq.

## What changed

- New `cloud_refusals.rs`: one record per service **and** model, kept across restarts (`cloud_refusals.json`).

  | Reply | Not asked again |
  |---|---|
  | 429, limit reached | until the time the service gives; without one, 30 minutes for speech and 1 minute for answers |
  | 401 or 402, key rejected | the whole service, 30 minutes or until another key is saved |
  | 403, not allowed | this model, 30 minutes |
  | 404, model retired | this model, 6 hours |
  | timeout, network, 5xx | not remembered |

- An answer from a model clears its mark. Saving another key clears the service, whichever screen it was saved on.
- Commands, dictation and live captions skip Groq while the **command** model refuses. The wake check looks only at its
  own model. A rejected key counts for both.
- Answers skip refusing models, whole or streamed, and also in the Ghost planner and background work.
- **A mark can cost time, never the answer.** If every answer model refuses, the one that is free first is still asked.
  If the local speech engine fails too, Groq is asked after all.
- While Groq refuses, the local engine is started before the command arrives.
- The log says `[REFUSED] groq whisper-large-v3: HTTP 429, not asked again for 864 s`, and `[QUOTA] groq ...: 57 of 100
  requests left` after each reply that carries the number.

To switch it off for commands and answers: `"rememberRefusals": false` in `settings.json`. The wake check always
remembers, as before.

This builds on the fix of the same day for rejected keys (PR 122) and keeps its behaviour for the wake check.

## Tested

- `cloud_refusals`: every rule in the table, restart, a wrong clock, all models refusing.
- `router`: against a stand-in server, the first question makes two requests, the next one only one, for whole and
  streamed answers; a new key and the setting restore the old order.
- `stt_groq`: a limit marks only the model that was asked, a rejected key marks both.
- Undoing each rule makes a test fail.
- The whole app and its tests type-check for Windows.

## Not run live

- No real refusal by Groq, Gemini, Cerebras or Deepgram since this change; no Windows run of the app.
- The time saved is not measured.
- How well the local engine understands the owner's commands. It is now used at once while Groq refuses, as it was
  before after the failed upload.

## Live check

With Groq refusing, say three commands. The log should show one `[REFUSED]` line at most, then
`Groq refused lately, using the local engine at once` for each command.
