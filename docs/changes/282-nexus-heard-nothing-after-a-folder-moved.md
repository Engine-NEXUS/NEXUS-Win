# 282: NEXUS heard nothing after a folder was moved, and did not say so (2026-12-26)

## What the owner saw

"Shut down the laptop" did nothing: the orb went to "thinking" and stayed there until the key was pressed. After power-on
NEXUS asked whether to reopen yesterday's apps, and neither "yes" nor "no" had any effect.

## What the daily copy's log showed (23 to 25 December)

1. **No speech engine was left.** Groq answered every request with 401 (the saved key is no longer accepted). The local
   engine could not start: the build had the path of its Python fixed inside it (`A:\NEXUS\wt-wake\.venv`), and that folder
   was moved on 24 December when `A:\NEXUS` was tidied up. `lazy_stt: no Python interpreter found`, more than 100 times.
2. **It waited anyway.** `stt.rs` asked the engine that could not start 40 times, up to 2.5 s each. The message said
   "20 s"; one command took 101 s (22:55:37 to 22:57:18), with "thinking" on the screen.
3. **It did not say why.** The explanation went out as a background notice, once per run, and the notice policy dropped it:
   `'stt_unavailable' not spoken (rate_limited)`.
4. **The start-up check said `[OK] STT`** all the time.
5. **The answer window of a question closed after 1.5 s, every time.** At the end of a question Rust opens the microphone
   and closes it again unless the screen claims it. The follow-up window claims it; the window of a question that waits for
   a yes or no (`openPendingOfferWindow`) never did. All 4 start-up questions in the logs: `not claimed by the screen`. The
   same window is used for "Shut down anyway, sir?" and every other yes/no question.
6. **At power-on the question came before the microphone.** In 3 of those 4 the microphone delivered its first sound up to
   4 s after the question had ended.

7. **A late "no" was thrown away** (found by the live test of this change). The window of a question ends 10 s after it
   opened unless speech was heard, and speech that was already being transcribed did not count. The local engine needs
   about 2 s for a short answer, 7 s while it is still loading.

## What changed

- `lazy_stt.rs`: the Python path of the build is only the first place to look. Then comes the `.venv` beside the speech
  server that is started, then an installed Python. (A contributor copy still uses only its own.) `start_stt` returns why
  it cannot start. An engine that crashed is noticed and started again; it used to count as running until the next restart.
- `stt.rs`: an engine that cannot start is an error at once. Waiting for a loading engine really ends after 20 s. One
  command never spends more than 35 s plus its own length in speech-to-text, whatever goes wrong behind it.
- A command that could not be turned into words gets its reason as the spoken reply, every time (`stt_error` in
  `stt:transcript`, `sayWhyNotHeard` in `recorder.ts`), and the turn ends. A rejected Groq key is named as such.
- The start-up check of the Groq key is remembered when it says 401, so the local engine is warm for the first command, and
  a rejected key counts for 6 hours (was 30 minutes; a new key ends it at once).
- At start-up, when the local engine is the one that is needed and it cannot start, NEXUS says so without being asked.
- The connection table shows `[!!] STT` with the reason.
- Every explicit start of a capture adopts the one Rust opened (`commands::start_stt_capture`), also when it lands in the
  instant before Rust noted it.
- Speech that is being transcribed counts as heard, for as long as that takes (`turn_pending`, 5 s before). This also keeps
  the call key a "cancel" during a slow transcription.
- The local engine, when it is the one needed, starts loading before the start-up question and not 20 s after the start.
- An arriving answer ends the timer of its window, so the timer cannot close whatever listens next.
- The start-up question waits (up to 25 s) until the microphone delivers sound. If it never does, the question is not asked;
  "reopen my apps" still works.

- `scripts/update-swap.mjs`: a build that follows an interrupted one no longer fails at its last step while NEXUS runs.

## Tested

- Live in the isolated copy (`scripts/test-answer-and-no-engine-e2e.mjs`), with Windows-voice speech played through the real
  microphone path and the real local engine:
  - `answer`: the start-up question, "No" spoken 4 s after it ended: heard, answered "As you wish, sir." Then "shut down the
    laptop": heard and routed to the power command in 4.7 s including the 2.2 s of speech. Power actions are switched off
    in that profile, so the shutdown itself did not run.
  - `no-engine` (a speech server that crashes at start): the reason is spoken 2.7 s after the last word (101 s before), and
    the orb goes back to idle.
- Vitest (1445), the type check, four repository gates, the dead-code ratchet and 4047 Rust tests. That Rust run failed one
  source-text test in `typing.rs`; it was corrected and passed in a rerun of 346 tests. Left out: the agent-hook, agent-follow-up,
  Kokoro, benchmark, probe and live tests. `ci-local.mjs` was not run as a whole.
- The daily copy, built from the main checkout and swapped in on 2026-12-26 (identity 96e694092c85a9f4): the local engine was
  ready 5 s after it was started, wrote two recorded sentences correctly, and the microphone delivered sound.

## Not tested

- The shutdown itself. A real power-on, and the owner's own voice and microphone.
- Groq with a valid key: the owner has to save a new one in Command Hub, API Keys. Until then every command uses the local
  engine, which is slower (about 1 to 2 s for a short command) and weaker with names.
