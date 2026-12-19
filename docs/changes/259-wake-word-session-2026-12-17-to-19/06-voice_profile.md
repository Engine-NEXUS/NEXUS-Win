# `src-tauri/src/voice_profile.rs`: the voice profile also keeps the wake takes

PR 3, commit "wire the on-device check in".

## What it was

`VoiceProfile` is the owner's Voice Lock profile. It holds:
- speaker vectors (256 numbers each, from WeSpeaker);
- the calibrated threshold;
- the clip count;
- wake word variants;
- timestamps.

It is sealed (encrypted) with `memcore::crypto` under its own key, so wiping memory does not strand it.
`SpeakerVerifier` loads, enrolls and verifies.

## What changed

- **New field `wake_takes: Vec<Vec<f32>>`**, with `#[serde(default)]`. A profile saved before this change has no such
  field and still loads, with an empty list. The check then has no word score and always says "unsure", so nothing
  changes for those users.
- **`VoiceProfile::new`** sets `wake_takes: Vec::new()`.
- **New `SpeakerVerifier::store_wake_takes(takes) -> Result<usize>`:**
  - keeps only usable windows (`local_wake_check::valid_window`);
  - updates `updated_at`;
  - saves the sealed profile;
  - returns how many were kept;
  - fails if there is no profile.

## Privacy

The takes are feature windows of the word "Nexus", not audio, and they live inside the same sealed file as the
speaker vectors. Nothing leaves the laptop.

## Size

Each take is 1,536 floats, so 10 takes add about 60 KB of JSON before sealing.

## Tests

The existing `voice_profile::` tests still pass. The deliberate break "takes not stored" (`store_wake_takes`
replaced by a count) was caught by the wiring guard in `local_wake_check.rs`.

## Not checked

Loading an old profile from disk was not run against a real old file. The `serde(default)` path is the standard one
and is covered by the type, but no test reads a pre-change file.
