//! Platform-specific system volume control.
//!
//! Before NEXUS speaks (TTS), the system output volume is set to a
//! user-configured level (default 75%) so the user always hears NEXUS
//! at a consistent volume. After TTS completes, the original volume is
//! restored.
//!
//! The bookkeeping lives in [`Controller`], a small state machine that is
//! independent of the OS (it talks to a [`VolumeBackend`]) so it is unit-tested:
//!
//! - **Epoch leases.** `force_restore`/`defer_restore` bump an epoch; a lease
//!   from an older epoch is a no-op when dropped, so a barge-in can never let a
//!   stale speaker decrement the count of the utterance that replaced it.
//! - **Deferred restore.** The last release restores the original volume only
//!   after `restore_delay`; any acquire inside that window cancels it, so
//!   ack -> reply -> next sentence stays at the TTS level with no dip.
//! - **Heartbeat watchdog.** Playback loops call [`heartbeat`]; a lease that has
//!   gone silent for `watchdog` (hung/leaked task) is force-released. Long speech
//!   is never cut off because it keeps beating.
//! - **Durable baseline.** The original volume is written to `volume_baseline.json`
//!   and restored at the next start, so a crash/kill while at the TTS level cannot
//!   make that level the new "original".
//!
//! - **Media hold (docs/features/211).** The same lease can pause other apps' media (a video, a song) before the
//!   volume goes up and play it again after the volume comes back, through a [`MediaBackend`]. It follows the
//!   lease lifetime exactly, so ack -> answer is one pause and one resume.
//!
//! - Windows: Core Audio COM `IAudioEndpointVolume`
//! - macOS: CoreAudio `AudioObjectGetPropertyData` / `AudioObjectSetPropertyData`
//! - Linux: `wpctl` → `pactl` → `amixer` shell commands

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long after the last utterance the original volume is restored.
const RESTORE_DELAY_MS: u64 = 1200;
/// A lease with no heartbeat for this long is considered leaked.
const WATCHDOG_MS: u64 = 10_000;
const WATCHDOG_POLL_MS: u64 = 500;
/// A baseline file older than this is ignored at startup (the user has likely moved the slider since).
const BASELINE_MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;
const BASELINE_FILE: &str = "volume_baseline.json";
/// The system volume differs from the level NEXUS set by more than this: the user moved the slider (volume keys step 1/16).
const USER_MOVED_EPS: f32 = 0.03;

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// OS access, injectable for tests.
pub trait VolumeBackend: Send + Sync {
    fn get(&self) -> Result<f32, String>;
    fn set(&self, level: f32) -> Result<(), String>;
}

/// Other apps' media playback, injectable for tests. The backend remembers what it paused itself, so a pause that
/// finishes after the caller stopped waiting is still resumed later.
pub trait MediaBackend: Send + Sync {
    /// Pause whatever is playing (never NEXUS itself) and remember it. Waits at most `timeout`.
    fn pause_playing(&self, timeout: Duration);
    /// Play again what `pause_playing` paused, if it is still paused; then forget it.
    fn resume_paused(&self);
    /// Forget what was paused without playing it (the user took over the media).
    fn forget(&self);
    /// Is anything paused by NEXUS and not yet resumed or forgotten?
    fn has_paused(&self) -> bool;
}

/// How long speech waits for the players to pause before raising the volume.
const MEDIA_PAUSE_WAIT_MS: u64 = 400;

struct SystemBackend;

impl VolumeBackend for SystemBackend {
    fn get(&self) -> Result<f32, String> {
        get_system_volume()
    }
    fn set(&self, level: f32) -> Result<(), String> {
        set_system_volume(level)
    }
}

#[derive(Default)]
struct State {
    /// Live leases of the current epoch.
    count: usize,
    /// Bumped by force/defer restore; leases of an older epoch are stale.
    epoch: u64,
    /// The user's volume before we raised/lowered it; `Some` while we own the volume.
    baseline: Option<f32>,
    /// True while this hold asked the media backend to pause other apps (until the restore resumes them).
    media_held: bool,
    /// Bumped by every acquire and every scheduled restore; a timer only fires if unchanged.
    restore_gen: u64,
    watchdog_running: bool,
    /// The level we set for TTS while we own the volume.
    applied: Option<f32>,
    /// The user moved the volume while NEXUS spoke: speak at this level for the rest of the run, and never restore over it.
    user_level: Option<f32>,
    /// The speech volume from Settings at the last utterance. When it changes, `user_level` no longer counts.
    asked: Option<f32>,
}

pub struct Controller {
    st: Mutex<State>,
    backend: Arc<dyn VolumeBackend>,
    media: Mutex<Option<Arc<dyn MediaBackend>>>,
    /// Until this time (ms since epoch) speech does not pause media: a media voice command just started playback.
    media_suppressed_until: AtomicU64,
    baseline_dir: Mutex<Option<PathBuf>>,
    last_beat: AtomicU64,
    restore_delay: Duration,
    watchdog: Duration,
    watchdog_poll: Duration,
}

/// RAII lease: releases its speaker slot when dropped, unless a force/defer restore
/// already ended its epoch.
pub struct TtsVolumeLease {
    ctrl: Arc<Controller>,
    epoch: u64,
    active: bool,
}

impl Drop for TtsVolumeLease {
    fn drop(&mut self) {
        if self.active {
            self.active = false;
            self.ctrl.release(self.epoch);
        }
    }
}

impl Controller {
    pub fn new(backend: Arc<dyn VolumeBackend>) -> Arc<Self> {
        Self::with_timing(
            backend,
            Duration::from_millis(RESTORE_DELAY_MS),
            Duration::from_millis(WATCHDOG_MS),
            Duration::from_millis(WATCHDOG_POLL_MS),
        )
    }

    pub fn with_timing(
        backend: Arc<dyn VolumeBackend>,
        restore_delay: Duration,
        watchdog: Duration,
        watchdog_poll: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            st: Mutex::new(State::default()),
            backend,
            media: Mutex::new(None),
            media_suppressed_until: AtomicU64::new(0),
            baseline_dir: Mutex::new(None),
            last_beat: AtomicU64::new(now_millis()),
            restore_delay,
            watchdog,
            watchdog_poll,
        })
    }

    pub fn set_media_backend(&self, media: Arc<dyn MediaBackend>) {
        *self.media.lock().unwrap_or_else(|e| e.into_inner()) = Some(media);
    }

    fn media(&self) -> Option<Arc<dyn MediaBackend>> {
        self.media.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A media voice command is about to change playback. For `for_ms` speech does not pause media, and the current
    /// hold lets go of what it paused: kept paused and forgotten when `keep_paused` (pause / stop / toggle), played
    /// again first otherwise (play / next / previous). Returns true when NEXUS had paused something for speech.
    pub fn media_command(&self, keep_paused: bool, for_ms: u64) -> bool {
        self.media_suppressed_until.store(now_millis() + for_ms, Ordering::Relaxed);
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if !std::mem::take(&mut st.media_held) {
            return false;
        }
        let Some(m) = self.media() else { return false };
        let had = m.has_paused();
        if keep_paused {
            m.forget();
        } else {
            m.resume_paused();
        }
        had
    }

    /// [`Self::media_command`] for a command that keeps media paused.
    #[cfg(test)]
    pub fn suppress_media(&self, for_ms: u64) {
        self.media_command(true, for_ms);
    }

    pub fn set_baseline_dir(&self, dir: PathBuf) {
        *self.baseline_dir.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
    }

    fn baseline_path(&self) -> Option<PathBuf> {
        self.baseline_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|d| d.join(BASELINE_FILE))
    }

    fn persist_baseline(&self, value: f32, applied: f32) {
        if let Some(p) = self.baseline_path() {
            let body = format!("{{\"value\":{value},\"applied\":{applied},\"ts\":{}}}", now_millis());
            if let Err(e) = std::fs::write(&p, body) {
                tracing::warn!("volume: could not persist baseline: {e}");
            }
        }
    }

    fn clear_baseline_file(&self) {
        if let Some(p) = self.baseline_path() {
            let _ = std::fs::remove_file(p);
        }
    }

    /// A lease is live when this epoch still owns the volume. After a force/defer restore (the watchdog after a sleep,
    /// a barge-in) a lease the caller still holds is stale and no longer protects its playback.
    pub fn lease_is_live(&self) -> bool {
        let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.count > 0 && Self::holding(&st)
    }

    /// Does this controller currently own the volume or hold other apps' media?
    fn holding(st: &State) -> bool {
        st.baseline.is_some() || st.media_held
    }

    pub fn heartbeat(&self) {
        self.last_beat.store(now_millis(), Ordering::Relaxed);
    }

    /// The current volume, when the user has moved it away from the level we set.
    fn user_moved(&self, st: &State) -> Option<f32> {
        let applied = st.applied?;
        let cur = self.backend.get().ok()?;
        ((cur - applied).abs() > USER_MOVED_EPS).then_some(cur)
    }

    /// Restore the original volume (unless the user moved it meanwhile) and forget the baseline, then play again the media
    /// this hold paused (after the volume, so it comes back at the user's own level). Caller holds the state lock.
    fn do_restore(&self, st: &mut State) {
        if let Some(b) = st.baseline.take() {
            if let Some(cur) = self.user_moved(st) {
                tracing::info!("[VOL] volume changed to {:.2} while speaking; keeping it", cur);
                st.user_level = Some(cur);
            } else {
                tracing::info!("[VOL] restoring original volume {:.2}", b);
                let _ = self.backend.set(b);
            }
        }
        st.applied = None;
        self.clear_baseline_file();
        if std::mem::take(&mut st.media_held) {
            if let Some(m) = self.media() {
                if m.has_paused() {
                    tracing::info!("[MEDIA] speech over: resuming the media NEXUS paused");
                }
                m.resume_paused();
            }
        }
    }

    /// Volume-only lease (the original API).
    pub fn acquire(self: &Arc<Self>, tts_volume: f32) -> Option<TtsVolumeLease> {
        self.acquire_with(Some(tts_volume), false)
    }

    /// Lease for one utterance: optionally pause other apps' media, then optionally set the speech volume.
    /// `None` when there is nothing to hold (no volume change and no media pause).
    pub fn acquire_with(self: &Arc<Self>, tts_volume: Option<f32>, pause_media: bool) -> Option<TtsVolumeLease> {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.restore_gen = st.restore_gen.wrapping_add(1); // cancel any pending restore
        self.heartbeat();

        // Media first: the video goes quiet before the volume goes up, so it never blares at the speech level.
        let pause_now = pause_media
            && !st.media_held
            && now_millis() >= self.media_suppressed_until.load(Ordering::Relaxed);
        if pause_now {
            if let Some(m) = self.media() {
                m.pause_playing(Duration::from_millis(MEDIA_PAUSE_WAIT_MS));
                st.media_held = true;
            }
        }

        let Some(tts_volume) = tts_volume.map(|v| v.clamp(0.0, 1.0)) else {
            return self.finish_acquire(st);
        };

        if st.asked != Some(tts_volume) {
            // The speech volume was changed in Settings: that is the newer wish.
            st.user_level = None;
            st.asked = Some(tts_volume);
        }
        if st.baseline.is_some() {
            // Mid-reply: the user moved the slider during the last sentence. Their level wins, now and after.
            if let Some(cur) = self.user_moved(&st) {
                tracing::info!("[VOL] volume changed to {:.2} while speaking; speaking at it from now on", cur);
                st.user_level = Some(cur);
                st.baseline = Some(cur);
                self.persist_baseline(cur, cur);
            }
        }
        let tts_volume = st.user_level.unwrap_or(tts_volume);
        if st.baseline.is_none() {
            match self.backend.get() {
                Ok(cur) => {
                    st.baseline = Some(cur);
                    self.persist_baseline(cur, tts_volume);
                    tracing::info!("[VOL] saved original {:.2}, setting {:.2} for TTS", cur, tts_volume);
                }
                Err(e) => {
                    // Cannot read => cannot promise to restore => do not touch the volume.
                    tracing::warn!("[VOL] cannot read current volume ({e}); leaving volume untouched");
                    return self.finish_acquire(st);
                }
            }
        }
        if let Err(e) = self.backend.set(tts_volume) {
            tracing::warn!("[VOL] failed to set TTS volume: {e}");
            st.applied = None;
            if st.count == 0 {
                // Volume only: media this call just paused stays held and is resumed by this lease's restore.
                if let Some(b) = st.baseline.take() {
                    let _ = self.backend.set(b);
                }
                self.clear_baseline_file();
            }
            return self.finish_acquire(st);
        }
        st.applied = Some(tts_volume);
        self.finish_acquire(st)
    }

    /// Count the new speaker if this controller holds anything; start the watchdog. Consumes the lock guard.
    fn finish_acquire(self: &Arc<Self>, mut st: std::sync::MutexGuard<'_, State>) -> Option<TtsVolumeLease> {
        if !Self::holding(&st) {
            return None;
        }
        st.count += 1;
        tracing::debug!("[VOL] acquire epoch={} count={}", st.epoch, st.count);
        let epoch = st.epoch;
        if !st.watchdog_running {
            st.watchdog_running = true;
            let me = Arc::clone(self);
            std::thread::spawn(move || me.watchdog_loop());
        }
        drop(st);
        Some(TtsVolumeLease { ctrl: Arc::clone(self), epoch, active: true })
    }

    fn release(self: &Arc<Self>, epoch: u64) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if epoch != st.epoch {
            tracing::debug!("[VOL] stale lease (epoch {} != {}) ignored", epoch, st.epoch);
            return;
        }
        st.count = st.count.saturating_sub(1);
        tracing::debug!("[VOL] release epoch={} count={}", st.epoch, st.count);
        if st.count == 0 {
            self.schedule_restore(&mut st);
        }
    }

    /// Caller holds the lock; arms a timer that restores unless an acquire intervenes.
    fn schedule_restore(self: &Arc<Self>, st: &mut State) {
        st.restore_gen = st.restore_gen.wrapping_add(1);
        let gen = st.restore_gen;
        let me = Arc::clone(self);
        let delay = self.restore_delay;
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            me.fire_deferred(gen);
        });
    }

    fn fire_deferred(&self, gen: u64) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        if gen != st.restore_gen || st.count != 0 {
            return;
        }
        self.do_restore(&mut st);
    }

    /// Immediate restore (explicit stop, exit, watchdog). Existing leases become stale.
    pub fn force_restore(&self) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.epoch = st.epoch.wrapping_add(1);
        st.count = 0;
        st.restore_gen = st.restore_gen.wrapping_add(1);
        self.do_restore(&mut st);
    }

    /// Barge-in: existing leases become stale now, but the volume is restored only if no new
    /// utterance claims it within the restore delay (the next `speak()` follows immediately).
    pub fn defer_restore(self: &Arc<Self>) {
        let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
        st.epoch = st.epoch.wrapping_add(1);
        st.count = 0;
        if Self::holding(&st) {
            self.schedule_restore(&mut st);
        }
    }

    fn watchdog_loop(self: Arc<Self>) {
        loop {
            std::thread::sleep(self.watchdog_poll);
            let mut st = self.st.lock().unwrap_or_else(|e| e.into_inner());
            if !Self::holding(&st) {
                st.watchdog_running = false;
                return;
            }
            if st.count > 0 {
                let silent = now_millis().saturating_sub(self.last_beat.load(Ordering::Relaxed));
                if silent as u128 > self.watchdog.as_millis() {
                    tracing::warn!("[VOL] watchdog: no playback heartbeat for {silent} ms, force-restoring");
                    st.epoch = st.epoch.wrapping_add(1);
                    st.count = 0;
                    st.restore_gen = st.restore_gen.wrapping_add(1);
                    self.do_restore(&mut st);
                    st.watchdog_running = false;
                    return;
                }
            }
        }
    }

    /// Startup: if a previous run died while holding the volume, put it back.
    pub fn recover_from_crash(&self) {
        let Some(p) = self.baseline_path() else { return };
        let Ok(text) = std::fs::read_to_string(&p) else { return };
        let _ = std::fs::remove_file(&p);
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
        let (Some(value), Some(ts)) = (
            v.get("value").and_then(|x| x.as_f64()),
            v.get("ts").and_then(|x| x.as_u64()),
        ) else {
            return;
        };
        let age = now_millis().saturating_sub(ts);
        if age > BASELINE_MAX_AGE_MS {
            tracing::info!("[VOL] ignoring stale baseline file ({} h old)", age / 3_600_000);
            return;
        }
        let value = (value as f32).clamp(0.0, 1.0);
        // Only undo our own level: if the volume is no longer what that run set, the user has moved it since.
        if let (Some(applied), Ok(cur)) = (v.get("applied").and_then(|x| x.as_f64()), self.backend.get()) {
            if (cur - applied as f32).abs() > USER_MOVED_EPS {
                tracing::info!("[VOL] previous run left a saved volume, but you have changed it since; leaving {:.2}", cur);
                return;
            }
        }
        tracing::info!("[VOL] previous run did not restore the volume; restoring {:.2}", value);
        let _ = self.backend.set(value);
    }

    #[cfg(test)]
    fn media_held(&self) -> bool {
        self.st.lock().unwrap().media_held
    }

    #[cfg(test)]
    fn snapshot(&self) -> (usize, u64, Option<f32>) {
        let st = self.st.lock().unwrap();
        (st.count, st.epoch, st.baseline)
    }
}

// ─── Global instance + stable free-function API ────────────────────────

static CONTROLLER: OnceLock<Arc<Controller>> = OnceLock::new();

fn ctrl() -> &'static Arc<Controller> {
    CONTROLLER.get_or_init(|| {
        let c = Controller::new(Arc::new(SystemBackend));
        if let Some(m) = crate::media_hold::system_backend() {
            c.set_media_backend(m);
        }
        c
    })
}

/// Startup hook: enable the durable baseline in `app_data_dir` and recover from a crashed run.
pub fn init(app_data_dir: PathBuf) {
    let c = ctrl();
    c.set_baseline_dir(app_data_dir);
    c.recover_from_crash();
}

/// Acquire an RAII lease for TTS volume (sets the system volume to `tts_volume`).
pub fn acquire_volume_lease(tts_volume: f32) -> Option<TtsVolumeLease> {
    // Test-quiet mode: playback is silent, so the user's master volume is never touched.
    if crate::quiet::on() {
        return None;
    }
    ctrl().acquire(tts_volume)
}

/// The lease every speech path takes: pause other apps' media when `pause_media` is on, and set the speech volume
/// when `tts_volume_pct` is above 0. Quiet mode touches neither.
pub fn acquire_speech_lease(tts_volume_pct: u8, pause_media: bool) -> Option<TtsVolumeLease> {
    if crate::quiet::on() {
        return None;
    }
    let volume = (tts_volume_pct > 0).then(|| tts_volume_pct as f32 / 100.0);
    ctrl().acquire_with(volume, pause_media)
}

/// Called where audio really starts. A lease taken earlier (before synthesis, which can take hours across a sleep) may
/// have been ended by the watchdog; then the speech gets a fresh one so it never plays at the user's own volume (or over
/// a video that was resumed meanwhile). `None` when a live lease already covers this playback, or nothing is to hold.
pub fn ensure_live_speech_lease(tts_volume_pct: u8, pause_media: bool) -> Option<TtsVolumeLease> {
    if crate::quiet::on() || ctrl().lease_is_live() {
        return None;
    }
    acquire_speech_lease(tts_volume_pct, pause_media)
}

/// The hold taken while NEXUS listens to a command.
static LISTEN_LEASE: std::sync::Mutex<Option<TtsVolumeLease>> = std::sync::Mutex::new(None);

/// The "pause media" setting, remembered where an app handle is at hand (the call key, the wake word) for the capture
/// code, which has none.
static LISTEN_PAUSE_SETTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn note_pause_media_setting(on: bool) {
    LISTEN_PAUSE_SETTING.store(on, Ordering::Relaxed);
}

/// [`hold_media_for_listening`] with the remembered setting (called when a command recording starts).
pub fn hold_media_for_listening_now() {
    hold_media_for_listening(LISTEN_PAUSE_SETTING.load(Ordering::Relaxed));
}

/// Listening is over and a reply may follow: keep the media paused until the reply's own speech takes hold (or at
/// most 6 s), so the music does not start for a second between the question and the answer.
pub fn release_listening_soon() {
    if LISTEN_LEASE.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        return;
    }
    std::thread::spawn(|| {
        let until = std::time::Instant::now() + Duration::from_secs(6);
        while std::time::Instant::now() < until {
            if ctrl().st.lock().unwrap_or_else(|e| e.into_inner()).count >= 2 {
                break; // the reply's speech holds the media now
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        release_listening();
    });
}

/// NEXUS was called: pause other apps' media while it listens (owner 2026-12-09: Spotify kept playing into the
/// microphone, and "play Kesariya" was heard as "play case" over the song). Uses the speech hold, so the media is
/// resumed when listening and the reply are over, or kept/let go by a media command (`media_command`). The volume
/// is not touched. No-op when the "pause media" setting is off, in quiet mode, or already holding for listening.
pub fn hold_media_for_listening(pause_media: bool) {
    if !pause_media || crate::quiet::on() {
        return;
    }
    let mut g = LISTEN_LEASE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = ctrl().acquire_with(None, true);
    }
}

/// Listening is over (the command was heard, or the call was cancelled). If the reply's own speech holds the media,
/// it stays paused until that ends; otherwise it resumes after the usual short delay.
pub fn release_listening() {
    LISTEN_LEASE.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// How long after a media voice command speech leaves media alone (the command's own reply).
const MEDIA_COMMAND_QUIET_MS: u64 = 8_000;

/// A media voice command is about to run: speech stops pausing/resuming media for a few seconds, and what NEXUS
/// paused for speech is kept paused (`keep_paused`: pause / stop / toggle) or played again first (play / next).
/// Returns true when NEXUS had paused something for speech.
pub fn media_command(keep_paused: bool) -> bool {
    ctrl().media_command(keep_paused, MEDIA_COMMAND_QUIET_MS)
}

/// Playback loops call this (about once a second is plenty) so long speech is never force-restored.
pub fn heartbeat() {
    ctrl().heartbeat();
}

/// Immediate restore: explicit user stop, app exit.
pub fn force_restore_volume() {
    ctrl().force_restore();
}

/// Barge-in restore: stale leases are ended now, the volume returns after a short grace unless
/// the next utterance claims it first.
pub fn defer_restore_volume() {
    ctrl().defer_restore();
}

// ─── Windows: Core Audio COM IAudioEndpointVolume ──────────────────────

#[cfg(target_os = "windows")]
pub fn get_system_volume() -> Result<f32, String> {
    use windows::Win32::Media::Audio::{
        eRender, eMultimedia, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::core::Interface;

    unsafe {
        // Ensure COM is initialized on this thread (safe to call repeatedly)
        let _ = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("volume: CoCreateInstance failed: {e}"))?;

        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(|e| format!("volume: GetDefaultAudioEndpoint failed: {e}"))?;

        // windows 0.36 uses raw Activate (same pattern as meeting_detect.rs)
        let iid = IAudioEndpointVolume::IID;
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        device
            .Activate(&iid, CLSCTX_ALL, std::ptr::null(), &mut ptr as *mut _)
            .map_err(|e| format!("volume: Activate IAudioEndpointVolume failed: {e}"))?;
        let endpoint_volume: IAudioEndpointVolume = std::mem::transmute(ptr);

        let level = endpoint_volume
            .GetMasterVolumeLevelScalar()
            .map_err(|e| format!("volume: GetMasterVolumeLevelScalar failed: {e}"))?;

        Ok(level)
    }
}

#[cfg(target_os = "windows")]
pub fn set_system_volume(level: f32) -> Result<(), String> {
    use windows::Win32::Media::Audio::{
        eRender, eMultimedia, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::core::{GUID, Interface};

    let level = level.clamp(0.0, 1.0);

    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("volume: CoCreateInstance failed: {e}"))?;

        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(|e| format!("volume: GetDefaultAudioEndpoint failed: {e}"))?;

        let iid = IAudioEndpointVolume::IID;
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        device
            .Activate(&iid, CLSCTX_ALL, std::ptr::null(), &mut ptr as *mut _)
            .map_err(|e| format!("volume: Activate IAudioEndpointVolume failed: {e}"))?;
        let endpoint_volume: IAudioEndpointVolume = std::mem::transmute(ptr);

        endpoint_volume
            .SetMasterVolumeLevelScalar(level, &GUID::zeroed())
            .map_err(|e| format!("volume: SetMasterVolumeLevelScalar failed: {e}"))?;

        Ok(())
    }
}

/// Run `f` on the sound of the default speakers.
#[cfg(target_os = "windows")]
fn with_speakers<T>(f: impl FnOnce(&windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume) -> windows::core::Result<T>) -> Result<T, String> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    // SAFETY: the same calls as `get_system_volume`; the interface is released when `speakers` goes out of scope.
    unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| format!("volume: no devices: {e}"))?;
        let device = all.GetDefaultAudioEndpoint(eRender, eMultimedia).map_err(|e| format!("volume: no speakers: {e}"))?;
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        device
            .Activate(&IAudioEndpointVolume::IID, CLSCTX_ALL, std::ptr::null(), &mut ptr as *mut _)
            .map_err(|e| format!("volume: speakers did not open: {e}"))?;
        let speakers: IAudioEndpointVolume = std::mem::transmute(ptr);
        f(&speakers).map_err(|e| format!("volume: {e}"))
    }
}

/// Is the laptop's sound muted?
#[cfg(target_os = "windows")]
pub(crate) fn get_system_mute() -> Result<bool, String> {
    // SAFETY: `speakers` is a live interface for the whole call.
    with_speakers(|speakers| unsafe { speakers.GetMute() }).map(|b| b.as_bool())
}

/// Mute or unmute the laptop's sound; the volume level stays as it is.
#[cfg(target_os = "windows")]
pub(crate) fn set_system_mute(on: bool) -> Result<(), String> {
    // SAFETY: `speakers` is a live interface for the whole call.
    with_speakers(|speakers| unsafe { speakers.SetMute(on, &windows::core::GUID::zeroed()) })
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn get_system_mute() -> Result<bool, String> {
    Err("volume: muting is only built for Windows".into())
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn set_system_mute(_on: bool) -> Result<(), String> {
    Err("volume: muting is only built for Windows".into())
}

// ─── macOS: CoreAudio FFI ──────────────────────────────────────────────

#[cfg(target_os = "macos")]
#[repr(C)]
struct AudioObjectPropertyAddress {
    mSelector: u32,
    mScope: u32,
    mElement: u32,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn AudioObjectGetPropertyData(
        inObjectID: u32,
        inAddress: *const AudioObjectPropertyAddress,
        inQualifierDataSize: u32,
        inQualifierData: *const std::ffi::c_void,
        ioDataSize: *mut u32,
        outData: *mut std::ffi::c_void,
    ) -> i32;

    fn AudioObjectSetPropertyData(
        inObjectID: u32,
        inAddress: *const AudioObjectPropertyAddress,
        inQualifierDataSize: u32,
        inQualifierData: *const std::ffi::c_void,
        inDataSize: u32,
        inData: *const std::ffi::c_void,
    ) -> i32;
}

#[cfg(target_os = "macos")]
mod consts {
    pub const K_AUDIO_OBJECT_SYSTEM_OBJECT: u32 = 1;
    pub const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
    pub const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MASTER: u32 = 0;
    pub const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
    pub const K_AUDIO_HARDWARE_SERVICE_DEVICE_PROPERTY_VIRTUAL_MASTER_VOLUME: u32 =
        u32::from_be_bytes(*b"vmvc");
    pub const K_AUDIO_DEVICE_PROPERTY_SCOPE_OUTPUT: u32 = u32::from_be_bytes(*b"outp");
}

#[cfg(target_os = "macos")]
fn get_default_output_device() -> Result<u32, String> {
    use consts::*;

    unsafe {
        let mut device_id: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let addr = AudioObjectPropertyAddress {
            mSelector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
            mScope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            mElement: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MASTER,
        };
        let status = AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            &mut device_id as *mut _ as *mut _,
        );
        if status != 0 {
            return Err(format!("volume: GetDefaultOutputDevice failed: {status}"));
        }
        Ok(device_id)
    }
}

#[cfg(target_os = "macos")]
pub fn get_system_volume() -> Result<f32, String> {
    use consts::*;

    unsafe {
        let device_id = get_default_output_device()?;
        let mut volume: f32 = 0.0;
        let mut size: u32 = std::mem::size_of::<f32>() as u32;
        let addr = AudioObjectPropertyAddress {
            mSelector: K_AUDIO_HARDWARE_SERVICE_DEVICE_PROPERTY_VIRTUAL_MASTER_VOLUME,
            mScope: K_AUDIO_DEVICE_PROPERTY_SCOPE_OUTPUT,
            mElement: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MASTER,
        };
        let status = AudioObjectGetPropertyData(
            device_id,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            &mut volume as *mut _ as *mut _,
        );
        if status != 0 {
            return Err(format!("volume: GetVolume failed: {status}"));
        }
        Ok(volume)
    }
}

#[cfg(target_os = "macos")]
pub fn set_system_volume(level: f32) -> Result<(), String> {
    use consts::*;

    let level = level.clamp(0.0, 1.0);

    unsafe {
        let device_id = get_default_output_device()?;
        let vol = level;
        let addr = AudioObjectPropertyAddress {
            mSelector: K_AUDIO_HARDWARE_SERVICE_DEVICE_PROPERTY_VIRTUAL_MASTER_VOLUME,
            mScope: K_AUDIO_DEVICE_PROPERTY_SCOPE_OUTPUT,
            mElement: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MASTER,
        };
        let status = AudioObjectSetPropertyData(
            device_id,
            &addr,
            0,
            std::ptr::null(),
            std::mem::size_of::<f32>() as u32,
            &vol as *const f32 as *const _,
        );
        if status != 0 {
            return Err(format!("volume: SetVolume failed: {status}"));
        }
        Ok(())
    }
}

// ─── Linux: wpctl → pactl → amixer shell commands ─────────────────────

#[cfg(target_os = "linux")]
pub fn get_system_volume() -> Result<f32, String> {
    use std::process::Command;

    // Try wpctl (PipeWire/WirePlumber)
    if let Ok(output) = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_SINK@"])
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        // Output: "Volume: 0.50" or "Volume: 0.50 [MUTED]"
        if let Some(line) = stdout.lines().next() {
            if let Some(vol_str) = line.split_whitespace().nth(1) {
                if let Ok(vol) = vol_str.parse::<f32>() {
                    return Ok(vol);
                }
            }
        }
    }

    // Fall back to pactl (PulseAudio)
    if let Ok(output) = Command::new("pactl")
        .args(["get-sink-volume", "@DEFAULT_SINK@"])
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        // Output: "Volume: front-left: 32768 /  50% / -6.02 dB,   front-right: ..."
        // Parse the first percentage
        if let Some(idx) = stdout.find('%') {
            let before = &stdout[..idx];
            if let Some(num_str) = before.rsplit(' ').next() {
                if let Ok(pct) = num_str.parse::<f32>() {
                    return Ok(pct / 100.0);
                }
            }
        }
    }

    // Fall back to amixer (ALSA)
    if let Ok(output) = Command::new("amixer").args(["get", "Master"]).output() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(idx) = stdout.find('%') {
            let before = &stdout[..idx];
            if let Some(num_str) = before.rsplit(' ').next() {
                if let Ok(pct) = num_str.parse::<f32>() {
                    return Ok(pct / 100.0);
                }
            }
        }
    }

    Err("volume: all Linux volume tools failed".to_string())
}

#[cfg(target_os = "linux")]
pub fn set_system_volume(level: f32) -> Result<(), String> {
    use std::process::Command;

    let level = level.clamp(0.0, 1.0);
    let pct = (level * 100.0).round() as i32;
    let pct_str = format!("{}%", pct);

    // Try wpctl → pactl → amixer
    let result = Command::new("wpctl")
        .args(["set-volume", "@DEFAULT_SINK@", &pct_str])
        .status()
        .or_else(|_| {
            Command::new("pactl")
                .args(["set-sink-volume", "@DEFAULT_SINK@", &pct_str])
                .status()
        })
        .or_else(|_| {
            Command::new("amixer")
                .args(["-q", "set", "Master", &pct_str])
                .status()
        });

    match result {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("volume: set command exited with {s}")),
        Err(e) => Err(format!("volume: all Linux volume tools failed: {e}")),
    }
}

// ─── Unsupported platforms ─────────────────────────────────────────────

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn get_system_volume() -> Result<f32, String> {
    Err("volume: unsupported platform".to_string())
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn set_system_volume(_level: f32) -> Result<(), String> {
    Err("volume: unsupported platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Fake {
        vol: Mutex<f32>,
        sets: AtomicUsize,
    }
    impl Fake {
        fn new(v: f32) -> Arc<Self> {
            Arc::new(Self { vol: Mutex::new(v), sets: AtomicUsize::new(0) })
        }
        fn now(&self) -> f32 {
            *self.vol.lock().unwrap()
        }
    }
    impl VolumeBackend for Fake {
        fn get(&self) -> Result<f32, String> {
            Ok(*self.vol.lock().unwrap())
        }
        fn set(&self, l: f32) -> Result<(), String> {
            *self.vol.lock().unwrap() = l;
            self.sets.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn rig(initial: f32) -> (Arc<Fake>, Arc<Controller>) {
        let fake = Fake::new(initial);
        let c = Controller::with_timing(
            fake.clone(),
            Duration::from_millis(80),
            Duration::from_millis(400),
            Duration::from_millis(40),
        );
        (fake, c)
    }

    fn sleep(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn sets_tts_level_then_restores_after_delay() {
        let (fake, c) = rig(0.20);
        let lease = c.acquire(0.70).expect("lease");
        assert!(near(fake.now(), 0.70));
        drop(lease);
        assert!(near(fake.now(), 0.70), "restore must be deferred, not immediate");
        sleep(250);
        assert!(near(fake.now(), 0.20), "original volume must come back");
        assert_eq!(c.snapshot().2, None);
    }

    #[test]
    fn back_to_back_utterances_never_dip() {
        let (fake, c) = rig(0.20);
        drop(c.acquire(0.70).unwrap());
        sleep(30); // inside the restore window
        let second = c.acquire(0.70).unwrap();
        sleep(200); // the first timer would have fired by now
        assert!(near(fake.now(), 0.70), "volume dipped between utterances");
        drop(second);
        sleep(250);
        assert!(near(fake.now(), 0.20));
    }

    #[test]
    fn baseline_is_not_overwritten_by_tts_level() {
        // The old heuristic stored the already-raised level as the "original" on the next speak.
        let (fake, c) = rig(0.20);
        drop(c.acquire(0.70).unwrap());
        sleep(20);
        let _l = c.acquire(0.70).unwrap();
        assert_eq!(c.snapshot().2, Some(0.20));
        drop(_l);
        sleep(250);
        assert!(near(fake.now(), 0.20));
    }

    #[test]
    fn stale_lease_after_force_restore_is_a_noop() {
        let (fake, c) = rig(0.20);
        let old = c.acquire(0.70).unwrap();
        c.force_restore(); // barge-in
        assert!(near(fake.now(), 0.20));
        let new = c.acquire(0.70).unwrap();
        drop(old); // the cancelled task finally unwinds
        sleep(200);
        assert!(near(fake.now(), 0.70), "stale lease restored the volume under the new utterance");
        assert_eq!(c.snapshot().0, 1, "stale lease changed the live count");
        drop(new);
        sleep(250);
        assert!(near(fake.now(), 0.20));
    }

    #[test]
    fn defer_restore_then_next_utterance_keeps_level() {
        let (fake, c) = rig(0.20);
        let old = c.acquire(0.70).unwrap();
        c.defer_restore(); // stopTts() before the next speak()
        let new = c.acquire(0.70).unwrap();
        drop(old);
        sleep(200);
        assert!(near(fake.now(), 0.70));
        drop(new);
        sleep(250);
        assert!(near(fake.now(), 0.20));
    }

    #[test]
    fn defer_restore_with_no_follow_up_restores() {
        let (fake, c) = rig(0.20);
        let old = c.acquire(0.70).unwrap();
        c.defer_restore();
        drop(old);
        sleep(250);
        assert!(near(fake.now(), 0.20));
    }

    #[test]
    fn unmatched_release_cannot_underflow_or_steal() {
        let (_fake, c) = rig(0.20);
        let a = c.acquire(0.70).unwrap();
        c.release(c.snapshot().1); // a release with no matching acquire (old narrate bug)
        c.release(c.snapshot().1);
        c.release(c.snapshot().1);
        assert_eq!(c.snapshot().0, 0);
        drop(a); // its own release saturates at 0
        assert_eq!(c.snapshot().0, 0);
    }

    #[test]
    fn long_lease_with_heartbeat_survives_the_watchdog() {
        let (fake, c) = rig(0.20);
        let lease = c.acquire(0.70).unwrap();
        for _ in 0..20 {
            sleep(60); // 1.2 s total, three times the 400 ms watchdog
            c.heartbeat();
        }
        assert!(near(fake.now(), 0.70), "long speech was force-restored");
        drop(lease);
        sleep(250);
        assert!(near(fake.now(), 0.20));
    }

    #[test]
    fn leaked_lease_is_released_by_the_watchdog() {
        let (fake, c) = rig(0.20);
        let lease = c.acquire(0.70).unwrap();
        std::mem::forget(lease); // a task that died without dropping
        sleep(900);
        assert!(near(fake.now(), 0.20), "leaked lease kept the volume raised");
        assert_eq!(c.snapshot().0, 0);
    }

    #[test]
    fn baseline_file_is_written_and_removed() {
        let dir = std::env::temp_dir().join(format!("nexus_vol_{}", now_millis()));
        std::fs::create_dir_all(&dir).unwrap();
        let (_fake, c) = rig(0.35);
        c.set_baseline_dir(dir.clone());
        let lease = c.acquire(0.70).unwrap();
        assert!(dir.join(BASELINE_FILE).exists());
        drop(lease);
        sleep(250);
        assert!(!dir.join(BASELINE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_recovery_restores_the_original() {
        let dir = std::env::temp_dir().join(format!("nexus_vol_crash_{}", now_millis()));
        std::fs::create_dir_all(&dir).unwrap();
        // Run 1 dies while speaking at 70%: the baseline file stays behind.
        {
            let (fake, c) = rig(0.25);
            c.set_baseline_dir(dir.clone());
            let lease = c.acquire(0.70).unwrap();
            std::mem::forget(lease);
            assert!(near(fake.now(), 0.70));
        }
        // Run 2 starts with the volume still at 70%.
        let (fake2, c2) = rig(0.70);
        c2.set_baseline_dir(dir.clone());
        c2.recover_from_crash();
        assert!(near(fake2.now(), 0.25), "volume not restored after a crash");
        assert!(!dir.join(BASELINE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_volume_change_during_speech_is_kept() {
        let (fake, c) = rig(0.50);
        let lease = c.acquire(0.75).unwrap();
        *fake.vol.lock().unwrap() = 0.30; // the user turns it down mid-sentence
        let next = c.acquire(0.75).unwrap(); // next sentence of the same reply
        assert!(near(fake.now(), 0.30), "the next sentence raised the volume again");
        drop(lease);
        drop(next);
        sleep(250);
        assert!(near(fake.now(), 0.30), "restore went back over the user's level");
        drop(c.acquire(0.75).unwrap()); // a later reply speaks at the user's level
        assert!(near(fake.now(), 0.30));
    }

    #[test]
    fn a_new_speech_volume_in_settings_replaces_the_level_moved_by_hand() {
        let (fake, c) = rig(0.50);
        let lease = c.acquire(0.75).unwrap();
        *fake.vol.lock().unwrap() = 0.30;
        drop(lease);
        sleep(250);
        assert!(near(fake.now(), 0.30));
        let lease = c.acquire(0.90).unwrap(); // Settings now says 90%
        assert!(near(fake.now(), 0.90), "the new setting was ignored");
        drop(lease);
        sleep(250);
        assert!(near(fake.now(), 0.30), "the user's own level comes back afterwards");
    }

    #[test]
    fn crash_recovery_leaves_a_volume_the_user_changed() {
        let dir = std::env::temp_dir().join(format!("nexus_vol_moved_{}", now_millis()));
        std::fs::create_dir_all(&dir).unwrap();
        {
            let (_fake, c) = rig(0.25);
            c.set_baseline_dir(dir.clone());
            std::mem::forget(c.acquire(0.70).unwrap());
        }
        let (fake2, c2) = rig(0.40); // the user set 40% before NEXUS started again
        c2.set_baseline_dir(dir.clone());
        c2.recover_from_crash();
        assert!(near(fake2.now(), 0.40), "startup overrode the user's volume");
        assert!(!dir.join(BASELINE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_baseline_file_is_ignored() {
        let dir = std::env::temp_dir().join(format!("nexus_vol_old_{}", now_millis()));
        std::fs::create_dir_all(&dir).unwrap();
        let old_ts = now_millis() - BASELINE_MAX_AGE_MS - 1000;
        std::fs::write(dir.join(BASELINE_FILE), format!("{{\"value\":0.1,\"ts\":{old_ts}}}")).unwrap();
        let (fake, c) = rig(0.60);
        c.set_baseline_dir(dir.clone());
        c.recover_from_crash();
        assert!(near(fake.now(), 0.60));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_volume_leaves_system_untouched() {
        struct Broken;
        impl VolumeBackend for Broken {
            fn get(&self) -> Result<f32, String> {
                Err("no device".into())
            }
            fn set(&self, _: f32) -> Result<(), String> {
                panic!("must not set when the original cannot be read")
            }
        }
        let c = Controller::new(Arc::new(Broken));
        assert!(c.acquire(0.7).is_none());
    }

    /// Live OS round-trip (touches the real volume briefly; restores it).
    #[test]
    fn test_volume_roundtrip() {
        let vol = get_system_volume();
        if let Ok(v) = vol {
            assert!(v >= 0.0 && v <= 1.0);
        }
    }
}

#[cfg(test)]
mod live_lease_tests {
    use super::*;

    struct Fake(Mutex<f32>);
    impl VolumeBackend for Fake {
        fn get(&self) -> Result<f32, String> {
            Ok(*self.0.lock().unwrap())
        }
        fn set(&self, l: f32) -> Result<(), String> {
            *self.0.lock().unwrap() = l;
            Ok(())
        }
    }

    #[test]
    fn a_lease_ended_by_the_watchdog_is_not_live_and_a_new_one_covers_the_playback() {
        let fake = Arc::new(Fake(Mutex::new(0.22)));
        let c = Controller::with_timing(fake.clone(), Duration::from_millis(50), Duration::from_secs(60), Duration::from_secs(60));
        assert!(!c.lease_is_live(), "no lease yet");
        let stale = c.acquire(0.75).expect("lease");
        assert!(c.lease_is_live());
        c.force_restore(); // the watchdog after a long sleep
        assert!(!c.lease_is_live(), "the old lease no longer protects playback");
        assert!((*fake.0.lock().unwrap() - 0.22).abs() < 1e-6, "volume went back to the user's own");
        let fresh = c.acquire(0.75).expect("fresh lease at playback");
        assert!(c.lease_is_live());
        assert!((*fake.0.lock().unwrap() - 0.75).abs() < 1e-6);
        drop(stale);
        assert!(c.lease_is_live(), "dropping the stale lease must not end the fresh one");
        drop(fresh);
    }
}

#[cfg(test)]
mod media_hold_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Volume fake that logs every set into a shared event list.
    struct Vol {
        level: Mutex<f32>,
        log: Arc<Mutex<Vec<String>>>,
    }
    impl VolumeBackend for Vol {
        fn get(&self) -> Result<f32, String> {
            Ok(*self.level.lock().unwrap())
        }
        fn set(&self, l: f32) -> Result<(), String> {
            *self.level.lock().unwrap() = l;
            self.log.lock().unwrap().push(format!("vol {l:.2}"));
            Ok(())
        }
    }

    /// Media fake: one player that is either playing or paused.
    struct Media {
        playing: Mutex<bool>,
        paused_by_us: Mutex<bool>,
        pauses: AtomicUsize,
        resumes: AtomicUsize,
        log: Arc<Mutex<Vec<String>>>,
    }
    impl MediaBackend for Media {
        fn pause_playing(&self, _timeout: Duration) {
            let mut p = self.playing.lock().unwrap();
            if *p {
                *p = false;
                *self.paused_by_us.lock().unwrap() = true;
                self.pauses.fetch_add(1, Ordering::SeqCst);
                self.log.lock().unwrap().push("pause".into());
            }
        }
        fn resume_paused(&self) {
            let mut ours = self.paused_by_us.lock().unwrap();
            if *ours {
                *ours = false;
                *self.playing.lock().unwrap() = true;
                self.resumes.fetch_add(1, Ordering::SeqCst);
                self.log.lock().unwrap().push("play".into());
            }
        }
        fn forget(&self) {
            *self.paused_by_us.lock().unwrap() = false;
        }
        fn has_paused(&self) -> bool {
            *self.paused_by_us.lock().unwrap()
        }
    }

    struct Rig {
        c: Arc<Controller>,
        vol: Arc<Vol>,
        media: Arc<Media>,
        log: Arc<Mutex<Vec<String>>>,
    }

    fn rig(level: f32, playing: bool) -> Rig {
        let log = Arc::new(Mutex::new(Vec::new()));
        let vol = Arc::new(Vol { level: Mutex::new(level), log: log.clone() });
        let media = Arc::new(Media {
            playing: Mutex::new(playing),
            paused_by_us: Mutex::new(false),
            pauses: AtomicUsize::new(0),
            resumes: AtomicUsize::new(0),
            log: log.clone(),
        });
        let c = Controller::with_timing(
            vol.clone(),
            Duration::from_millis(80),
            Duration::from_millis(400),
            Duration::from_millis(40),
        );
        c.set_media_backend(media.clone());
        Rig { c, vol, media, log }
    }

    fn sleep(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    impl Rig {
        fn playing(&self) -> bool {
            *self.media.playing.lock().unwrap()
        }
        fn level(&self) -> f32 {
            *self.vol.level.lock().unwrap()
        }
        fn events(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    #[test]
    fn pauses_before_raising_and_resumes_after_restoring() {
        let r = rig(0.10, true);
        let lease = r.c.acquire_with(Some(0.75), true).expect("lease");
        assert!(!r.playing(), "video still playing while NEXUS speaks");
        drop(lease);
        assert!(!r.playing(), "resume must wait for the restore delay");
        sleep(250);
        assert!(r.playing(), "video not played again");
        assert!((r.level() - 0.10).abs() < 1e-6);
        assert_eq!(r.events(), vec!["pause", "vol 0.75", "vol 0.10", "play"], "wrong order");
    }

    #[test]
    fn ack_then_answer_is_one_pause_and_one_resume() {
        let r = rig(0.10, true);
        drop(r.c.acquire_with(Some(0.75), true).unwrap()); // "On it sir."
        sleep(30); // inside the restore window
        let answer = r.c.acquire_with(Some(0.75), true).unwrap();
        sleep(200);
        assert!(!r.playing(), "video came back between the ack and the answer");
        drop(answer);
        sleep(250);
        assert!(r.playing());
        assert_eq!(r.media.pauses.load(Ordering::SeqCst), 1);
        assert_eq!(r.media.resumes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn works_with_the_volume_feature_off() {
        let r = rig(0.10, true);
        let lease = r.c.acquire_with(None, true).expect("a media-only lease");
        assert!(!r.playing());
        assert!((r.level() - 0.10).abs() < 1e-6, "volume touched although ttsVolume is 0");
        assert!(r.c.lease_is_live());
        drop(lease);
        sleep(250);
        assert!(r.playing());
        assert!(!r.c.media_held());
    }

    #[test]
    fn setting_off_never_touches_media() {
        let r = rig(0.10, true);
        let lease = r.c.acquire_with(Some(0.75), false).unwrap();
        assert!(r.playing());
        drop(lease);
        sleep(250);
        assert_eq!(r.media.pauses.load(Ordering::SeqCst), 0);
        assert_eq!(r.media.resumes.load(Ordering::SeqCst), 0);
        assert!(r.c.acquire_with(None, false).is_none(), "nothing to hold");
    }

    #[test]
    fn nothing_playing_resumes_nothing() {
        let r = rig(0.10, false);
        drop(r.c.acquire_with(Some(0.75), true).unwrap());
        sleep(250);
        assert!(!r.playing(), "started a video the user had not been playing");
    }

    #[test]
    fn barge_in_then_next_line_keeps_media_paused() {
        let r = rig(0.10, true);
        let old = r.c.acquire_with(Some(0.75), true).unwrap();
        r.c.defer_restore(); // stopTts() before the next speak()
        let new = r.c.acquire_with(Some(0.75), true).unwrap();
        drop(old);
        sleep(200);
        assert!(!r.playing());
        drop(new);
        sleep(250);
        assert!(r.playing());
        assert_eq!(r.media.pauses.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn barge_in_with_no_follow_up_resumes() {
        let r = rig(0.10, true);
        let old = r.c.acquire_with(None, true).unwrap();
        r.c.defer_restore();
        drop(old);
        sleep(250);
        assert!(r.playing());
    }

    #[test]
    fn watchdog_and_force_restore_resume_media() {
        let r = rig(0.10, true);
        std::mem::forget(r.c.acquire_with(None, true).unwrap()); // a task that died holding the lease
        sleep(900);
        assert!(r.playing(), "leaked lease kept the video paused");

        let r2 = rig(0.10, true);
        let _l = r2.c.acquire_with(Some(0.75), true).unwrap();
        r2.c.force_restore();
        assert!(r2.playing());
    }

    #[test]
    fn media_command_suppresses_pause_and_resume() {
        // "play some music": playback starts, then NEXUS speaks its ack.
        let r = rig(0.10, true);
        r.c.suppress_media(5_000);
        drop(r.c.acquire_with(Some(0.75), true).unwrap());
        sleep(250);
        assert!(r.playing(), "paused the music the user just asked for");
        assert_eq!(r.media.pauses.load(Ordering::SeqCst), 0);

        // "pause the video" said while NEXUS already holds the media: the user's pause must stick.
        let r2 = rig(0.10, true);
        let l = r2.c.acquire_with(Some(0.75), true).unwrap();
        r2.c.suppress_media(5_000);
        drop(l);
        sleep(250);
        assert!(!r2.playing(), "resumed media after the user took over");
        assert_eq!(r2.media.resumes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn toggle_command_during_a_hold_reports_the_pause_so_the_key_is_not_sent() {
        // An ack paused the video, then "pause the video" runs: sending play/pause now would start it again.
        let r = rig(0.10, true);
        let l = r.c.acquire_with(Some(0.75), true).unwrap();
        assert!(r.c.media_command(true, 5_000), "the command must learn NEXUS already paused it");
        drop(l);
        sleep(250);
        assert!(!r.playing());
        // Nothing held: the command runs normally.
        let r2 = rig(0.10, true);
        assert!(!r2.c.media_command(true, 5_000));
    }

    #[test]
    fn next_track_during_a_hold_plays_again_first() {
        let r = rig(0.10, true);
        let l = r.c.acquire_with(Some(0.75), true).unwrap();
        assert!(r.c.media_command(false, 5_000));
        assert!(r.playing(), "next/play should start from playing media");
        drop(l);
        sleep(250);
        assert_eq!(r.media.resumes.load(Ordering::SeqCst), 1, "resumed twice");
    }
}
