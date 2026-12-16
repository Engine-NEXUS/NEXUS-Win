# 211 — Pause media while NEXUS speaks (plan)

**Status:** phase 1 built and tested (2026-12-03, change 227); phase 2 not started.

## Goal

When NEXUS speaks while a video or song is playing (YouTube, Netflix, Hotstar, Prime Video in a browser or their apps,
Spotify, VLC…):

1. pause what is playing,
2. set the speech volume (already built),
3. speak,
4. restore the user's volume (already built),
5. resume **only what NEXUS paused**.

## What exists today

| Piece | State | Where |
|---|---|---|
| Speech volume lease: save volume → set `ttsVolume` → restore 1.2 s after the last line | Built | `src-tauri/src/volume.rs` (`Controller`) |
| Epoch leases (barge-in), heartbeat watchdog, crash-safe baseline file | Built | `volume.rs` |
| Lease taken at every speech path | Built | `tts.rs` ~777, ~830, ~909, ~1209, ~1332/1896 (`ensure_live_lease`), ~2172 (narration) |
| Pause / resume other apps' media around speech | **Missing** | — |
| Voice media commands ("pause", "next") | Built, user-triggered only | `media_player.rs`, `orchestrator.rs` ~2497 |

Consequence today: `ttsVolume` changes the **master** volume, so a video at 10 % jumps to 75 % together with NEXUS.

Notes from reading the code:

- No lease is taken when `ttsVolume == 0` (`if tts_volume_pct > 0 { acquire } else { None }` at every call site), so
  hanging the pause on the existing lease alone would skip it for users who turned the volume feature off.
- Proactive alerts, reminders and pre-rendered alerts all go through `speak_text` / the cached path, so a hook at the
  lease covers them.
- `windows` 0.36.1 (already a dependency) has the `Media_Control` feature
  (`GlobalSystemMediaTransportControlsSessionManager`); `IAsyncOperation::get()` blocks, as `tts_system.rs` and
  `ocr.rs` already use.

## Design

### 1. One "speech audio" lease that owns both volume and media

Extend the existing `volume::Controller` rather than adding a second lifecycle, so pause/resume inherits the
already-tested behaviour (deferred restore that bridges ack → answer, barge-in epochs, watchdog):

- New trait beside `VolumeBackend`:
  ```rust
  pub trait MediaBackend: Send + Sync {
      /// Pause every session that is Playing (except NEXUS itself); return what was paused.
      fn pause_playing(&self, timeout: Duration) -> Vec<PausedSession>;
      /// Resume these sessions if they are still Paused.
      fn resume(&self, sessions: Vec<PausedSession>);
  }
  ```
- `State` gains `paused: Option<Vec<PausedSession>>` (`Some` while NEXUS holds media, like `baseline`).
- `acquire(volume: Option<f32>, pause_media: bool)`:
  1. if `pause_media` and nothing held yet → `pause_playing(~400 ms)` **first**, so the video is quiet before the
     volume goes up (no loud blip);
  2. then the existing volume logic (skipped when `volume` is `None`).
- `do_restore` (deferred timer, `force_restore`, watchdog): restore the volume **first**, then `resume(...)`, so the
  video comes back at the user's own level.
- `defer_restore` (barge-in / `stop_tts`): unchanged semantics — resume happens with the volume, after the grace
  delay, unless the next line claims it.
- **No durable file for media.** A crash leaves the video paused, which is safe; auto-playing after a restart would
  be surprising.
- One public entry point replaces the six `if pct > 0 { acquire_volume_lease } else { None }` blocks:
  `volume::acquire_speech_lease(app)` → reads `ttsVolume` and the new setting, returns `Option<TtsVolumeLease>`.
  `ensure_live_lease` gets the same treatment. Quiet mode and meeting mode skip the media part.

### 2. Windows backend (`src-tauri/src/media_hold.rs`, new)

- `GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()` once, cached, on a dedicated worker
  thread (WinRT objects stay on one thread; callers send `Pause{reply}` / `Resume(list)` over a channel and wait with a
  timeout so a hung WinRT call can never stall speech).
- Pause: `GetSessions()` → for each session with `GetPlaybackInfo().PlaybackStatus() == Playing` → `TryPauseAsync()`;
  record `SourceAppUserModelId()`.
- Resume: re-enumerate, match by AUMID, `TryPlayAsync()` **only if its status is still `Paused`** (if the user closed
  the tab or already pressed play, do nothing).
- Skip NEXUS's own session (its AUMID / exe name), in case the Windows-voice fallback ever registers one.
- Cargo: add `"Media_Control"` to the `windows` features.
- Do **not** fall back to the `VK_MEDIA_PLAY_PAUSE` key: it cannot tell whether anything is playing and could start a
  paused video.

Coverage: Chrome/Edge/Firefox tabs that use the Media Session API (YouTube, Netflix, Hotstar, Prime Video, Spotify
web), the Netflix/Prime/Spotify/VLC/Media Player apps. Players that never register with Windows are only covered by
the volume change. Chrome reports one session per browser (its active media tab) — enough for this case.

Other OSes: Linux via the existing `mpris.rs` (`PlaybackStatus` + `Pause`/`Play` per player) as a second step; macOS
no-op (no public API).

### 3. Don't fight the user's own media commands

"play some music", "resume the video", "next song": NEXUS starts playback, then speaks its ack — the hold would pause
what was just started. Fix: `media_player::execute_media_action` and the orchestrator's `MediaPlayPause`/`MediaNext`
arms call `media_hold::suppress_for(Duration::from_secs(5))` and drop any remembered sessions, so that turn's speech
neither pauses nor later resumes anything.

### 4. Setting

- `pauseMediaWhileSpeaking: bool`, default **true**, in `NexusSettings` (`commands.rs`) with the existing
  serde-default pattern.
- Toggle in Command Hub → Audio next to "TTS Volume" (`SettingsSidebarApp.tsx`), and in `SettingsApp.tsx`;
  hint: "Pauses videos and music while NEXUS talks, then plays them again."

### 5. Optional phase 2 (decide after phase 1 is live)

- **Pause when you talk, not only when NEXUS talks:** take the hold at wake/hotkey so the video does not bleed into
  the mic during your command (better STT), release at end of turn. Needs a turn-scoped lease tied to the
  orchestrator's `ACTIVE_REQUEST`.
- **Hold across a long wait:** today ack → 15 s PR analysis → answer would resume the video in between and pause it
  again; the turn-scoped lease above also fixes this.

## Execution steps

1. `volume.rs`: `MediaBackend` trait, `paused` state, ordering in acquire/restore, `acquire_speech_lease`; fake
   backend unit tests (below).
2. `media_hold.rs`: Windows SMTC worker + `Media_Control` feature; `#[ignore]` live test that lists sessions.
3. `tts.rs`: replace the six lease blocks with `acquire_speech_lease` / updated `ensure_live_lease`.
4. Media-command suppression in `media_player.rs` / `orchestrator.rs`.
5. Setting + UI toggle (+ settings round-trip test like the existing `ttsVolume` one in `commands.rs`).
6. Linux MPRIS backend (separate commit).
7. Docs: change record, `AGENTS.md` entry, this file → "built".

## Tests

Unit (fake `MediaBackend`, same style as the existing `Controller` tests):

- pauses only Playing sessions; resumes only what it paused;
- pause happens before the volume set; volume restore happens before resume;
- ack → answer within the restore delay: one pause, one resume (no flicker);
- barge-in (`defer_restore`) then a new line: no resume in between; barge-in then silence: resume after the delay;
- watchdog force-restore also resumes;
- `ttsVolume = 0` still pauses/resumes; setting off → never touches media; quiet mode and meeting mode → never;
- media-command suppression: no pause, no resume for that turn;
- backend timeout: speech still plays, nothing is resumed that was not paused.

Live checks (Windows, by hand): YouTube in Chrome, Netflix in Edge, Hotstar, Prime Video app, Spotify app, VLC;
user pauses manually during speech; user closes the tab during speech; two players at once; "play music" command;
proactive Gmail alert over a video.

## Risks

- `TryPauseAsync` is asynchronous in the player: a short blip of video at the new volume is possible if the player
  is slow; mitigated by waiting for the pause result (≤ 400 ms) before setting the volume.
- Short acks ("Ok sir.") pause the video for ~2 s. Acceptable per the request; phase 2 makes it one pause per turn.
- If the user pauses the video themselves while NEXUS is talking, NEXUS will still resume it (Windows cannot tell
  who paused it). Low impact; could be refined by watching `PlaybackInfoChanged` during the hold.
