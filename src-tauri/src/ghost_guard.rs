//! Ghost guard: while NEXUS is acting on screen, Esc pressed twice within a second stops everything, and (only when
//! the owner turns `ghostTakeover` on) the owner's own hand on the mouse stops the action.
//!
//! How it tells the owner's input from NEXUS's: every event NEXUS injects carries a tag in `dwExtraInfo`
//! (`NEXUS_INPUT_TAG` for our own SendInput, enigo's marker `100`, the Copilot hook's "NXCP"). Anything else, including
//! input injected by other programs, is the owner's. That is exact, so it does not depend on timing the way the
//! takeover detector deleted on 2026-09-27 did (it compared polled cursor positions against where the glide was
//! expected to be, and misfired twice live).
//!
//! The low-level hooks are installed only while an action runs (`arm`/`disarm`, counted), never swallow an event
//! (every event goes on to `CallNextHookEx`, so Esc still reaches the app the owner is in) and do almost no work in
//! the hook procedure: the decision is a few comparisons; stopping happens on a worker thread.
//!
//! Adapted from freefall (`walidboulanouar/freefall` at `30085234f8fe4fee8a42e2bc31a25843f294ed7a`,
//! `clients/core/src/safety.rs` `KillSwitch`/`InputArbiter` and `clients/windows/src/hooks.rs`, MIT, Copyright (c)
//! 2026 Freefall contributors; see THIRD_PARTY_NOTICES.md). Modified by NEXUS:
//! - Esc twice works from any window. freefall's Windows bar only saw Esc while its own window had focus.
//! - A held Esc's auto-repeat is not a second press (the idea is from DeskDive, `lymvista/DeskDive`
//!   `src/desktop/win32/input.rs`, MIT).
//! - Takeover is opt-in and needs the hand to move 16 px from where NEXUS last put the cursor (openskydive's
//!   threshold); freefall interrupted on any 3 untagged moves within 250 ms, which a resting hand's jitter can do.
//!   Keyboard typing never takes over.
//! - On stop, modifier keys and mouse buttons that are down but were not pressed by the owner are released, so a
//!   stopped chord never leaves Ctrl or Shift stuck.
//! - The hooks are only installed while acting.

/// The tag NEXUS's own `SendInput` calls put in `dwExtraInfo` ("NXGA").
pub(crate) const NEXUS_INPUT_TAG: usize = 0x4E58_4741;
/// enigo 0.5's default `dwExtraInfo` (`enigo::EVENT_MARKER`): the mouse glide and typing go through enigo.
const ENIGO_TAG: usize = 100;
/// The Copilot-key hook's Start-menu suppressor (`hotkey.rs` `NEXUS_MASK_EXTRA`).
const COPILOT_TAG: usize = 0x4E58_4350;

/// Is an event with this `dwExtraInfo` one NEXUS injected?
pub(crate) fn is_ours(tag: usize) -> bool {
    matches!(tag, NEXUS_INPUT_TAG | ENIGO_TAG | COPILOT_TAG)
}

pub(crate) const VK_ESCAPE: u32 = 0x1B;
/// Two Esc presses this close together stop everything.
pub(crate) const ESC_TWICE_MS: u64 = 1000;
/// The owner's hand must move the cursor this far (from where NEXUS last put it) to take over.
pub(crate) const TAKEOVER_PX: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    KeyDown { vk: u32 },
    KeyUp { vk: u32 },
    MouseMove { x: i32, y: i32 },
    /// `button`: 1 left, 2 right, 4 middle, 8 extra.
    MouseDown { button: u8 },
    MouseUp { button: u8 },
    Wheel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Ignore,
    /// The owner took over: stop the action (not the voice, not the session).
    TakeOver,
    /// Esc twice: stop everything.
    KillAll,
}

/// freefall's kill switch: true on the second Esc within the window.
#[derive(Debug, Default)]
struct KillSwitch {
    last_escape: Option<u64>,
}

impl KillSwitch {
    fn on_escape(&mut self, t_ms: u64) -> bool {
        if let Some(last) = self.last_escape {
            if t_ms >= last && t_ms - last <= ESC_TWICE_MS {
                self.last_escape = None;
                return true;
            }
        }
        self.last_escape = Some(t_ms);
        false
    }
}

/// Pure decision core, fed every hook event while armed.
#[derive(Debug, Default)]
pub(crate) struct Arbiter {
    kill: KillSwitch,
    takeover: bool,
    esc_held: bool,
    /// Where the owner's hand was first seen since NEXUS last moved the cursor.
    anchor: Option<(i32, i32)>,
    /// One takeover per arming.
    taken: bool,
    /// Keys and buttons the owner is physically holding (seen down, untagged; or down when arming).
    physical_keys: Vec<u32>,
    physical_buttons: u8,
}

impl Arbiter {
    pub(crate) fn new(takeover: bool, held_keys: Vec<u32>, held_buttons: u8) -> Self {
        Self { takeover, physical_keys: held_keys, physical_buttons: held_buttons, ..Self::default() }
    }

    pub(crate) fn observe(&mut self, e: Event, tag: usize, t_ms: u64) -> Decision {
        if is_ours(tag) {
            // NEXUS moved the cursor: the owner's next movement is measured from wherever it lands.
            if matches!(e, Event::MouseMove { .. }) {
                self.anchor = None;
            }
            return Decision::Ignore;
        }
        match e {
            Event::KeyDown { vk } => {
                if !self.physical_keys.contains(&vk) {
                    self.physical_keys.push(vk);
                }
                if vk != VK_ESCAPE {
                    return Decision::Ignore;
                }
                if std::mem::replace(&mut self.esc_held, true) {
                    return Decision::Ignore; // auto-repeat of a held Esc
                }
                if self.kill.on_escape(t_ms) {
                    Decision::KillAll
                } else {
                    Decision::Ignore
                }
            }
            Event::KeyUp { vk } => {
                self.physical_keys.retain(|k| *k != vk);
                if vk == VK_ESCAPE {
                    self.esc_held = false;
                }
                Decision::Ignore
            }
            Event::MouseUp { button } => {
                self.physical_buttons &= !button;
                Decision::Ignore
            }
            Event::MouseDown { button } => {
                self.physical_buttons |= button;
                self.take_over()
            }
            Event::Wheel => self.take_over(),
            Event::MouseMove { x, y } => {
                if !self.takeover || self.taken {
                    return Decision::Ignore;
                }
                match self.anchor {
                    None => {
                        self.anchor = Some((x, y));
                        Decision::Ignore
                    }
                    Some((ax, ay)) => {
                        let (dx, dy) = ((x - ax) as i64, (y - ay) as i64);
                        if dx * dx + dy * dy > (TAKEOVER_PX as i64).pow(2) {
                            self.take_over()
                        } else {
                            Decision::Ignore
                        }
                    }
                }
            }
        }
    }

    fn take_over(&mut self) -> Decision {
        if !self.takeover || self.taken {
            return Decision::Ignore;
        }
        self.taken = true;
        Decision::TakeOver
    }

    /// Is the owner physically holding this key?
    pub(crate) fn owner_holds_key(&self, vk: u32) -> bool {
        self.physical_keys.contains(&vk)
    }

    /// Is the owner physically holding this mouse button (1 left, 2 right, 4 middle)?
    pub(crate) fn owner_holds_button(&self, button: u8) -> bool {
        self.physical_buttons & button != 0
    }
}

/// Modifier keys a stopped chord could leave down: L/R Shift, Ctrl, Alt, and both Windows keys.
pub(crate) const MODIFIERS: [u32; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

/// Which of `down` (keys Windows reports down) to release: those the owner is not holding. Pure.
pub(crate) fn keys_to_release(arbiter: &Arbiter, down: &[u32]) -> Vec<u32> {
    down.iter().copied().filter(|vk| !arbiter.owner_holds_key(*vk)).collect()
}

/// Has a stop (Esc twice or a takeover) been seen since this arming? Click paths pass this as `should_stop`.
pub(crate) fn stop_requested() -> bool {
    imp::stop_requested()
}

/// Install the hooks (first caller) for the duration of an action.
pub(crate) fn arm() {
    imp::arm()
}

/// Remove the hooks (last caller).
pub(crate) fn disarm() {
    imp::disarm()
}

/// Arms the guard for its lifetime. For one-shot actions outside a Ghost drill (drills arm through
/// `ghost::drill_begin`).
pub(crate) struct Armed;

impl Armed {
    pub(crate) fn new() -> Self {
        arm();
        Self
    }
}

impl Drop for Armed {
    fn drop(&mut self) {
        disarm();
    }
}

/// Startup: where to read `ghostTakeover`, and what "stop everything" does.
pub(crate) fn init(app_data_dir: std::path::PathBuf, on_kill: Box<dyn Fn() + Send + Sync>) {
    imp::init(app_data_dir, on_kill)
}

#[cfg(windows)]
mod imp {
    use super::{Arbiter, Decision, Event, MODIFIERS, NEXUS_INPUT_TAG};
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::{mpsc, OnceLock};
    use std::time::Instant;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTUP,
        MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    static ARMED: AtomicU32 = AtomicU32::new(0);
    /// Bumped on every arming from zero, so a hook thread from an older arming exits instead of lingering.
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    static STOP: AtomicBool = AtomicBool::new(false);
    /// The running hook thread: (generation, thread id).
    static HOOK_THREAD: parking_lot::Mutex<Option<(u64, u32)>> = parking_lot::Mutex::new(None);
    static ARBITER: parking_lot::Mutex<Option<Arbiter>> = parking_lot::Mutex::new(None);
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    static DECISIONS: OnceLock<mpsc::Sender<(Decision, Instant)>> = OnceLock::new();
    static DATA_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
    static ON_KILL: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    pub(super) fn stop_requested() -> bool {
        STOP.load(Ordering::Relaxed)
    }

    pub(super) fn init(app_data_dir: std::path::PathBuf, on_kill: Box<dyn Fn() + Send + Sync>) {
        let _ = DATA_DIR.set(app_data_dir);
        let _ = ON_KILL.set(on_kill);
        let (tx, rx) = mpsc::channel::<(Decision, Instant)>();
        if DECISIONS.set(tx).is_err() {
            return;
        }
        let _ = std::thread::Builder::new().name("ghost-guard-stop".into()).spawn(move || {
            while let Ok((decision, seen)) = rx.recv() {
                act(decision, seen);
            }
        });
    }

    fn act(decision: Decision, seen: Instant) {
        // A decision that arrives after the action already ended must not leave a stop behind for the next one.
        if ARMED.load(Ordering::SeqCst) == 0 {
            return;
        }
        STOP.store(true, Ordering::Relaxed);
        crate::ghost::request_stop();
        let released = release_stuck_input();
        match decision {
            Decision::KillAll => {
                if let Some(kill) = ON_KILL.get() {
                    kill();
                }
                tracing::warn!("ghost-guard: Esc pressed twice, everything stopped");
            }
            Decision::TakeOver => tracing::warn!("ghost-guard: the owner moved the mouse, the action stopped"),
            Decision::Ignore => return,
        }
        crate::ghost_timing::log(
            if decision == Decision::KillAll { "esc_twice_stop" } else { "takeover_stop" },
            serde_json::json!({ "stop_ms": crate::ghost_timing::ms_since(seen), "released": released }),
        );
    }

    fn now_ms() -> u64 {
        EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
    }

    fn key_down(vk: u32) -> bool {
        (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
    }

    pub(super) fn arm() {
        if ARMED.fetch_add(1, Ordering::SeqCst) != 0 {
            return;
        }
        STOP.store(false, Ordering::Relaxed);
        let takeover = DATA_DIR.get().is_some_and(|d| crate::memcore::flag(d, "ghostTakeover", false));
        // Whatever is already down now was pressed before NEXUS acted: it is the owner's.
        let held_keys = MODIFIERS.iter().copied().filter(|vk| key_down(*vk)).collect();
        let held_buttons = [(0x01u32, 1u8), (0x02, 2), (0x04, 4)]
            .iter()
            .filter(|(vk, _)| key_down(*vk))
            .fold(0u8, |acc, (_, b)| acc | b);
        *ARBITER.lock() = Some(Arbiter::new(takeover, held_keys, held_buttons));
        if cfg!(test) {
            return; // unit tests that run drills must never install system-wide hooks
        }
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let spawned = std::thread::Builder::new().name("ghost-guard-hooks".into()).spawn(move || hook_thread(generation));
        if let Err(e) = spawned {
            tracing::warn!("ghost-guard: could not start the hook thread ({e}); Esc twice is unavailable");
        }
    }

    pub(super) fn disarm() {
        let prev = ARMED.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| Some(v.saturating_sub(1)));
        if !matches!(prev, Ok(1)) {
            return;
        }
        if let Some((_, tid)) = HOOK_THREAD.lock().take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn hook_thread(generation: u64) {
        unsafe {
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0);
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0);
            {
                // Register, unless this arming already ended (or a newer one began) while we were starting.
                let mut slot = HOOK_THREAD.lock();
                let current = GENERATION.load(Ordering::SeqCst) == generation && ARMED.load(Ordering::SeqCst) > 0;
                if current {
                    *slot = Some((generation, GetCurrentThreadId()));
                }
                drop(slot);
                if !current {
                    if let Ok(h) = keyboard {
                        let _ = UnhookWindowsHookEx(h);
                    }
                    if let Ok(h) = mouse {
                        let _ = UnhookWindowsHookEx(h);
                    }
                    return;
                }
            }
            if keyboard.is_err() {
                tracing::warn!("ghost-guard: keyboard hook failed; Esc twice is unavailable for this action");
            }
            if mouse.is_err() {
                tracing::warn!("ghost-guard: mouse hook failed; takeover is unavailable for this action");
            }
            let mut msg = MSG::default();
            loop {
                // 0 is WM_QUIT, -1 an error: both end the loop (treating -1 as a message spins forever).
                let got = GetMessageW(&mut msg, None, 0, 0).0;
                if got == 0 || got == -1 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if let Ok(h) = keyboard {
                let _ = UnhookWindowsHookEx(h);
            }
            if let Ok(h) = mouse {
                let _ = UnhookWindowsHookEx(h);
            }
        }
    }

    fn feed(event: Event, tag: usize) {
        let decision = match ARBITER.lock().as_mut() {
            Some(a) => a.observe(event, tag, now_ms()),
            None => return,
        };
        if decision != Decision::Ignore {
            if let Some(tx) = DECISIONS.get() {
                let _ = tx.send((decision, Instant::now()));
            }
        }
    }

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam.0 != 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let event = match wparam.0 as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => Some(Event::KeyDown { vk: kb.vkCode }),
                WM_KEYUP | WM_SYSKEYUP => Some(Event::KeyUp { vk: kb.vkCode }),
                _ => None,
            };
            if let Some(e) = event {
                feed(e, kb.dwExtraInfo);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam.0 != 0 {
            let m = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let event = match wparam.0 as u32 {
                WM_MOUSEMOVE => Some(Event::MouseMove { x: m.pt.x, y: m.pt.y }),
                WM_LBUTTONDOWN => Some(Event::MouseDown { button: 1 }),
                WM_RBUTTONDOWN => Some(Event::MouseDown { button: 2 }),
                WM_MBUTTONDOWN => Some(Event::MouseDown { button: 4 }),
                WM_XBUTTONDOWN => Some(Event::MouseDown { button: 8 }),
                WM_LBUTTONUP => Some(Event::MouseUp { button: 1 }),
                WM_RBUTTONUP => Some(Event::MouseUp { button: 2 }),
                WM_MBUTTONUP => Some(Event::MouseUp { button: 4 }),
                WM_XBUTTONUP => Some(Event::MouseUp { button: 8 }),
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(Event::Wheel),
                _ => None,
            };
            if let Some(e) = event {
                feed(e, m.dwExtraInfo);
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    /// Release modifiers and mouse buttons Windows reports down that the owner is not holding. Returns how many.
    fn release_stuck_input() -> usize {
        let (keys, buttons) = {
            let guard = ARBITER.lock();
            let Some(a) = guard.as_ref() else { return 0 };
            let down: Vec<u32> = MODIFIERS.iter().copied().filter(|vk| key_down(*vk)).collect();
            let buttons: Vec<(u32, MOUSE_EVENT_FLAGS)> =
                [(0x01u32, 1u8, MOUSEEVENTF_LEFTUP), (0x02, 2, MOUSEEVENTF_RIGHTUP), (0x04, 4, MOUSEEVENTF_MIDDLEUP)]
                    .iter()
                    .filter(|(vk, bit, _)| key_down(*vk) && !a.owner_holds_button(*bit))
                    .map(|(vk, _, up)| (*vk, *up))
                    .collect();
            (super::keys_to_release(a, &down), buttons)
        };
        let mut inputs: Vec<INPUT> = keys
            .iter()
            .map(|vk| {
                // Right Ctrl/Alt and both Windows keys are extended keys.
                let extended = matches!(vk, 0xA3 | 0xA5 | 0x5B | 0x5C);
                let flags = KEYEVENTF_KEYUP.0 | if extended { KEYEVENTF_EXTENDEDKEY.0 } else { 0 };
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(*vk as u16),
                            wScan: 0,
                            dwFlags: KEYBD_EVENT_FLAGS(flags),
                            time: 0,
                            dwExtraInfo: NEXUS_INPUT_TAG,
                        },
                    },
                }
            })
            .collect();
        inputs.extend(buttons.iter().map(|(_, up)| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: *up, time: 0, dwExtraInfo: NEXUS_INPUT_TAG },
            },
        }));
        if inputs.is_empty() {
            return 0;
        }
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        tracing::info!("ghost-guard: released {sent} stuck key(s)/button(s)");
        sent as usize
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn stop_requested() -> bool {
        false
    }
    pub(super) fn arm() {}
    pub(super) fn disarm() {}
    pub(super) fn init(_: std::path::PathBuf, _: Box<dyn Fn() + Send + Sync>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esc_down() -> Event {
        Event::KeyDown { vk: VK_ESCAPE }
    }
    fn esc_up() -> Event {
        Event::KeyUp { vk: VK_ESCAPE }
    }

    #[test]
    fn esc_twice_within_a_second_stops_everything() {
        let mut a = Arbiter::new(false, vec![], 0);
        assert_eq!(a.observe(esc_down(), 0, 0), Decision::Ignore);
        a.observe(esc_up(), 0, 50);
        assert_eq!(a.observe(esc_down(), 0, 1500), Decision::Ignore, "too slow: counts as a first press");
        a.observe(esc_up(), 0, 1550);
        assert_eq!(a.observe(esc_down(), 0, 2300), Decision::KillAll);
    }

    #[test]
    fn a_held_esc_repeating_is_not_a_second_press() {
        let mut a = Arbiter::new(false, vec![], 0);
        assert_eq!(a.observe(esc_down(), 0, 0), Decision::Ignore);
        for t in [500, 530, 560, 590] {
            assert_eq!(a.observe(esc_down(), 0, t), Decision::Ignore, "auto-repeat at {t} ms");
        }
        a.observe(esc_up(), 0, 600);
        assert_eq!(a.observe(esc_down(), 0, 900), Decision::KillAll, "a real second press");
    }

    #[test]
    fn nexus_own_input_never_counts() {
        let mut a = Arbiter::new(true, vec![], 0);
        for tag in [NEXUS_INPUT_TAG, ENIGO_TAG, COPILOT_TAG] {
            assert_eq!(a.observe(esc_down(), tag, 0), Decision::Ignore);
            assert_eq!(a.observe(esc_down(), tag, 10), Decision::Ignore);
            assert_eq!(a.observe(Event::MouseDown { button: 1 }, tag, 20), Decision::Ignore);
            assert_eq!(a.observe(Event::Wheel, tag, 30), Decision::Ignore);
        }
        assert!(!a.owner_holds_button(1), "NEXUS's click is not the owner's");
        // input injected by another program has another tag: it counts as the owner's (the safe side)
        assert_eq!(a.observe(Event::MouseDown { button: 1 }, 0x1234, 40), Decision::TakeOver);
    }

    #[test]
    fn takeover_is_off_unless_the_owner_turns_it_on() {
        let mut a = Arbiter::new(false, vec![], 0);
        assert_eq!(a.observe(Event::MouseMove { x: 0, y: 0 }, 0, 0), Decision::Ignore);
        assert_eq!(a.observe(Event::MouseMove { x: 500, y: 500 }, 0, 10), Decision::Ignore);
        assert_eq!(a.observe(Event::MouseDown { button: 1 }, 0, 20), Decision::Ignore);
        assert_eq!(a.observe(Event::Wheel, 0, 30), Decision::Ignore);
        // Esc twice still works with takeover off
        a.observe(esc_down(), 0, 40);
        a.observe(esc_up(), 0, 60);
        assert_eq!(a.observe(esc_down(), 0, 200), Decision::KillAll);
    }

    #[test]
    fn a_resting_hand_jittering_does_not_take_over() {
        let mut a = Arbiter::new(true, vec![], 0);
        let jitter = [(100, 100), (101, 100), (99, 101), (102, 99), (100, 102), (103, 101), (98, 98), (110, 105)];
        for (i, (x, y)) in jitter.into_iter().enumerate() {
            assert_eq!(a.observe(Event::MouseMove { x, y }, 0, i as u64 * 5), Decision::Ignore, "({x},{y})");
        }
    }

    #[test]
    fn the_owner_moving_away_takes_over_once() {
        let mut a = Arbiter::new(true, vec![], 0);
        a.observe(Event::MouseMove { x: 100, y: 100 }, 0, 0);
        assert_eq!(a.observe(Event::MouseMove { x: 112, y: 112 }, 0, 10), Decision::TakeOver, "17 px away");
        assert_eq!(a.observe(Event::MouseMove { x: 200, y: 200 }, 0, 20), Decision::Ignore, "only once");
        assert_eq!(a.observe(Event::MouseDown { button: 1 }, 0, 30), Decision::Ignore, "only once");
    }

    /// The deleted detector's failure: NEXUS's own glide moved the cursor far from where the owner's hand was last
    /// seen, and the hand's next tiny movement read as a big jump. Our moves re-anchor, so it does not.
    #[test]
    fn a_nexus_glide_between_two_hand_twitches_is_not_a_takeover() {
        let mut a = Arbiter::new(true, vec![], 0);
        a.observe(Event::MouseMove { x: 100, y: 100 }, 0, 0); // hand rests here
        for (i, x) in (110..=900).step_by(40).enumerate() {
            assert_eq!(a.observe(Event::MouseMove { x, y: 600 }, ENIGO_TAG, 10 + i as u64), Decision::Ignore);
        }
        // the hand twitches 2 px: reported at the cursor's NEW position
        assert_eq!(a.observe(Event::MouseMove { x: 902, y: 601 }, 0, 500), Decision::Ignore);
        assert_eq!(a.observe(Event::MouseMove { x: 905, y: 603 }, 0, 510), Decision::Ignore);
        // a real move from there still takes over
        assert_eq!(a.observe(Event::MouseMove { x: 940, y: 640 }, 0, 520), Decision::TakeOver);
    }

    #[test]
    fn a_click_or_scroll_by_the_owner_takes_over() {
        let mut a = Arbiter::new(true, vec![], 0);
        assert_eq!(a.observe(Event::MouseDown { button: 2 }, 0, 0), Decision::TakeOver);
        let mut b = Arbiter::new(true, vec![], 0);
        assert_eq!(b.observe(Event::Wheel, 0, 0), Decision::TakeOver);
    }

    #[test]
    fn typing_never_takes_over() {
        let mut a = Arbiter::new(true, vec![], 0);
        for vk in [0x41, 0x42, 0x0D, 0x20, 0xA0] {
            assert_eq!(a.observe(Event::KeyDown { vk }, 0, 0), Decision::Ignore);
            assert_eq!(a.observe(Event::KeyUp { vk }, 0, 1), Decision::Ignore);
        }
    }

    #[test]
    fn only_keys_nexus_left_down_are_released() {
        // the owner held Shift before NEXUS acted, and presses Ctrl during it; NEXUS's chord left Alt down
        let mut a = Arbiter::new(false, vec![0xA0], 0);
        a.observe(Event::KeyDown { vk: 0xA2 }, 0, 0);
        a.observe(Event::KeyDown { vk: 0xA4 }, NEXUS_INPUT_TAG, 1);
        assert_eq!(keys_to_release(&a, &[0xA0, 0xA2, 0xA4]), vec![0xA4]);
        a.observe(Event::KeyUp { vk: 0xA2 }, 0, 2);
        assert_eq!(keys_to_release(&a, &[0xA2]), vec![0xA2], "after the owner let go, a stuck Ctrl is ours");
    }

    #[test]
    fn mouse_buttons_follow_the_owners_hand() {
        let mut a = Arbiter::new(false, vec![], 2);
        assert!(a.owner_holds_button(2), "held when arming");
        a.observe(Event::MouseDown { button: 1 }, 0, 0);
        assert!(a.owner_holds_button(1));
        a.observe(Event::MouseUp { button: 1 }, 0, 1);
        assert!(!a.owner_holds_button(1));
    }
}
