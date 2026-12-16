//! Pause other apps' media while NEXUS speaks, then play it again (docs/features/211).
//!
//! Windows: the system media controls (`GlobalSystemMediaTransportControlsSessionManager`), the same sessions the
//! keyboard media keys and the volume flyout use: YouTube / Netflix / Hotstar / Prime Video / Spotify web in
//! Chrome, Edge, Brave or Firefox, and the Netflix, Prime Video, Spotify, VLC and Media Player apps. A player that
//! never registers with Windows is only covered by the speech volume change.
//!
//! All WinRT calls run on one worker thread. Callers send commands over a channel; the worker processes them in
//! order and remembers what it paused, so a pause that completes after speech stopped waiting is still resumed.
//! The blind play/pause key is never used: it cannot tell whether anything is playing and could start a video the
//! user had paused.
//!
//! Two owner rules decide what is played again when speech ends:
//! - **You took it over.** A player you press play on while NEXUS talks is forgotten: never paused again by that
//!   speech and never played or paused by NEXUS afterwards, so it can never end up in the opposite state.
//! - **You moved on.** If the window or tab in front changed while NEXUS talked (you went to answer "Claude needs
//!   your attention"), the player that was in front stays paused. Players in the background (music behind your
//!   editor) still come back.
//!
//! Other OSes: no backend yet (Linux MPRIS is a later step), so speech only changes the volume there.

use std::sync::Arc;

use crate::volume::MediaBackend;

/// The backend for this OS, or `None` where pausing media is not supported.
pub fn system_backend() -> Option<Arc<dyn MediaBackend>> {
    #[cfg(windows)]
    {
        Some(Arc::new(win::SmtcBackend::new()))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Is this media session NEXUS itself? Its own audio is never paused. Pure.
pub(crate) fn is_own_session(app_id: &str) -> bool {
    let id = app_id.to_lowercase();
    id.contains("com.nexus.assistant") || id.ends_with("nexus.exe") || id == "nexus"
}

/// Which remembered sessions to resume: for every remembered app id, the first still-paused session with that id
/// that has not been taken yet. Returns indices into `paused_now`. Pure.
pub(crate) fn pick_resumes(remembered: &[String], paused_now: &[String]) -> Vec<usize> {
    let mut taken = vec![false; paused_now.len()];
    let mut out = Vec::new();
    for id in remembered {
        if let Some(i) = paused_now.iter().enumerate().position(|(i, p)| !taken[i] && p == id) {
            taken[i] = true;
            out.push(i);
        }
    }
    out
}

/// The window in front: its process (lower-case exe name) and title. The title changes with the browser tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Front {
    pub exe: String,
    pub title: String,
}

/// The process behind a media session's app id, when it can be told: `Brave._crx_…` → `brave.exe`, `Chrome` →
/// `chrome.exe`, `Spotify.exe` → `spotify.exe`. `None` for ids that do not name their process (store apps such as
/// Netflix). Pure.
pub(crate) fn app_exe_hint(app_id: &str) -> Option<String> {
    let id = app_id.to_lowercase();
    const KNOWN: &[(&str, &str)] = &[
        ("brave", "brave.exe"),
        ("msedge", "msedge.exe"),
        ("chrome", "chrome.exe"),
        ("firefox", "firefox.exe"),
        ("308046b0af4a39cb", "firefox.exe"), // Firefox's app id is a hash of its install path
        ("opera", "opera.exe"),
        ("vivaldi", "vivaldi.exe"),
        ("spotify", "spotify.exe"),
        ("vlc", "vlc.exe"),
    ];
    if let Some((_, exe)) = KNOWN.iter().find(|(k, _)| id.contains(k)) {
        return Some((*exe).to_string());
    }
    let base = id.rsplit(['\\', '/']).next().unwrap_or(&id);
    base.ends_with(".exe").then(|| base.to_string())
}

/// Was this session's player in the window in front when NEXUS paused it? Unknown players count as in front (the
/// safe side: after you move on they stay paused); with no foreground reading nothing counts as in front. Pure.
pub(crate) fn was_in_front(app_id: &str, front: Option<&Front>) -> bool {
    match (front, app_exe_hint(app_id)) {
        (None, _) => false,
        (Some(f), Some(exe)) => f.exe == exe,
        (Some(_), None) => true,
    }
}

/// Did the user switch window or tab while NEXUS talked? A NEXUS window in front at the end does not count. Pure.
pub(crate) fn user_moved(start: Option<&Front>, end: Option<&Front>) -> bool {
    match (start, end) {
        (Some(s), Some(e)) => !is_own_session(&e.exe) && (s.exe != e.exe || s.title != e.title),
        _ => false,
    }
}

/// One player NEXUS paused for the current speech.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub id: String,
    pub in_front: bool,
    /// Seen paused at least once since NEXUS paused it (before that, "Playing" may just be the pause not landed yet).
    pub seen_paused: bool,
}

/// Apply one look at the players during speech: note pauses that landed, and forget any player the user played
/// again (returns the ids forgotten). `status_of(id)` is `Some(true)` playing, `Some(false)` paused, `None` gone. Pure.
pub(crate) fn watch_step(held: &mut Vec<Held>, status_of: impl Fn(&str) -> Option<bool>) -> Vec<String> {
    let mut forgotten = Vec::new();
    held.retain_mut(|h| match status_of(&h.id) {
        Some(false) => {
            h.seen_paused = true;
            true
        }
        Some(true) if h.seen_paused => {
            forgotten.push(h.id.clone());
            false
        }
        _ => true,
    });
    forgotten
}

/// Which held players to play again when speech ends: all of them, except the one in front when the user moved to
/// another window or tab. Returns (to resume, left paused). Pure.
pub(crate) fn resume_plan(held: &[Held], moved: bool) -> (Vec<String>, Vec<String>) {
    let (keep, play): (Vec<&Held>, Vec<&Held>) = held.iter().partition(|h| moved && h.in_front);
    (play.iter().map(|h| h.id.clone()).collect(), keep.iter().map(|h| h.id.clone()).collect())
}

#[cfg(windows)]
mod win {
    use super::{is_own_session, pick_resumes, resume_plan, user_moved, was_in_front, watch_step, Front, Held};
    use crate::volume::MediaBackend;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };

    /// How often the worker looks at the paused players while NEXUS talks.
    const WATCH_EVERY: Duration = Duration::from_millis(250);

    enum Cmd {
        Pause(Sender<()>),
        Resume,
        Forget,
    }

    pub struct SmtcBackend {
        tx: Mutex<Option<Sender<Cmd>>>,
        /// How many sessions the worker paused and still remembers.
        held: Arc<AtomicUsize>,
    }

    impl SmtcBackend {
        pub fn new() -> Self {
            Self { tx: Mutex::new(None), held: Arc::new(AtomicUsize::new(0)) }
        }

        /// The worker is started on first use, so a NEXUS that never speaks over media never creates it.
        fn send(&self, cmd: Cmd) {
            let mut guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_none() {
                let (tx, rx) = channel::<Cmd>();
                let held = Arc::clone(&self.held);
                let spawned = std::thread::Builder::new().name("media-hold".into()).spawn(move || worker(rx, held));
                if let Err(e) = spawned {
                    tracing::warn!("[MEDIA] could not start the media worker: {e}");
                    return;
                }
                *guard = Some(tx);
            }
            if let Some(tx) = guard.as_ref() {
                if tx.send(cmd).is_err() {
                    *guard = None; // the worker died; the next call starts a new one
                }
            }
        }
    }

    impl MediaBackend for SmtcBackend {
        fn pause_playing(&self, timeout: Duration) {
            let (done_tx, done_rx) = channel();
            self.send(Cmd::Pause(done_tx));
            if done_rx.recv_timeout(timeout).is_err() {
                tracing::debug!("[MEDIA] players still pausing after {} ms; speaking anyway", timeout.as_millis());
            }
        }
        fn resume_paused(&self) {
            self.send(Cmd::Resume);
        }
        fn forget(&self) {
            self.send(Cmd::Forget);
        }
        fn has_paused(&self) -> bool {
            self.held.load(Ordering::SeqCst) > 0
        }
    }

    fn foreground() -> Option<Front> {
        Some(Front {
            exe: crate::browser_url::foreground_process_name()?.to_lowercase(),
            title: crate::browser_url::foreground_window_title().unwrap_or_default(),
        })
    }

    fn worker(rx: std::sync::mpsc::Receiver<Cmd>, held_count: Arc<AtomicUsize>) {
        let mut manager: Option<Manager> = None;
        // The players NEXUS paused for the current speech, and the window in front when it paused them.
        let mut held: Vec<Held> = Vec::new();
        let mut hold_front: Option<Front> = None;
        loop {
            // While holding players, wake up regularly to watch them; otherwise sleep until a command.
            let cmd = if held.is_empty() {
                match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            } else {
                match rx.recv_timeout(WATCH_EVERY) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if manager.is_none() {
                manager = Manager::RequestAsync().and_then(|op| op.get()).map_err(|e| {
                    tracing::warn!("[MEDIA] system media controls unavailable: {e}");
                }).ok();
            }
            match cmd {
                None => {
                    if let Some(m) = manager.as_ref() {
                        watch(m, &mut held);
                    }
                }
                Some(Cmd::Pause(done)) => {
                    let front = foreground();
                    if hold_front.is_none() {
                        hold_front = front.clone();
                    }
                    if let Some(m) = manager.as_ref() {
                        for id in pause_all_playing(m) {
                            let in_front = was_in_front(&id, front.as_ref());
                            held.push(Held { id, in_front, seen_paused: false });
                        }
                    }
                    let _ = done.send(());
                }
                Some(Cmd::Resume) => {
                    let end = foreground();
                    let moved = user_moved(hold_front.as_ref(), end.as_ref());
                    let (play, keep) = resume_plan(&held, moved);
                    for id in &keep {
                        tracing::info!("[MEDIA] you switched window or tab while NEXUS talked; leaving '{id}' paused");
                    }
                    if let Some(m) = manager.as_ref() {
                        resume(m, &play);
                    }
                    held.clear();
                    hold_front = None;
                }
                Some(Cmd::Forget) => {
                    held.clear();
                    hold_front = None;
                }
            }
            held_count.store(held.len(), Ordering::SeqCst);
        }
    }

    fn sessions(m: &Manager) -> Vec<(String, Session, Status)> {
        let Ok(list) = m.GetSessions() else { return Vec::new() };
        let n = list.Size().unwrap_or(0);
        (0..n)
            .filter_map(|i| {
                let s = list.GetAt(i).ok()?;
                let id = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
                let status = s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok()?;
                Some((id, s, status))
            })
            .collect()
    }

    /// The user pressed play on a player NEXUS paused: forget it, so NEXUS never touches it again this speech.
    fn watch(m: &Manager, held: &mut Vec<Held>) {
        let all = sessions(m);
        let status_of = |id: &str| -> Option<bool> {
            let mine: Vec<&Status> = all.iter().filter(|(i, _, _)| i == id).map(|(_, _, st)| st).collect();
            if mine.is_empty() {
                None
            } else {
                Some(mine.iter().any(|st| **st == Status::Playing))
            }
        };
        for id in watch_step(held, status_of) {
            tracing::info!("[MEDIA] you played '{id}' yourself while NEXUS talked; NEXUS will leave it alone");
        }
    }

    fn pause_all_playing(m: &Manager) -> Vec<String> {
        let mut out = Vec::new();
        for (id, s, status) in sessions(m) {
            if status != Status::Playing || is_own_session(&id) {
                continue;
            }
            match s.TryPauseAsync().and_then(|op| op.get()) {
                Ok(true) => {
                    tracing::info!("[MEDIA] paused '{id}' for speech");
                    out.push(id);
                }
                Ok(false) => tracing::info!("[MEDIA] '{id}' refused to pause"),
                Err(e) => tracing::warn!("[MEDIA] pausing '{id}' failed: {e}"),
            }
        }
        out
    }

    fn resume(m: &Manager, remembered: &[String]) {
        if remembered.is_empty() {
            return;
        }
        let all = sessions(m);
        // Only sessions that are still paused: one the user closed or already played again is left alone.
        let paused_now: Vec<&(String, Session, Status)> = all.iter().filter(|(_, _, st)| *st == Status::Paused).collect();
        let ids: Vec<String> = paused_now.iter().map(|(id, _, _)| id.clone()).collect();
        for i in pick_resumes(remembered, &ids) {
            let (id, s, _) = paused_now[i];
            match s.TryPlayAsync().and_then(|op| op.get()) {
                Ok(true) => tracing::info!("[MEDIA] resumed '{id}'"),
                Ok(false) => tracing::info!("[MEDIA] '{id}' refused to resume"),
                Err(e) => tracing::warn!("[MEDIA] resuming '{id}' failed: {e}"),
            }
        }
    }

    /// Live: lists the media sessions Windows reports (pauses nothing). `cargo test media_hold -- --ignored`.
    #[test]
    #[ignore]
    fn live_lists_sessions() {
        let m = Manager::RequestAsync().and_then(|op| op.get()).expect("media manager");
        for (id, _, status) in sessions(&m) {
            println!("{id}: {:?}", status.0);
        }
        println!("front: {:?}", foreground());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(exe: &str, title: &str) -> Front {
        Front { exe: exe.into(), title: title.into() }
    }

    fn held(id: &str, in_front: bool) -> Held {
        Held { id: id.into(), in_front, seen_paused: false }
    }

    #[test]
    fn nexus_itself_is_never_paused() {
        assert!(is_own_session("com.nexus.assistant"));
        assert!(is_own_session(r"C:\Program Files\NEXUS\nexus.exe"));
        assert!(!is_own_session("Chrome"));
        assert!(!is_own_session("MSEdge"));
        assert!(!is_own_session("Spotify.exe"));
        assert!(!is_own_session("4DF9E0F8.Netflix_mcm4njqhnhss8!Netflix.App"));
    }

    #[test]
    fn resumes_only_what_was_paused_and_still_is() {
        let remembered = vec!["Chrome".to_string(), "Spotify.exe".to_string()];
        // Spotify was played again by the user (not paused now); VLC was paused by the user before speech.
        let paused_now = vec!["VLC".to_string(), "Chrome".to_string()];
        assert_eq!(pick_resumes(&remembered, &paused_now), vec![1]);
    }

    #[test]
    fn one_resume_per_paused_session_of_the_same_app() {
        let remembered = vec!["Chrome".to_string()];
        let paused_now = vec!["Chrome".to_string(), "Chrome".to_string()];
        assert_eq!(pick_resumes(&remembered, &paused_now), vec![0]);
        let two = vec!["Chrome".to_string(), "Chrome".to_string()];
        assert_eq!(pick_resumes(&two, &paused_now), vec![0, 1]);
    }

    #[test]
    fn nothing_remembered_resumes_nothing() {
        assert!(pick_resumes(&[], &["Chrome".to_string()]).is_empty());
    }

    #[test]
    fn app_ids_name_their_process() {
        assert_eq!(app_exe_hint("Brave._crx_agimnkijcamfeangaknmldooml").as_deref(), Some("brave.exe"));
        assert_eq!(app_exe_hint("Chrome").as_deref(), Some("chrome.exe"));
        assert_eq!(app_exe_hint("MSEdge").as_deref(), Some("msedge.exe"));
        assert_eq!(app_exe_hint("308046B0AF4A39CB").as_deref(), Some("firefox.exe"));
        assert_eq!(app_exe_hint("Spotify.exe").as_deref(), Some("spotify.exe"));
        assert_eq!(app_exe_hint(r"C:\Tools\mpv.exe").as_deref(), Some("mpv.exe"));
        assert_eq!(app_exe_hint("4DF9E0F8.Netflix_mcm4njqhnhss8!Netflix.App"), None);
    }

    #[test]
    fn the_player_in_front_is_known() {
        let f = front("brave.exe", "Some video - YouTube");
        assert!(was_in_front("Brave._crx_agimnkijcamfeangaknmldooml", Some(&f)));
        assert!(!was_in_front("Spotify.exe", Some(&f)), "music behind the browser is background");
        assert!(was_in_front("4DF9E0F8.Netflix_mcm4njqhnhss8!Netflix.App", Some(&f)), "unknown counts as in front");
        assert!(!was_in_front("Chrome", None), "no reading: nothing is in front");
    }

    #[test]
    fn switching_window_or_tab_is_moving_on() {
        let video = front("brave.exe", "Lo-fi beats - YouTube");
        assert!(!user_moved(Some(&video), Some(&video)));
        assert!(user_moved(Some(&video), Some(&front("brave.exe", "Claude"))), "another tab");
        assert!(user_moved(Some(&video), Some(&front("code.exe", "main.rs - VS Code"))), "another window");
        assert!(!user_moved(Some(&video), Some(&front("nexus.exe", "NEXUS"))), "a NEXUS window is not moving on");
        assert!(!user_moved(None, Some(&video)));
        assert!(!user_moved(Some(&video), None));
    }

    #[test]
    fn after_moving_on_the_front_video_stays_paused_and_background_music_returns() {
        let h = vec![held("Brave._crx_x", true), held("Spotify.exe", false)];
        let (play, keep) = resume_plan(&h, true);
        assert_eq!(play, vec!["Spotify.exe"]);
        assert_eq!(keep, vec!["Brave._crx_x"]);
        let (play, keep) = resume_plan(&h, false);
        assert_eq!(play, vec!["Brave._crx_x", "Spotify.exe"]);
        assert!(keep.is_empty());
    }

    #[test]
    fn a_player_the_user_plays_during_speech_is_forgotten() {
        let mut h = vec![held("Chrome", true), held("Spotify.exe", false)];
        // Just after the pause the status may still read Playing: not a take-over yet.
        assert!(watch_step(&mut h, |_| Some(true)).is_empty());
        assert_eq!(h.len(), 2);
        // The pause lands.
        assert!(watch_step(&mut h, |_| Some(false)).is_empty());
        // The user presses play on Chrome.
        let gone = watch_step(&mut h, |id| Some(id == "Chrome"));
        assert_eq!(gone, vec!["Chrome"]);
        assert_eq!(h.len(), 1);
        // ...and pauses it again: NEXUS no longer holds it, so it will not play it at the end.
        let (play, _) = resume_plan(&h, false);
        assert_eq!(play, vec!["Spotify.exe"]);
    }

    #[test]
    fn a_closed_player_is_kept_until_the_end_and_simply_not_found() {
        let mut h = vec![held("Chrome", true)];
        assert!(watch_step(&mut h, |_| None).is_empty());
        assert_eq!(h.len(), 1);
    }
}
