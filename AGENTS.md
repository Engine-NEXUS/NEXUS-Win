# NEXUS: rules for anyone (or any AI) working on this code

NEXUS is a Windows-first voice assistant: a Tauri v2 / Rust app with a React UI, a Cloudflare Worker, and local
Python helpers. This file holds only what you need before changing something. **Keep it under 200 lines.**

The full history up to 2026-12-20 is in [docs/history/engineering-log-2026.md](docs/history/engineering-log-2026.md),
moved there unchanged. It is long: search it for the module or feature you are touching, do not read it whole. Older
entries can be out of date; the code wins.

## Where to write things

- **What you changed:** a new file `docs/changes/<next number>-<short-name>.md`: what was wrong, what changed, what
  was tested, what was **not** tested live.
- **Plans:** `docs/features/<number>-<name>.md`. Check that the number is free, also in open pull requests.
- **Ratings:** `node scripts/feature-ratings.mjs set ...`. Automated tests alone cap a feature at 3 stars; more needs
  a live run.
- **This file:** only a rule that will still matter in months. Never a session log.

## Working with the owner's laptop

- The owner uses a **daily copy** of NEXUS. Do not start, stop, rebuild or reconfigure it unless asked.
- Test in the separate contributor copy: `scripts/build-isolated-test.mjs`, then `scripts/run-isolated-test.ps1`. It
  has its own data and no owner keys, and refuses to start while a sidecar port (39217 to 39219, 39222) is in use. It
  sometimes dies on its first start after a rebuild; start it again.
- `scripts/run-hidden-test.ps1` stops every NEXUS process. Never use it while the daily copy runs.
- No more tests on the owner's Spotify app.
- Other sessions may be editing the same files (`orchestrator.rs`, `intent_parser.rs`, `commands.rs`). Keep edits
  narrow and look at a file again before building.
- Say plainly what was not run live. Do not raise a rating or claim a speed without a measurement.

## Build and check

- `node nexus.mjs doctor | build | start | test`. Default is the contributor profile; `--profile personal` uses the
  owner's real data. Details: [CONTRIBUTING.md](CONTRIBUTING.md).
- **Build the daily copy only in the main checkout** (`A:\NEXUS\NEXUS`), never in a worktree: the path of the checkout's
  Python goes into the program, and when that folder moves the local speech engine is gone (docs/changes/282).
- **Never ship a bare `cargo build --release`.** Without `--features custom-protocol` every window tries to load
  `localhost:5173` and stays empty.
- All CI checks locally: `node scripts/ci-local.mjs` (`--fast` skips the Rust tests).
- **After every push, read the GitHub result of that commit and wait until every job is green** before you call the work
  done or start the next step. Linux and Windows fail for different reasons, and one machine shows only its own.
  Two workflows (agent watch, contributor setup) run only on a pull request; `ci-local.mjs` runs them too.
- A new `crate::` use in a file that `scripts/*-harness/lib.rs` compiles on its own needs a stub there.
- Rust tests run with `--test-threads=1`; several use process-wide state.
- Each HTML window needs an input in `frontend/vite.config.ts`, or it is missing in release builds.
- `src-tauri/examples/` is git-ignored except for a few files; developer tools belong in `src-tauri/dev_tools/`.

CI ratchets, whose baselines in `scripts/baselines/` may only shrink:

- New unused Rust code fails. Do not silence it with `#[allow(dead_code)]`; use `#[expect]` with a reason.
- A new `pub mod` in `lib.rs` needs a line in `external-api.txt` saying who uses it.
- Every Tauri command must be registered, and every event must have both a sender and a listener.
- Colours come from `frontend/src/theme/tokens.css`. New hard-coded colours fail.
- Every early turn end in the frontend goes through the shared helper or carries `turn-end:keep-raw <reason>`.
- Never run a gate with `--update` to hide a new problem.

## Rules that broke things before

**Settings and keys**
- Every setting must be a field in `NexusSettings` (`commands.rs`). Saving rewrites `settings.json` from it.
- An empty key field in a form means "unchanged", never "delete".
- Tests must not touch the real Windows Credential Manager; `auth_vault.rs` uses a mock in tests.

**Voice turns**
- Every wait behind "thinking" has an end, and a command that fails says why as its own reply, never as a background
  notice: the notice policy may drop those.
- One turn has one owner, `orchestrator.rs`. Anything that withholds `done` needs something that closes the turn, or
  the orb hangs.
- Only Rust changes `keyHeld`. The screen never cancels a call Rust started.
- New phrases for "type for me" go into `typing_request.rs` only, never a second list.
- A sentence that did not match a command must not claim that something was done.
- Nothing may block in the audio callback.
- Ghost mode obeys the owner without "Nexus" and without waiting. Do not add a rule that changes this.
- Never seed a command recording with the wake word itself; speech-to-text then invents words.

**Speech and volume**
- Voice order: the chosen voice, then Edge, then Kokoro when offline, then the Windows voice.
- Every playback loop calls `volume::heartbeat()`. Use `defer_restore_volume` for interruptions and
  `force_restore_volume` only for an explicit stop or exit.

**Speech-to-text**
- Commands use `whisper-large-v3`; the wake check uses `whisper-large-v3-turbo`. Groq counts its free daily requests
  **per model**.

**Windows and screen**
- The stage is a full-screen window. Never give it a Windows blur or acrylic effect: it blacks out the screen.
- Panels are solid. Windows that never take focus cannot use Acrylic or Mica: they turn opaque.
- A clickable area on the stage must be registered and must expire, or it swallows clicks in other apps.
- Read the screen only through `desktop_native::ui_automation()`.
- Never read an app's text while NEXUS is still typing into it: Notepad then loses letters.
- Input NEXUS sends carries `NEXUS_INPUT_TAG`, or it counts as the owner's own input.

**Actions**
- Destructive or outgoing actions (send, delete, merge, shut down) need their confirmation. Check the target window
  again right before acting.
- Never report success that was not observed.
- No shell strings built from speech in `action_kernel/`.

**Wake word**
- Never train on the held-out test recordings. The rule set is in [docs/wake-word/](docs/wake-word/) and
  `docs/research/voice-accuracy/`.

## Privacy and licences

- NEXUS is free and uses the user's own keys. Personal data is filtered before it leaves the device; privacy mode
  (`localSttOnly`) must never send audio to the cloud.
- WhatsApp access is read-only from the watcher. Marking messages as read is refused.
- No GPL code. Copied code needs a permissive licence and a row in
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- Training recordings stay out of git. Some folders are links to `D:\NEXUS-Training`: do not delete or `git add` them.
- Downloading a new model needs the owner's approval.

## Where things are

| What | Where |
|---|---|
| Turn pipeline, routing | `src-tauri/src/orchestrator.rs`, `center.rs`, `intent_parser.rs` |
| Microphone, wake word, end of speech | `src-tauri/src/wakeword_oww.rs`, `turn_detect.rs`, `vad.rs` |
| Speech to text | `src-tauri/src/stt.rs`, `stt_groq.rs`, `stt_stream.rs`, `lazy_stt.rs` |
| Cloud answers | `src-tauri/src/router.rs` |
| Speech output, volume | `src-tauri/src/tts*.rs`, `volume.rs` |
| Tasks for coding agents | `src-tauri/src/agent_task.rs`, `coder/registry.rs` (one table of agents) |
| Desktop control (Ghost) | `src-tauri/src/ghost*.rs`, `live/`, `shortcuts/` |
| Memory | `src-tauri/src/memcore/` |
| Orb, captions, stage | `frontend/src/stage/`, `frontend/src/avatar/` |
| Settings (Command Hub) | `frontend/src/settings-sidebar/` |
| Worker | `server/worker/` |
| Docs index | [docs/README.md](docs/README.md) |

Local ports: 39217 speech, 39218 command classifier, 39219 admin model, 39220 webhook, 39222 agent watch.

Data on Windows: `%APPDATA%\com.nexus.assistant\` (settings, logs, memory) and
`%LOCALAPPDATA%\com.nexus.assistant\EBWebView` (WebView). The contributor copy uses
`com.nexus.assistant.contributor`.

## Research papers

Scientific papers and long studies go to the separate repository `Engine-NEXUS/NEXUS-PAPERS`.
