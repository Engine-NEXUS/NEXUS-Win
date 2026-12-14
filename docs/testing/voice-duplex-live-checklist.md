# Voice duplex: live checklist for PR 1 and PR 2 (2026-12-14)

Everything in changes 244 to 248 was tested offline only (unit tests, source checks, a clean build of each commit). **No audio was heard
and no latency was measured.** This is the protocol for the owner after a rebuild. Plan: `docs/features/242-voice-duplex-listening-and-barge-in-plan.md`.
Research: `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`.

## 0. Before you start

- Build and start the personal copy the usual way (`nexus build`, `nexus start`). Use `scripts/run.ps1` so the log lines below are shown
  (`[TURN]`, `[BARGE]`, `[AEC]`, `stt-capture:` and `barge-in:` lines).
- Laptop speakers at about 70 % volume and no headset for the echo tests (the hard case); then repeat once with a headset (the easy case).
- Keep a paper tally: for each test write what you said, what NEXUS did, and the log lines. Do the "before" run on the previous build if you still have it.
- All switches are in `settings.json` and default on: `followUpRustOpen`, `bargeEarlyStop`, `bargePause`. To compare, set one to `false`, restart, repeat.

## 1. Follow-up answers keep the first word (changes 244)

| Step | Do | Expect (log) | Pass |
|---|---|---|---|
| 1.1 | "Nexus, shut down my laptop." (it asks to confirm) and answer **at once**, before the question has quite ended: "yes" | `stt-capture: follow-up seeded with N ms recovered since the reply ended` **or** `follow-up claimed (opened by Rust at the end of the question)`; the transcript is "yes" | the first word is present; no repeat needed |
| 1.2 | Ask something that makes NEXUS ask "which one?" and answer "the second one" immediately | same lines; transcript "the second one" | the whole phrase |
| 1.3 | Repeat 1.1 ten times, answering at different moments (during the last word, right after, 1 s later) | no `early capture not claimed by the screen` line | 10 of 10 answers heard whole |
| 1.4 | Say nothing after a question | a capture opens, the no-speech timeout ends it, the orb leaves | nothing stays open |
| 1.5 | In Ghost mode answer a question | the hot-mic loop behaves as before (no `seeded` line from the follow-up path) | unchanged |
| 1.6 | During a meeting or paused state NEXUS asks something | no early capture | none opened |

Failure reading:
- `early capture not claimed by the screen` on normal follow-ups: the screen is slower than 1.5 s. Raise `PREOPEN_CLAIM_MS` or find the slow step.
- A transcript that starts with NEXUS's own last words: the seed holds echo. Note the exact text; tune `FOLLOWUP_SEED_MAX_MS` and the post-reply tail.
- A follow-up that opens when it should not (offer window, error reply): the claim-or-abort closes it after 1.5 s; check there is no stray listening orb.

## 2. The echo canceller (changes 245) — read this before judging 3 and 4

1. Make NEXUS speak a long reply (more than 8 s) while you stay silent.
2. Find the line `[AEC] reply: N frames, mic rms a -> b, erle X dB`.
   - ERLE above about 10 dB: the canceller works; the pause (section 4) is safe to keep.
   - ERLE below about 3 dB, or the mic level barely drops: it cancels almost nothing on this laptop. Set `bargePause` to `false`.
3. The line also says "(reference over the 60 s cap was refused)" only for replies over 60 s.
4. While NEXUS speaks, do not talk: there must be **no** `[TURN] barge onset` line (a false onset on its own voice is the failure to count).
   Count false onsets per 30 minutes of normal use at 70 % volume; plan 195's target is at most 1.
5. In the first 400 ms of a reply a real interruption is deliberately ignored (warm-up).

## 3. Remember only what was heard (changes 246)

1. Ask "tell me about the weather and then the news", let NEXUS speak, and say "stop" after the first sentence.
2. Ask "what did you say about the news?".
3. Expect: the thread holds the reply cut at the last heard word with `...[cut off]` (look at `%APPDATA%\com.nexus.assistant\conversation.jsonl`); the answer does not invent the unheard part.
4. Log: `memory: the cut-off reply is remembered only as far as it was heard`.
5. Negative cases: interrupt with a filler ("hmm") so the outcome is `resume`: the thread must stay whole.

## 4. Pause instead of duck (changes 248)

| Step | Do | Expect | Pass |
|---|---|---|---|
| 4.1 | Over a long reply say "wait" | the sound stops at once (not a quieter voice); `[BARGE] stop` line | stops within a fraction of a second of speaking |
| 4.2 | Over a long reply cough or say "hmm" | the voice pauses, then continues **from the same word** within about a second of your sound ending; `[BARGE] resume` | no restart from the beginning; no skipped words |
| 4.3 | Over a reply say "open notepad" | the voice stops, Notepad opens, no leftover pause | clean |
| 4.4 | Let a TV or a podcast play at normal volume while NEXUS speaks | count pauses caused by the TV | few; if many, set `bargePause` to `false` |
| 4.5 | Barge-in during a reply that is **not** from the echo canceller path (headset unplugged, canceller idle) | the old duck to 25 %, no pause | duck only |
| 4.6 | Leave a pause with no decision (talk for 10 s over it) | at the latest after 12 s the voice plays on | never stuck silent |

Record from the `[BARGE]` lines: `onset->decision ms` (target well under 1 s for a stop), and the session totals `stop`, `route`, `resume`, `dropped`.
A high `resume` count with the pause switched on means audible false pauses.

## 5. Stop from the first words (changes 247)

Only applies when the local speech server is already running (or `localSttOnly`, or a Deepgram key with captions on). Check first: the log shows
`stt_stream: this turn's live captions come from Local` at a barge capture.

1. Over a reply say "stop". Expect `[TURN] barge early stop from the partial "stop"` before the final transcript, and the voice cut.
2. Say "wait, open notepad": the voice stops early; the command still runs from the final transcript.
3. Say "yes" over a question reply: **no** early stop (replies wait for the final transcript).
4. With only Groq configured nothing changes: no `early stop` line, the old path.

## 6. What to send back

- The `[AEC] reply:` lines of five replies (ERLE).
- The `[BARGE]` lines of a session (onset to decision, totals).
- The count of repeated answers before and after (section 1.3).
- The count of false pauses per 30 minutes (4.4) and any stuck silence.
- Any of the log lines marked as a failure above.

With these, plan 195's gates can be judged (C0 measurement), and the open items in plan 242 section 7 decided: resume timeout, early intent from partials,
the Windows 11 OS echo cancellation, and whether `streamAnswers`, Smart Turn and the 1000 ms post-reply wake mute defaults change.

## 7. Rollback

| Behaviour | Switch (settings.json) |
|---|---|
| Rust opens the answer capture | `"followUpRustOpen": false` |
| Stop from the first words | `"bargeEarlyStop": false` |
| Pause instead of duck | `"bargePause": false` |
| Follow-up seeding, echo canceller keeps its filter, remembering only what was heard | no switch: revert the commit (changes 244 first half, 245, 246) |
