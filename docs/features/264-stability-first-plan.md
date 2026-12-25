# 264: Stability first (plan, 2026-12-22)

**Status:** step 1 built and proven on the branch (installer built, installed and removed); the docs site can only be proven after
the merge; steps 2 to 5 not started. Checked against `main` at `f3217ec`.

**Goal:** a green `main`, no slowdown once the free Groq quota is used up, and a wake word that can decide on the
laptop. No new features until steps 1 to 5 are done.

It builds on plan 252 (on-device wake check) and the open PR 111 (speed plan). Where PR 111 differs from the code,
this plan follows the code; see "Corrections to PR 111".

## Order

| Step | Result | Pull requests | Needs the owner |
|---|---|---|---|
| 1 | `main` is green: installer job and docs site | 1 | merge |
| 2 | The six open PRs are merged, updated or closed | existing ones | decisions, merges |
| 3 | A provider that refused is not asked again until its time is up | 2 | one short live check |
| 4 | The on-device wake check decides the clear cases | 1 or 2 | ten recordings, a day of use |
| 5 | Answers are spoken while they are being written | 1 | 20 spoken questions |

Steps 1 and 3 do not depend on each other. Step 4's recordings can start today: the code is already on `main`.

## Step 1: make `main` green

### 1a. Installer job

**What happens** (run 50744724355, 2026-12-21): all 4,270 Rust tests pass. Then setup reports WebView2 as missing,
winget answers "Found an existing package already installed", setup checks again, still finds nothing and stops.

**Likely cause, not proven:** the check in `scripts/contributor-cli.mjs` (`inspect`, "WebView2 runtime") lists the
EdgeUpdate `Clients` registry keys and keeps those whose `name` value contains "WebView2". A runtime whose key has no
such name is missed. A failed or slow PowerShell call looks the same, because `probe` returns an empty string for
both.

**Change**
- Read `pv` directly from WebView2's fixed client key `{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}` in the three registry
  places (HKLM, HKLM WOW6432Node, HKCU). Accept any version except empty or `0.0.0.0`.
- When a check still fails after installing, name the failed checks in the error. Today it only says "Prerequisites
  still missing".
- Correct the `ci.yml` comment that says the runner has no WebView2.

**Second fault, found by running the job on the branch (run 50992045563, 2026-12-22):** WebView2 was found, then
packaging stopped with "Missing script: build". `nexus package` started Tauri in `src-tauri`, where Tauri picks the
first `package.json` below it: the agent-watch sidecar's. It now starts in the repository root. `nexus dev` had the
same fault. Reproduced and confirmed with the real Tauri tool.

**Result (run 50995252188, 2026-12-22):** the job is green and built both installers (exe 97.5 MB, msi 116.7 MB). The
smoke test after it had stopped before installing anything: `installer-smoke.ps1` could not handle a report path
without a folder, and the job does not fail on this step. Fixed. **Run 51000145082: 34 of 34
checks passed** (install in 44 s, uninstall leaves nothing behind). A failed check now fails the job. The app itself is not
started by this test.

**Tests:** in `scripts/contributor-cli.test.mjs`: found in each of the three places, absent, `0.0.0.0`, and the
error names the check. All 27 current tests pass and must keep passing.

**Proof:** the job runs only on a push to `main`, so a pull request cannot show it. Add a `workflow_dispatch` trigger
to `ci.yml` and allow it in the job's `if`, then run it on the branch before merging. The installer build and smoke
test have not been reached in the runs examined, so a later failure may appear next.

### 1b. Docs site

**Cause:** GitHub Pages runs Jekyll, which reads double curly braces in the docs as template code. One bad expression in
`docs/features/84-…md` stops the whole build.

**Change:** take the 11 documentation edits from PR 109 (they wrap such text in `raw` tags). Leave out its `ci.yml`
line: PR 116 already did that, and it is the only conflict.

**Keep it fixed:** add a small check to the CI gates that fails when a Markdown file under `docs/` has double
curly braces, or a curly brace followed by a percent sign, outside a `raw` block.

**Done when:** `ci` and `pages build and deployment` are both green on `main`.

## Step 2: clear the open pull requests

| PR | State | Recommendation |
|---|---|---|
| 117 typing with real keys | merges cleanly, CI green | **Merge first.** Then repeat its live test: it was not run live together with PR 115 |
| 111 speed plan | merges cleanly, docs only | **Close.** This plan takes over its next steps; its steps 6 to 9 are listed under "Later" |
| 109 CI and docs site | conflict in `ci.yml` | **Close** once step 1 is merged |
| 93 keep the user's volume | conflict in `volume.rs` | **Update and merge.** Small, fixes a real annoyance, and `main` does not have it |
| 94 Hand Mode alignment | conflicts in `AGENTS.md`, `hand/main.ts`, `hand/mod.rs` | **Update**, then test with a real camera before merging. Its own notes list two things that get worse |
| 89 spotlight onboarding | 70 files, 111 commits behind, conflicts in `commands.rs`, `voice_profile.rs`, `wakeword_oww.rs` | **Wait until step 4.** It touches the voice setup that step 4 depends on |

## Step 3: remember refusals

Groq's free plan allows this key 100 speech requests a day (Groq's own message, 2026-12-15). Once they are used up,
time is lost in two places.

**Corrected 2026-12-22:** the limit counts **per model**. Commands use `whisper-large-v3` and the wake check uses
`whisper-large-v3-turbo`, but both write to one shared note. The note must become one per model **before** commands
start to read it. Otherwise a used-up wake check would push every command onto the slow local engine.

### 3a. Speech to text

**Found while writing this plan:** the wake check skips Groq while it is refusing (`stt::cloud_stt_limited`), but
**the spoken command does not**. Neither `transcribe_audio` nor `raw_transcript` in `stt.rs` asks. So after the quota
is gone, every command is uploaded to Groq, refused, and only then sent to the local engine.

**Change**
- Keep one note per model (`note_cloud_limited`, `cloud_stt_limited`, the saved file).
- Leave Groq out of the route (`choose_route`) while the **command** model is refusing, for both paths. Deepgram still
  goes first when a key is set.
- Separate the two providers as well: today a Deepgram 429 calls `note_cloud_limited` too, which marks **Groq** as
  refusing. With the new skip, that would switch off a working Groq.
- Long dictation sends three pieces at once unless it is on the local engine, which does one at a time. While Groq
  is refusing, it must count as local (`transcribe_dictation`).
- Keep the existing rule that warms the local engine while Groq is refusing (`lazy_stt.rs`).

**Tests:** route choice with the limit on and off, with and without a Deepgram key, and in privacy mode; a Deepgram refusal, or
a refusal of the wake-check model, leaves Groq in the route. A stand-in
server test: after one 429, the next command makes no Groq request.

### 3b. Answers

**Cause:** `router.rs` turns a 429 or 401 into text and forgets it. The next question asks the same provider again,
in both `cascade` and `stream_question`.

**Change**
- A small in-memory record per **provider and model**. It must include the model, because Groq counts
  `gpt-oss-120b` and `gpt-oss-20b` separately.
- 429: skip until the retry time. Read the `retry-after` header, then the time in the message
  (`stt::retry_after_ms` already parses it), else 60 seconds.
- 401, 402 or 403: skip until the key changes.
- 404 (model retired): skip until restart.
- Timeouts and 5xx errors are not remembered.
- If everything is marked, ask anyway in the normal order. The record may save time but must never cause silence.
- Use it in `cascade`, `call_provider`, `stream_question` and `stream_raw`.
- Setting `cascadeRemembersRefusals`, default on. It must be a field in `NexusSettings`, or saving settings drops it.

**Tests:** each status above; the key changing; the time running out; one Groq model refused while the other still
answers; everything marked.

### 3c. Count before cutting further

Log Groq's `x-ratelimit-remaining-requests` once per reply. A day of that shows how many requests a turn really
costs. Cutting requests further (using live captions as the final text) is decided after that, because it can reduce
accuracy.

**Done when:** after a refusal, the log shows no further request to that provider until its time is up, and commands
go straight to the local engine. Live check: one session with the quota used up.

## Step 4: switch on the on-device wake check

**Now:** the check scores every candidate and logs `[WAKE-LOCAL] … verdict=`, but decides nothing
(`wakeLocalCheck` defaults to `shadow`). Without recorded takes there is no word score, so the verdict is always
"unsure".

1. **Owner:** Command Hub, Voice Lock: record the ten takes, ideally some at the desk and some across the room.
   Voice Lock itself can stay off.
2. **Owner:** use NEXUS normally for a day, including some time with a video or TV playing.
3. **Build** `scripts/summarize-wake-local.mjs`. It pairs each `[WAKE-LOCAL]` line with what happened next (woke and a
   command ran, woke and nothing followed, rejected) and prints how many real calls and false wakes each cut-off
   would give. A log cannot always tell a cancelled real call from a false wake, so the owner confirms the unclear ones.
   **Built**, see `docs/changes/279-…`. Logs from before that change do not count: they lack the needed voice score.
4. **Set the cut-offs** (`TAKE_YES`, `TAKE_NO` and the two voice margins in `local_wake_check.rs`) from that table.
5. **Switch on** with `"wakeLocalCheck": "on"` on the owner's laptop first. The default changes only after a week
   without a new problem.

**Pass mark for switching on:** in the day's log, no rejected room talk would have woken it, and no real call would
have been dropped. If both cannot hold, only "wake at once" or only "drop at once" is used.

**What this will not fix:** calls the wake model never notices (about 6 to 8 of 15 on 2026-12-06). That needs a better
wake model (issue 88), so the 2.0 star rating may rise only a little. The live re-test decides.

**Later, needs approval to download a model:** a small keyword spotter and an in-process speech engine for the unsure
cases (plan 252, steps 3 and 4).

## Step 5: speak answers while they are written

**Now:** `streamAnswers` is built and off. In the app, median time to first answer audio was 871 ms with it and with
Edge streaming, against 1,476 ms with both off (change 205; injected text, not the owner's voice). Edge streaming is
already on, so most of that gain is there today. What is left is about 40 ms at the median, but 2,564 against 968 ms in
the slowest of 20 cases ([plan 265](265-faster-responses-plan.md)). The filler line ("Working on it, sir")
still delays the answer.

**Change**
- Do not start the filler line once answer text is arriving, and cut it if it has not started playing.
- Run the live test: the same 20 questions, spoken, with the setting on and off.
- If it passes, change the default and update the test in `commands.rs` that pins it to `false`.

**Pass mark:** median time to first answer audio at most 1.2 s and 95th percentile at most 1.8 s, measured from the end of speech;
no repeated, missing or cut clauses; "stop" still silences it at once.

Do step 3b first. Otherwise a refusing provider distorts the measurement.

## Rules for every step

- One branch and one pull request per step. Merging is the owner's decision.
- Each new rule gets a test, and the test is proven by breaking the rule once.
- A change of behaviour has a setting that restores the old one.
- Star ratings change only after a live re-test (`scripts/feature-ratings.mjs`).
- The cloud session can write code and run the script, frontend and Worker tests. Windows builds run in CI. The
  microphone, the real voice and the desktop need the owner's laptop.

## Corrections to PR 111

- It says Cerebras is asked first. In `router.rs` the order is **Groq, Gemini, Cerebras**, so an expired Cerebras
  trial does not slow every answer. The missing memory of refusals is real.
- Its step 5 (start a command while the owner is still speaking) has since been tested live: **0 of 10** early starts
  (change 260). It stays off and is not in this plan.
- Its file number, 252, is already used by the on-device wake check plan.

## Later

- Speed has its own plan now: [265](265-faster-responses-plan.md). From PR 111: replace fixed waits in WhatsApp and browser steps, keep the audio output open, run the local
  classifier before cloud chat, faster start-up.
- Wake model training with more speakers and real room audio (issue 88).
- New features: Document Studio, meeting notes, phone calls.

## Decisions for the owner

**Answered 2026-12-22:** yes to both. PRs 111 and 109 are closed, 89 is on hold.

1. Close PRs 111 and 109, and hold 89, as recommended in step 2?
2. Shorten `AGENTS.md`? It is about 500 KB and every AI session loads it. Proposal: a short rules file, with the
   history moved unchanged to `docs/`. It would be its own pull request.
