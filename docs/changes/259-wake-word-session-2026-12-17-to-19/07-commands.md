# `src-tauri/src/commands.rs`: setup stores the takes, and the new setting

PR 3, commit "wire the on-device check in".

## 1. `enroll_voice` stores the wake takes

`enroll_voice` (the async IPC command in `mod oww_voice_profile_commands`, called by `VoiceEnrollment.tsx`) takes ten
1-5 s clips:
- five for the profile;
- five held out to calibrate the threshold.

It then saves the speaker profile.

**What changed:**
1. The clips are copied (`take_clips = clips.clone()`) before they move into the embedding worker.
2. After the profile is saved, `wakeword_oww::wake_takes_from_clips` runs on a blocking thread over all ten clips.
   All ten are used, held-out ones included: the takes are word shapes, not voice vectors, so they cannot leak into
   the threshold calibration.
3. The result goes to `verifier.store_wake_takes(takes)`.
4. **Every failure is a warning, never an error:**
   - the computation fails: `wake takes not computed`;
   - the save fails: `not stored`;
   - the worker panics: `worker failed`.

   The voice profile the owner just recorded is never lost because of the new step.
5. The log line now says how many takes were kept:
   `Voice profile enrolled (5 clips + 5 held out, threshold 0.xx, N wake takes)`.

**Cost:** ten clips through the wake model take well under a second. The owner waits for this once, at setup.

## 2. The setting `wakeLocalCheck`

- **`NexusSettings.wake_local_check: String`**, with `#[serde(default)]`, default empty. It must be in `NexusSettings`:
  `save_settings` rewrites `settings.json` from that struct, and a key that isn't there is lost on save (a known
  pitfall in AGENTS.md).
- **`read_wake_local_check(app) -> local_wake_check::Mode`** reads `wakeLocalCheck` from `settings.json`. Missing,
  empty or unknown values mean `shadow`.

There is no settings screen for it yet. To turn it on, add `"wakeLocalCheck": "on"` to
`%APPDATA%\com.nexus.assistant\settings.json`. That should only happen after the cut-offs are set from the owner's
shadow log.

## Tests

- The wiring guard checks that `verifier.store_wake_takes(takes)` and `pub wake_local_check: String,` are present.
- The break "takes not stored" was caught.

## Not checked

The new setup step has not run with a real recording: nobody has enrolled since the change.
