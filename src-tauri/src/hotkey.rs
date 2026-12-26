//! Global hotkeys and action dispatch.
//!
//! Hotkeys:
//!   - `CommandOrControl+Space`: Symmetric agent call / cancel.
//!     If the agent is active (capturing audio, speaking TTS, processing a
//!     request, or running a ghost session), cancels the active agent and
//!     hides the orb. If the agent is idle, calls the agent (plays the wake
//!     cue, starts STT capture, and wakes the orb). Windows (settings, sidebar,
//!     setup) are closed by Escape, never by this hotkey.
//!     Tap: silence ends the turn and the words are a command. Hold and talk: it
//!     listens until the key comes up, through any silence (10 minutes at most);
//!     with the cursor in a text box the words are typed there, otherwise they
//!     are a command.
//!   - `CommandOrControl+Shift+S`: Opens the Command Hub settings sidebar directly.
//!   - `CommandOrControl+Alt+X`: Stage kill switch: destroys and disables the
//!     fullscreen overlay for the session as an escape hatch even if the renderer
//!     is wedged.
//!
//! NOTE: The global-shortcut plugin is not available on Linux.
//! This entire module is compiled only on Windows and macOS.

#![cfg(not(target_os = "linux"))]

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

const HOTKEYS: &[&str] = &[
    "CommandOrControl+Space",
    "CommandOrControl+Shift+S",
    "CommandOrControl+Alt+X",
    // Sidebar depth, from any window: the sidebar cannot hear the plain arrow keys while another window has focus
    // (or while it is behind everything), so these work without focusing it.
    "CommandOrControl+Alt+Down",
    "CommandOrControl+Alt+Up",
];

/// Ctrl+Space held at least this long is "listen while I hold it"; anything shorter is a tap.
const HELD_AFTER_MS: u128 = 400;
/// A released capture that is still open this much later has no microphone audio arriving.
const STUCK_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

/// When the Ctrl+Space or Copilot press that called NEXUS went down.
static CALL_DOWN: parking_lot::Mutex<Option<std::time::Instant>> = parking_lot::Mutex::new(None);

/// Is the call key down on a recording it started?
pub(crate) fn call_key_down() -> bool {
    CALL_DOWN.lock().is_some()
}
/// Live runtime toggle for the owner-laptop Copilot button wake hook.
static COPILOT_WAKE_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

pub(crate) fn set_copilot_wake_enabled(enabled: bool) {
    COPILOT_WAKE_ENABLED.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// When the call key last CANCELLED something.
static LAST_CANCEL: parking_lot::Mutex<Option<std::time::Instant>> = parking_lot::Mutex::new(None);
/// A call this soon after a cancel is the same press counted twice (owner's log 2026-12-09: the Copilot key cancelled
/// "play host" and 0.44 s later "called" NEXUS again, so it listened when the owner wanted it closed). Long enough to
/// swallow that, short enough that a deliberate second press still calls.
const CALL_AFTER_CANCEL_MS: u128 = 800;

/// Ignore this call because a cancel happened `since_ms` ago? Pure.
pub(crate) fn ignore_call_after_cancel(since_ms: Option<u128>) -> bool {
    since_ms.is_some_and(|ms| ms < CALL_AFTER_CANCEL_MS)
}

/// When the call key last CALLED NEXUS.
static LAST_CALL: parking_lot::Mutex<Option<std::time::Instant>> = parking_lot::Mutex::new(None);
/// A cancel this soon after a call, with nothing said, is the same press counted twice (owner's log 2026-12-17: every
/// Copilot "calling" was followed 0.4-0.76 s later by a "canceling" with no speech).
const CANCEL_AFTER_CALL_MS: u128 = 800;

/// Ignore this cancel because the key just called `since_ms` ago and nothing was said? Pure.
pub(crate) fn ignore_cancel_after_call(since_ms: Option<u128>, had_speech: bool) -> bool {
    !had_speech && since_ms.is_some_and(|ms| ms < CANCEL_AFTER_CALL_MS)
}

/// Was this a hold (end the turn now) rather than a tap (let silence end it)? Pure.
pub(crate) fn was_held(held_ms: u128) -> bool {
    held_ms >= HELD_AFTER_MS
}

/// Which key called NEXUS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallKey {
    CtrlSpace,
    /// The owner-laptop Copilot button.
    #[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
    Copilot,
}

impl CallKey {
    /// The chord name used by `dispatch_pressed`, and the wake source shown to the screen.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::CtrlSpace => ("CommandOrControl+Space", "hotkey"),
            #[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
            Self::Copilot => ("CopilotButton", "copilot-key"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyEvent {
    Down(CallKey),
    Up(CallKey),
    /// The release of the last press never arrived.
    #[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
    Lost,
}

/// What the call key means, once its contacts have settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyAct {
    Press(CallKey),
    /// The key really came up.
    Release,
    /// The press did not start listening (it cancelled something, or was taken for a double count), yet the key is
    /// still down: the user is talking into it.
    StillHeld(CallKey),
    #[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
    Lost,
}

/// A release counts only after the key has stayed up this long. The owner's Copilot key came up and went down again
/// 110 ms later in the middle of a sentence (log 2026-12-20 10:42:06): the recording ended and the sentence was lost.
/// It also records the last syllable when the key is let go a little early.
const RELEASE_SETTLE: std::time::Duration = std::time::Duration::from_millis(180);
/// A key still down this long after a press that did not start listening is held on purpose.
const HELD_ANYWAY: std::time::Duration = std::time::Duration::from_millis(700);

/// Turn raw key events into meanings, one at a time and in order, until the sender is gone. `act` does the work and
/// says whether a press started listening.
pub(crate) fn pump_call_key(
    events: &std::sync::mpsc::Receiver<KeyEvent>,
    settle: std::time::Duration,
    held_anyway: std::time::Duration,
    mut act: impl FnMut(KeyAct) -> bool,
) {
    use std::sync::mpsc::RecvTimeoutError;
    let mut next: Option<KeyEvent> = None;
    loop {
        let event = match next.take() {
            Some(e) => e,
            None => match events.recv() {
                Ok(e) => e,
                Err(_) => return,
            },
        };
        match event {
            KeyEvent::Down(key) => {
                if act(KeyAct::Press(key)) {
                    continue;
                }
                match events.recv_timeout(held_anyway) {
                    Ok(e) => next = Some(e),
                    Err(RecvTimeoutError::Timeout) => {
                        act(KeyAct::StillHeld(key));
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            KeyEvent::Up(key) => match events.recv_timeout(settle) {
                // the key bounced: the same press goes on
                Ok(KeyEvent::Down(again)) if again == key => {
                    tracing::info!("hotkey: the key came up and went down again at once, still the same press");
                }
                Ok(other) => {
                    act(KeyAct::Release);
                    next = Some(other);
                }
                Err(RecvTimeoutError::Timeout) => {
                    act(KeyAct::Release);
                }
                Err(RecvTimeoutError::Disconnected) => {
                    act(KeyAct::Release);
                    return;
                }
            },
            #[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
            KeyEvent::Lost => {
                act(KeyAct::Lost);
            }
        }
    }
}

static KEY_EVENTS: std::sync::OnceLock<parking_lot::Mutex<std::sync::mpsc::Sender<KeyEvent>>> = std::sync::OnceLock::new();

/// Report the call key. Never blocks: the work happens on the call-key thread.
pub(crate) fn key_event(event: KeyEvent) {
    if let Some(tx) = KEY_EVENTS.get() {
        let _ = tx.lock().send(event);
    }
}

/// One thread for both call keys, so a press is never handled before the release that came first.
fn start_key_thread<R: Runtime>(app: &AppHandle<R>) {
    let (tx, rx) = std::sync::mpsc::channel();
    if KEY_EVENTS.set(parking_lot::Mutex::new(tx)).is_err() {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new().name("call-key".into()).spawn(move || {
        pump_call_key(&rx, RELEASE_SETTLE, HELD_ANYWAY, |what| match what {
            KeyAct::Press(key) => {
                // the recording the last release ended closes with the next chunk of audio: not "still listening"
                crate::wakeword_oww::wait_for_closing_hold();
                let (hk, source) = key.names();
                dispatch_pressed(app.clone(), hk, source)
            }
            KeyAct::StillHeld(key) => {
                still_held(&app, key);
                true
            }
            KeyAct::Release => {
                call_key_released(&app);
                true
            }
            #[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
            KeyAct::Lost => {
                #[cfg(all(target_os = "windows", feature = "owner-laptop"))]
                drop_stale_call(&app);
                true
            }
        });
    });
}

/// This hold began as a cancel: if nothing is said into it, it ends without a word.
static QUIET_IF_SILENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The key cancelled something and stayed down: listen, so that what is being said into it is not lost.
fn still_held<R: Runtime>(app: &AppHandle<R>, key: CallKey) {
    if crate::ghost::session_active() || crate::gemini_live::tap_active() || crate::wakeword_oww::stt_capturing() {
        return;
    }
    tracing::info!("hotkey: the key is still held after a press that did not call, listening");
    call(app, key.names().1);
    QUIET_IF_SILENT.store(true, std::sync::atomic::Ordering::SeqCst);
}

fn call_key_released<R: Runtime>(app: &AppHandle<R>) {
    let Some(down) = CALL_DOWN.lock().take() else { return };
    let _ = tauri::Emitter::emit(app, "orb:key_held", false);
    let quiet_if_silent = QUIET_IF_SILENT.swap(false, std::sync::atomic::Ordering::SeqCst);
    if quiet_if_silent && !crate::wakeword_oww::stt_capture_had_speech() {
        tracing::info!("hotkey: nothing was said after the cancel, closing");
        crate::wakeword_oww::abort_stt_capture();
        let _ = tauri::Emitter::emit(app, "orb:cancel", ());
        return;
    }
    let held = down.elapsed().as_millis();
    if !was_held(held) && !quiet_if_silent {
        crate::wakeword_oww::unhold_capture();
        return;
    }
    let types = crate::typing::box_at_press();
    tracing::info!("hotkey: call key released after {held} ms, {}", if types { "typing" } else { "command" });
    let Some(session) = crate::wakeword_oww::release_hold_capture(types) else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(STUCK_AFTER);
        if crate::wakeword_oww::drop_stuck_hold(session) {
            let _ = tauri::Emitter::emit(&app, "orb:hold_end", ());
            tracing::warn!("hotkey: no microphone audio arrived, capture dropped");
        }
    });
}

/// Forget a call whose key release never arrived. Its recording is dropped: nothing from it is typed or run.
#[cfg(all(target_os = "windows", feature = "owner-laptop"))]
fn drop_stale_call<R: Runtime>(app: &AppHandle<R>) {
    CALL_DOWN.lock().take();
    QUIET_IF_SILENT.store(false, std::sync::atomic::Ordering::SeqCst);
    let dropped = crate::wakeword_oww::drop_open_hold();
    tracing::warn!("hotkey: the Copilot key's release never arrived; forgotten (recording dropped: {dropped})");
    let _ = tauri::Emitter::emit(app, "orb:key_held", false);
    if dropped {
        let _ = tauri::Emitter::emit(app, "orb:cancel", ());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AgentState {
    pub capturing: bool,
    pub speaking: bool,
    pub has_request: bool,
    pub ghost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    OpenSettings,
    KillStage,
    /// Sidebar behind every window (`true`) or back in front (`false`).
    SidebarDepth { back: bool },
    Cancel { abort_ghost: bool },
    Call,
}

/// Pure hotkey action decision based on hotkey chord and live agent activity.
pub(crate) fn decide(hotkey: &str, state: AgentState) -> Press {
    match hotkey {
        "CommandOrControl+Shift+S" => Press::OpenSettings,
        "CommandOrControl+Alt+X" => Press::KillStage,
        "CommandOrControl+Alt+Down" => Press::SidebarDepth { back: true },
        "CommandOrControl+Alt+Up" => Press::SidebarDepth { back: false },
        _ => {
            // Only speaking: the owner presses to answer or to cut in ("How can I help?" -> press -> talk). Stop the
            // voice and listen, the way a wake word over speech does. Pressing it while listening, thinking or in
            // Ghost mode still cancels (live log 2026-12-15 15:05:48: a press during "How can I help?" cancelled
            // the whole turn and the owner had to press again).
            if state.speaking && !(state.capturing || state.has_request || state.ghost) {
                return Press::Call;
            }
            if state.capturing || state.speaking || state.has_request || state.ghost {
                Press::Cancel {
                    abort_ghost: state.ghost,
                }
            } else {
                Press::Call
            }
        }
    }
}

/// Stop everything NEXUS is doing: its voice, the request in flight, the turn still being transcribed, hands-free
/// typing, the microphone, and (when asked) the Ghost session. The call key's cancel and Esc twice
/// (`ghost_guard`) both end up here. `source` names who asked, for the logs.
pub(crate) fn cancel_everything<R: Runtime>(handle: &AppHandle<R>, source: &str, abort_ghost: bool) {
    // 1. Stop TTS audio immediately, and a ringing alarm
    let _ = crate::tts::stop_tts();
    crate::alarm_ring::stop();
    let _ = tauri::Emitter::emit(handle, "tts:stop", ());
    if let Some(ms) = handle.try_state::<std::sync::Arc<crate::meeting_detect::MeetingState>>() {
        ms.set_tts_playing(false);
    }

    // 2. Cancel in-flight orchestrator requests
    crate::orchestrator::cancel_active();
    // ... and the turn that is still on its way from speech-to-text, if any
    crate::turn_pending::cancel();

    // ... and hands-free typing, which would otherwise re-open the microphone
    crate::typing::end(handle, source);

    // 3. Abort STT capture, and type nothing that was already recorded: the user said stop
    crate::wakeword_oww::cancel_holds();
    crate::wakeword_oww::abort_stt_capture();
    CALL_DOWN.lock().take();
    let _ = tauri::Emitter::emit(handle, "orb:key_held", false);

    // 4. If ghost session was active, abort it
    if abort_ghost {
        let app_clone = handle.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::ghost::ghost_abort(app_clone).await;
        });
    }

    // 5. Emit cancellation event to stage overlay to immediately hide orb & reset to idle
    let _ = tauri::Emitter::emit(handle, "orb:cancel", ());
    *LAST_CANCEL.lock() = Some(std::time::Instant::now());
}

/// Act on a pressed chord. Returns true when a call key's press was dealt with and its release needs nothing more
/// than the usual; false when it did not start listening although the key may be held to talk.
fn dispatch_pressed<R: Runtime>(handle: AppHandle<R>, hk: &str, wake_source: &str) -> bool {
    let state = AgentState {
        capturing: crate::wakeword_oww::stt_capturing(),
        speaking: handle
            .try_state::<std::sync::Arc<crate::meeting_detect::MeetingState>>()
            .map(|ms| ms.tts_playing.load(std::sync::atomic::Ordering::Relaxed))
            .unwrap_or(false),
        // A heard turn still being transcribed counts as "thinking": no request exists yet.
        has_request: crate::orchestrator::has_active_request() || crate::turn_pending::is_pending(),
        ghost: crate::ghost::session_active(),
    };
    let is_call_key = matches!(hk, "CommandOrControl+Space" | "CopilotButton");
    // between two sentences hands-free typing looks idle: call key must end it, not call NEXUS
    if is_call_key && crate::typing::active() {
        crate::typing::end(&handle, hk);
        if !(state.speaking || state.has_request) {
            return false;
        }
    }

    // voiceMode = live: the call key opens a Gemini Live call, or hangs the open one up (docs/features/212 B5).
    if is_call_key && crate::gemini_live::open_or_toggle(&handle, "hotkey") {
        return true;
    }

    match decide(hk, state) {
        Press::OpenSettings => {
            // Ctrl+Shift+S → open settings sidebar directly
            tracing::info!("hotkey ({}) → opening settings sidebar", hk);
            let app_clone = handle.clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::commands::show_settings_sidebar(app_clone).await;
            });
        }
        Press::SidebarDepth { back } => {
            tracing::info!("hotkey ({}) → sidebar {}", hk, if back { "behind every window" } else { "to the front" });
            crate::commands::apply_sidebar_depth(&handle, back);
        }
        Press::KillStage => {
            // Ctrl+Alt+X → stage kill-switch: destroy + disable the
            // fullscreen overlay for the session (blackout escape hatch
            // even if the renderer is wedged and can't hear IPC).
            tracing::warn!("hotkey ({}) → stage kill-switch", hk);
            let app_clone = handle.clone();
            tauri::async_runtime::spawn(async move {
                crate::orchestrator::request_barge_in("hotkey-stage-kill");
                let _ = crate::stage::stage_hide_kill(app_clone).await;
            });
        }
        Press::Cancel { .. }
            if is_call_key
                && state.capturing
                && !state.speaking
                && !state.has_request
                && ignore_cancel_after_call(
                    LAST_CALL.lock().map(|t| t.elapsed().as_millis()),
                    crate::wakeword_oww::stt_capture_had_speech(),
                ) =>
        {
            // The recording stays open, and it belongs to this press now: held down, it lasts until the key comes up.
            let mine = crate::wakeword_oww::hold_open_capture();
            tracing::info!("hotkey ({}) → same press counted twice, the recording goes on (held: {mine})", hk);
            if mine {
                hold_begins(&handle);
            }
        }
        Press::Cancel { abort_ghost } => {
            // Call key → agent is active: cancel calling agent.
            tracing::info!(
                "hotkey ({}) → agent is active (capturing={}, speaking={}, thinking={}, ghost={}), CANCELING calling agent",
                hk, state.capturing, state.speaking, state.has_request, state.ghost
            );
            cancel_everything(&handle, hk, abort_ghost);
            // after leaving Ghost mode the key only meant "stop"
            return abort_ghost;
        }
        Press::Call
            if is_call_key && ignore_call_after_cancel(LAST_CANCEL.lock().map(|t| t.elapsed().as_millis())) =>
        {
            tracing::info!("hotkey ({}) → ignored: it just cancelled, this is the same press counted twice", hk);
            return false;
        }
        Press::Call => {
            // Agent is idle → CALL the agent
            tracing::info!("hotkey ({}) → agent is idle, CALLING agent", hk);
            println!("[ORB-HOTKEY] Hotkey ({hk}) → agent idle, calling agent & waking orb to listening");

            call(&handle, wake_source);
        }
    }
    true
}

/// The key is down and recording: from now on only its release ends the recording.
fn hold_begins<R: Runtime>(handle: &AppHandle<R>) {
    *CALL_DOWN.lock() = Some(std::time::Instant::now());
    crate::typing::note_key_down();
    let _ = tauri::Emitter::emit(handle, "orb:key_held", true);
}

/// Wake NEXUS and listen for as long as the key stays down.
fn call<R: Runtime>(handle: &AppHandle<R>, wake_source: &str) {
    // Cancel any stale request slot just in case
    crate::orchestrator::request_barge_in(if wake_source == "copilot-key" { "copilot-wake" } else { "hotkey-wake" });
    let _ = tauri::Emitter::emit(handle, "tts:stop", ());
    let _ = crate::tts::stop_tts();

    // Only pre-start local STT sidecar if cloud STT won't be used
    // (saves ~340 MB RAM when Groq cloud STT is active).
    let groq_key = crate::commands::read_groq_api_key(handle);
    let local_only = crate::commands::read_local_stt_only(handle);
    if groq_key.is_empty() || local_only {
        std::thread::spawn(|| {
            crate::lazy_stt::ensure_stt_running();
        });
    } else {
        tracing::info!("hotkey: Groq cloud STT configured, skipping local sidecar pre-start (saves RAM)");
    }

    // Warm wake audio + cloud pools while the user speaks (rate-limited, non-blocking).
    crate::wake_cue::prewarm();
    crate::router::warm_on_wake(handle);
    crate::screen_quick::prefetch_on_wake(handle);
    crate::stt::prewarm(handle);
    crate::media_player::learn_library_soon();
    crate::volume::note_pause_media_setting(crate::commands::read_pause_media(handle));

    // "I heard you" sound (skipped in meetings / when switched off), then capture.
    crate::wake_cue::play_for_wake(handle);

    // Start Rust-side STT capture. While the key stays down silence does not end it; a tap
    // turns it back into an ordinary capture on release.
    *LAST_CALL.lock() = Some(std::time::Instant::now());
    crate::wakeword_oww::start_hold_capture();
    hold_begins(handle);
    crate::window_manager::wake_orb_src(handle, wake_source);
}

/// Pure decision for the Windows Copilot key (`VK_F23` = `0x86`) inside the low-level hook.
/// Compiled only where the hook exists (and for tests).
#[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopilotHookDecision {
    PassThrough,
    SwallowIgnore,
    SwallowPress,
    SwallowRelease,
}

#[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
const VK_F23_CODE: u32 = 0x86;

/// A held key repeats at most about a second apart. A key-down later than this, while the key still counts as
/// held, means its release never arrived (the screen locked mid-hold, for example).
#[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
const STALE_HOLD_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

/// Is the remembered hold left over from a lost release? Pure.
#[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
pub(crate) fn hold_is_stale(held: bool, is_key_down: bool, since_last_down: Option<std::time::Duration>) -> bool {
    held && is_key_down && since_last_down.is_some_and(|gap| gap > STALE_HOLD_AFTER)
}

/// Ctrl or Alt only stop a new press from being taken. Once a press was taken, its repeats and its release are
/// taken too, whatever else is held by then: a release that slipped through would leave the key stuck.
#[cfg(any(test, all(target_os = "windows", feature = "owner-laptop")))]
pub(crate) fn copilot_key_action(
    enabled: bool,
    is_key_down: bool,
    vk: u32,
    ctrl_or_alt: bool,
    already_held: bool,
) -> CopilotHookDecision {
    if vk != VK_F23_CODE {
        return CopilotHookDecision::PassThrough;
    }
    match (already_held, is_key_down) {
        (true, true) => CopilotHookDecision::SwallowIgnore,
        (true, false) => CopilotHookDecision::SwallowRelease,
        (false, true) if enabled && !ctrl_or_alt => CopilotHookDecision::SwallowPress,
        (false, _) => CopilotHookDecision::PassThrough,
    }
}

#[cfg(all(target_os = "windows", feature = "owner-laptop"))]
mod copilot_hook {
    use super::{
        copilot_key_action, hold_is_stale, key_event, CallKey, CopilotHookDecision, KeyEvent, COPILOT_WAKE_ENABLED,
        VK_F23_CODE,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    /// When the key last went down (its auto-repeats count).
    static LAST_DOWN: parking_lot::Mutex<Option<std::time::Instant>> = parking_lot::Mutex::new(None);

    static COPILOT_HELD: AtomicBool = AtomicBool::new(false);
    const NEXUS_MASK_EXTRA: usize = 0x4E58_4350; // "NXCP"
    const VK_MASK_DUMMY: u16 = 0xFC; // VK_NONAME — suppresses Start Menu when LWin releases

    fn suppress_start_menu_if_lwin_down() {
        let lwin_down = (unsafe { GetAsyncKeyState(VK_LWIN.0 as i32) } as u16 & 0x8000) != 0;
        if !lwin_down {
            return;
        }
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(VK_MASK_DUMMY),
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: NEXUS_MASK_EXTRA,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(VK_MASK_DUMMY),
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: NEXUS_MASK_EXTRA,
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    unsafe extern "system" fn ll_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && lparam.0 != 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if kb.dwExtraInfo == NEXUS_MASK_EXTRA {
                return CallNextHookEx(None, code, wparam, lparam);
            }
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if is_down || is_up {
                let ctrl_down = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                let alt_down = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                let enabled = COPILOT_WAKE_ENABLED.load(Ordering::Relaxed);
                let mut held = COPILOT_HELD.load(Ordering::SeqCst);
                if kb.vkCode == VK_F23_CODE && is_down {
                    let since = LAST_DOWN.lock().replace(std::time::Instant::now()).map(|t| t.elapsed());
                    if hold_is_stale(held, is_down, since) {
                        COPILOT_HELD.store(false, Ordering::SeqCst);
                        held = false;
                        key_event(KeyEvent::Lost);
                    }
                }

                match copilot_key_action(enabled, is_down, kb.vkCode, ctrl_down || alt_down, held) {
                    CopilotHookDecision::PassThrough => {}
                    CopilotHookDecision::SwallowIgnore => return LRESULT(1),
                    CopilotHookDecision::SwallowPress => {
                        COPILOT_HELD.store(true, Ordering::SeqCst);
                        suppress_start_menu_if_lwin_down();
                        key_event(KeyEvent::Down(CallKey::Copilot));
                        return LRESULT(1);
                    }
                    CopilotHookDecision::SwallowRelease => {
                        COPILOT_HELD.store(false, Ordering::SeqCst);
                        key_event(KeyEvent::Up(CallKey::Copilot));
                        return LRESULT(1);
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    pub fn init() {
        if !crate::laptop_gate::is_owner_laptop() {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("copilot-key-hook".into())
            .spawn(move || unsafe {
                let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0)
                else {
                    tracing::warn!("[copilot-hook] SetWindowsHookExW(WH_KEYBOARD_LL) failed");
                    return;
                };
                tracing::info!("[copilot-hook] Windows Copilot button wake hook active (owner laptop)");
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(hook);
            });
    }
}

pub fn init<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    if let Ok(dir) = app.path().app_data_dir() {
        set_copilot_wake_enabled(crate::memcore::flag(&dir, "copilotWakeEnabled", true));
    }

    start_key_thread(app);
    #[cfg(all(target_os = "windows", feature = "owner-laptop"))]
    copilot_hook::init();

    for &hk in HOTKEYS {
        let sc: Shortcut = match hk.parse() {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("Failed to parse hotkey '{hk}': {e}");
                continue;
            }
        };

        let handle = app.clone();
        if let Err(e) = app.global_shortcut().on_shortcut(sc, move |_app, _shortcut, event| {
            let down = event.state() == ShortcutState::Pressed;
            if hk == "CommandOrControl+Space" {
                key_event(if down { KeyEvent::Down(CallKey::CtrlSpace) } else { KeyEvent::Up(CallKey::CtrlSpace) });
            } else if down {
                dispatch_pressed(handle.clone(), hk, "hotkey");
            }
        }) {
            tracing::warn!("Failed to register handler for hotkey '{hk}': {e}");
        } else {
            tracing::info!("Registered global hotkey handler: {hk}");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's press that cancelled "play host" arrived again 0.44 s later as a call: that one is ignored.
    #[test]
    fn a_press_that_cancels_does_not_also_call() {
        assert!(!ignore_call_after_cancel(None), "no cancel yet: call");
        assert!(ignore_call_after_cancel(Some(440)), "the double-counted press from the log");
        assert!(ignore_call_after_cancel(Some(CALL_AFTER_CANCEL_MS - 1)));
        assert!(!ignore_call_after_cancel(Some(CALL_AFTER_CANCEL_MS)), "a deliberate second press calls");
        assert!(!ignore_call_after_cancel(Some(2_700)), "the owner's separate press 2.7 s later calls");
    }

    #[test]
    fn a_cancel_right_after_its_own_call_with_no_speech_is_the_same_press() {
        assert!(ignore_cancel_after_call(Some(440), false), "0.44 s, log 2026-12-17");
        assert!(ignore_cancel_after_call(Some(CANCEL_AFTER_CALL_MS - 1), false));
        assert!(!ignore_cancel_after_call(Some(CANCEL_AFTER_CALL_MS), false), "boundary");
        assert!(!ignore_cancel_after_call(Some(440), true), "speech heard: a real cancel");
        assert!(!ignore_cancel_after_call(None, false), "no call yet");
    }

    /// Plays `(wait before, event)` into the pump and returns what it made of them. `takes` = the presses start listening.
    fn played(script: &[(u64, KeyEvent)], takes: bool) -> Vec<KeyAct> {
        let (tx, rx) = std::sync::mpsc::channel();
        let script = script.to_vec();
        let player = std::thread::spawn(move || {
            for (wait, event) in script {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                tx.send(event).unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(1100));
        });
        let mut seen = Vec::new();
        pump_call_key(&rx, std::time::Duration::from_millis(250), std::time::Duration::from_millis(700), |act| {
            seen.push(act);
            takes || !matches!(act, KeyAct::Press(_))
        });
        player.join().unwrap();
        seen
    }
    use CallKey::{Copilot, CtrlSpace};
    use KeyEvent::{Down, Up};

    /// The owner's log 2026-12-20 10:42:06: after 8.9 s the key came up for 110 ms. It is one press.
    #[test]
    fn a_key_that_bounces_mid_sentence_is_one_press() {
        assert_eq!(
            played(&[(0, Down(Copilot)), (500, Up(Copilot)), (110, Down(Copilot)), (400, Up(Copilot))], true),
            [KeyAct::Press(Copilot), KeyAct::Release]
        );
        assert_eq!(
            played(&[(0, Down(Copilot)), (50, Up(Copilot)), (20, Down(Copilot)), (50, Up(Copilot)), (20, Down(Copilot)), (50, Up(Copilot))], true),
            [KeyAct::Press(Copilot), KeyAct::Release]
        );
    }

    #[test]
    fn a_real_release_and_a_new_press_are_two_presses() {
        assert_eq!(
            played(&[(0, Down(CtrlSpace)), (50, Up(CtrlSpace)), (600, Down(CtrlSpace)), (50, Up(CtrlSpace))], true),
            [KeyAct::Press(CtrlSpace), KeyAct::Release, KeyAct::Press(CtrlSpace), KeyAct::Release]
        );
        // the other key is never a bounce of this one, and the release is handled before the new press
        assert_eq!(
            played(&[(0, Down(CtrlSpace)), (50, Up(CtrlSpace)), (20, Down(Copilot)), (50, Up(Copilot))], true),
            [KeyAct::Press(CtrlSpace), KeyAct::Release, KeyAct::Press(Copilot), KeyAct::Release]
        );
    }

    #[test]
    fn a_key_kept_down_after_a_press_that_did_not_call_is_talking() {
        assert_eq!(
            played(&[(0, Down(Copilot)), (1000, Up(Copilot))], false),
            [KeyAct::Press(Copilot), KeyAct::StillHeld(Copilot), KeyAct::Release]
        );
        assert_eq!(played(&[(0, Down(Copilot)), (100, Up(Copilot))], false), [KeyAct::Press(Copilot), KeyAct::Release]);
        // a press that does listen is simply held, however long
        assert_eq!(played(&[(0, Down(Copilot)), (1000, Up(Copilot))], true), [KeyAct::Press(Copilot), KeyAct::Release]);
        assert_eq!(played(&[(0, KeyEvent::Lost), (0, Down(Copilot))], true), [KeyAct::Lost, KeyAct::Press(Copilot)]);
    }

    #[test]
    fn the_settle_time_outlasts_the_bounce_in_the_log_and_stays_unnoticeable() {
        assert!(RELEASE_SETTLE.as_millis() >= 150 && RELEASE_SETTLE.as_millis() <= 250);
        assert!(HELD_ANYWAY.as_millis() > HELD_AFTER_MS);
    }

    #[test]
    fn a_short_press_is_a_tap_and_a_long_one_is_a_hold() {
        assert!(!was_held(0));
        assert!(!was_held(HELD_AFTER_MS - 1));
        assert!(was_held(HELD_AFTER_MS));
        assert!(was_held(30_000));
    }

    #[test]
    fn ctrl_space_decision_matrix_all_16_states() {
        for capturing in [false, true] {
            for speaking in [false, true] {
                for has_request in [false, true] {
                    for ghost in [false, true] {
                        let state = AgentState {
                            capturing,
                            speaking,
                            has_request,
                            ghost,
                        };
                        let press = decide("CommandOrControl+Space", state);
                        if !capturing && !has_request && !ghost {
                            // idle, or only speaking: a press calls (over speech it cuts in and listens)
                            assert_eq!(press, Press::Call);
                        } else {
                            assert_eq!(press, Press::Cancel { abort_ghost: ghost });
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn settings_and_kill_stage_hotkeys_for_all_16_states() {
        for capturing in [false, true] {
            for speaking in [false, true] {
                for has_request in [false, true] {
                    for ghost in [false, true] {
                        let state = AgentState {
                            capturing,
                            speaking,
                            has_request,
                            ghost,
                        };
                        assert_eq!(
                            decide("CommandOrControl+Shift+S", state),
                            Press::OpenSettings
                        );
                        assert_eq!(
                            decide("CommandOrControl+Alt+X", state),
                            Press::KillStage
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_hotkey_behaves_like_ctrl_space() {
        for capturing in [false, true] {
            for speaking in [false, true] {
                for has_request in [false, true] {
                    for ghost in [false, true] {
                        let state = AgentState {
                            capturing,
                            speaking,
                            has_request,
                            ghost,
                        };
                        let unknown_decision = decide("CommandOrControl+Shift+Alt+Z", state);
                        let ctrl_space_decision = decide("CommandOrControl+Space", state);
                        assert_eq!(unknown_decision, ctrl_space_decision);
                    }
                }
            }
        }
    }

    #[test]
    fn hotkeys_entries_parse_and_are_distinct() {
        let mut parsed = Vec::new();
        for &hk in HOTKEYS {
            let sc = str::parse::<Shortcut>(hk)
                .unwrap_or_else(|e| panic!("failed to parse hotkey '{hk}': {e}"));
            parsed.push(sc);
        }

        assert_eq!(parsed.len(), HOTKEYS.len());
        for i in 0..parsed.len() {
            for j in (i + 1)..parsed.len() {
                assert_ne!(parsed[i], parsed[j], "{} and {} must be different chords", HOTKEYS[i], HOTKEYS[j]);
                assert_ne!(HOTKEYS[i], HOTKEYS[j]);
            }
        }
    }

    #[test]
    fn hotkeys_has_exactly_the_documented_entries() {
        assert_eq!(
            HOTKEYS,
            &[
                "CommandOrControl+Space",
                "CommandOrControl+Shift+S",
                "CommandOrControl+Alt+X",
                "CommandOrControl+Alt+Down",
                "CommandOrControl+Alt+Up",
            ]
        );
    }

    #[test]
    fn depth_chords_move_the_sidebar_without_touching_the_agent() {
        let idle = AgentState { capturing: false, speaking: false, has_request: false, ghost: false };
        let busy = AgentState { capturing: true, speaking: true, has_request: true, ghost: true };
        for st in [idle, busy] {
            assert_eq!(decide("CommandOrControl+Alt+Down", st), Press::SidebarDepth { back: true });
            assert_eq!(decide("CommandOrControl+Alt+Up", st), Press::SidebarDepth { back: false });
        }
    }

    #[test]
    fn copilot_key_action_handles_tap_hold_repeat_and_disable() {
        // Non-F23 keys and Ctrl/Alt combos always pass through.
        assert_eq!(copilot_key_action(true, true, 0x20, false, false), CopilotHookDecision::PassThrough);
        assert_eq!(copilot_key_action(true, true, VK_F23_CODE, true, false), CopilotHookDecision::PassThrough);
        // Disabled passes through on press; active hold still releases cleanly.
        assert_eq!(copilot_key_action(false, true, VK_F23_CODE, false, false), CopilotHookDecision::PassThrough);
        assert_eq!(copilot_key_action(false, false, VK_F23_CODE, false, true), CopilotHookDecision::SwallowRelease);
        // Enabled: press -> SwallowPress, repeat -> SwallowIgnore, release -> SwallowRelease.
        assert_eq!(copilot_key_action(true, true, VK_F23_CODE, false, false), CopilotHookDecision::SwallowPress);
        assert_eq!(copilot_key_action(true, true, VK_F23_CODE, false, true), CopilotHookDecision::SwallowIgnore);
        assert_eq!(copilot_key_action(true, false, VK_F23_CODE, false, true), CopilotHookDecision::SwallowRelease);
        assert_eq!(copilot_key_action(true, false, VK_F23_CODE, false, false), CopilotHookDecision::PassThrough);
    }

    #[test]
    fn only_a_key_down_long_after_the_last_one_ends_a_lost_hold() {
        let ms = |n| Some(std::time::Duration::from_millis(n));
        assert!(!hold_is_stale(true, true, ms(30)), "auto-repeat");
        assert!(!hold_is_stale(true, true, ms(1000)), "the longest repeat delay");
        assert!(hold_is_stale(true, true, ms(1600)), "its release was lost");
        assert!(!hold_is_stale(true, false, ms(60_000)), "a release after a long hold is a normal release");
        assert!(!hold_is_stale(false, true, ms(60_000)), "an ordinary new press");
        assert!(!hold_is_stale(true, true, None));
    }

    /// The hook itself is compiled only for the owner's laptop: pin that it uses the rule.
    #[test]
    fn the_hook_drops_a_lost_hold_before_deciding() {
        let src = include_str!("hotkey.rs");
        let hook = &src[src.find("unsafe extern \"system\" fn ll_keyboard_proc").unwrap()..src.find("pub fn init() {").unwrap()];
        let stale = hook.find("if hold_is_stale(held, is_down, since) {").expect("checked");
        assert!(stale < hook.find("match copilot_key_action(").unwrap(), "before the decision");
        assert!(hook.contains("key_event(KeyEvent::Lost)"));
    }

    #[test]
    fn a_taken_copilot_press_is_always_released() {
        // Ctrl or Alt pressed during the hold must not swallow the end of it, or the key sticks.
        assert_eq!(copilot_key_action(true, false, VK_F23_CODE, true, true), CopilotHookDecision::SwallowRelease);
        assert_eq!(copilot_key_action(false, false, VK_F23_CODE, true, true), CopilotHookDecision::SwallowRelease);
        // and its auto-repeats stay ours
        assert_eq!(copilot_key_action(true, true, VK_F23_CODE, true, true), CopilotHookDecision::SwallowIgnore);
        // a press that was never taken is left to Windows, both ways
        assert_eq!(copilot_key_action(true, true, VK_F23_CODE, true, false), CopilotHookDecision::PassThrough);
        assert_eq!(copilot_key_action(true, false, VK_F23_CODE, true, false), CopilotHookDecision::PassThrough);
        assert_eq!(copilot_key_action(true, false, 0x20, false, true), CopilotHookDecision::PassThrough, "other keys");
    }
}
