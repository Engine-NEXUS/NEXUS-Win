//! Graceful "close everything" step of the voice shutdown ("Nexus, shut down my laptop").
//!
//! Every ordinary top-level window gets `WM_CLOSE` (what the X button sends), never a kill. An app with
//! unsaved work answers with its own "save?" prompt and keeps its window: that window is still there
//! after the wait, so the shutdown is stopped and announced instead of throwing the work away.
//!
//! The decision logic is pure and tested against a fake window list (`CloseEnv`); only `RealEnv`
//! touches Win32.

/// One top-level window as the closer sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Win {
    pub hwnd: isize,
    /// Lower-case executable file name ("notepad.exe"); empty = unreadable (protected / elevated).
    pub exe: String,
    pub class: String,
    pub title: String,
}

/// Never closed: the shell, system UI, security and logon processes, and NEXUS itself.
const NEVER_CLOSE_EXES: &[&str] = &[
    "nexus.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "logonui.exe",
    "winlogon.exe",
    "csrss.exe",
    "dwm.exe",
    "securityhealthsystray.exe",
    "sihost.exe",
    "ctfmon.exe",
];

/// Shell window classes (desktop, taskbar, tray overflow): never closed whatever process owns them.
const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
];

/// Is this window one the shutdown may ask to close?
pub fn closable(w: &Win) -> bool {
    if w.exe.is_empty() || w.title.trim().is_empty() {
        return false;
    }
    if NEVER_CLOSE_EXES.contains(&w.exe.as_str()) || SHELL_CLASSES.contains(&w.class.as_str()) {
        return false;
    }
    // explorer.exe owns the desktop and taskbar too: only real folder windows may be closed.
    if w.exe == "explorer.exe" && w.class != "CabinetWClass" {
        return false;
    }
    true
}

/// "notepad.exe" -> "Notepad".
pub fn friendly(exe: &str) -> String {
    let stem = exe.trim_end_matches(".exe");
    match stem {
        "windowsterminal" => return "Windows Terminal".to_string(),
        "winword" => return "Word".to_string(),
        "powerpnt" => return "PowerPoint".to_string(),
        "code" => return "VS Code".to_string(),
        "cmd" | "powershell" | "pwsh" | "conhost" | "openconsole" => return "A terminal".to_string(),
        _ => {}
    }
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Everything that was asked to close has closed.
    AllClosed { closed: usize },
    /// Some windows are still open after the wait (usually a "save your work?" prompt).
    Refused { closed: usize, still_open: Vec<String> },
}

pub trait CloseEnv {
    fn list(&self) -> Vec<Win>;
    fn close(&self, w: &Win);
    fn sleep_ms(&self, ms: u64);
}

const POLL_MS: u64 = 250;

/// Ask every closable window to close, then wait up to `wait_ms` for them to go.
pub fn close_all(env: &dyn CloseEnv, wait_ms: u64) -> Outcome {
    let targets: Vec<Win> = env.list().into_iter().filter(closable).collect();
    for w in &targets {
        env.close(w);
    }
    let mut waited = 0u64;
    loop {
        env.sleep_ms(POLL_MS);
        waited += POLL_MS;
        let now = env.list();
        let remaining: Vec<&Win> = targets.iter().filter(|t| now.iter().any(|n| n.hwnd == t.hwnd)).collect();
        if remaining.is_empty() {
            return Outcome::AllClosed { closed: targets.len() };
        }
        if waited >= wait_ms {
            let mut names: Vec<String> = vec![];
            for r in &remaining {
                let f = friendly(&r.exe);
                if !names.contains(&f) {
                    names.push(f);
                }
            }
            return Outcome::Refused { closed: targets.len() - remaining.len(), still_open: names };
        }
    }
}

/// How the steps from "close the apps" to the call to Windows ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// Windows accepted the call. That is not yet a laptop that is off.
    Called,
    /// These apps kept a window open, so nothing was called.
    StillOpen(Vec<String>),
    Cancelled,
    Failed(String),
}

/// Close the apps, give "cancel" a last chance, call Windows. `live` = nobody cancelled; `call` = the shutdown itself.
/// Blocking.
pub fn close_and_call(env: &dyn CloseEnv, wait_ms: u64, last_chance_ms: u64, live: &dyn Fn() -> bool, call: &dyn Fn() -> Result<(), String>) -> Ended {
    match close_all(env, wait_ms) {
        Outcome::Refused { closed, still_open } => {
            println!("[POWER] shutdown stopped: {closed} closed, still open: {still_open:?}");
            return Ended::StillOpen(still_open);
        }
        Outcome::AllClosed { closed } => println!("[POWER] closed {closed} windows"),
    }
    let mut waited = 0;
    while waited < last_chance_ms {
        env.sleep_ms(POLL_MS);
        waited += POLL_MS;
        if !live() {
            return Ended::Cancelled;
        }
    }
    match call() {
        Ok(()) => Ended::Called,
        Err(e) => Ended::Failed(e),
    }
}

/// The same apps for "I left your laptop on: ...".
pub fn stayed_on_reason(still_open: &[String]) -> String {
    match still_open {
        [] => "something was still open".to_string(),
        [one] => format!("{one} was still open"),
        [first @ .., last] => format!("{} and {last} were still open", first.join(", ")),
    }
}

/// A terminal has nothing to save; it may ask because several tabs or a program are open in it.
fn is_terminal(name: &str) -> bool {
    matches!(name, "Windows Terminal" | "A terminal")
}

/// What NEXUS says when the shutdown was stopped because windows stayed open.
pub fn refusal_line(still_open: &[String]) -> String {
    if let Some(name) = still_open.iter().find(|n| is_terminal(n)).filter(|_| still_open.len() == 1) {
        return format!("{name} wouldn't close, sir. I've left it open and stopped the shutdown.");
    }
    match still_open {
        [] => "Something is still open, sir, so I've stopped the shutdown.".to_string(),
        [one] => format!("{one} is asking to save, sir. I've left it open and stopped the shutdown."),
        [a, b] => format!("{a} and {b} are asking to save, sir. I've left them open and stopped the shutdown."),
        [a, b, rest @ ..] => format!(
            "{a}, {b} and {} more are asking to save, sir. I've left them open and stopped the shutdown.",
            rest.len()
        ),
    }
}

// ─── Windows glue ────────────────────────────────────────────────────

pub struct RealEnv;

/// Elsewhere there are no windows to close.
#[cfg(not(target_os = "windows"))]
impl CloseEnv for RealEnv {
    fn list(&self) -> Vec<Win> {
        Vec::new()
    }
    fn close(&self, _w: &Win) {}
    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

#[cfg(target_os = "windows")]
impl CloseEnv for RealEnv {
    fn list(&self) -> Vec<Win> {
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId,
            IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
        };

        struct Item {
            hwnd: isize,
            pid: u32,
            class: String,
            title: String,
        }
        let mut items: Vec<Item> = vec![];

        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let items = &mut *(lparam.0 as *mut Vec<Item>);
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            // Dialogs and owned popups belong to another window (a "save?" prompt must not count as an app).
            if GetWindow(hwnd, GW_OWNER).0 != 0 {
                return BOOL(1);
            }
            if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 {
                return BOOL(1);
            }
            let mut tbuf = [0u16; 512];
            let n = GetWindowTextW(hwnd, &mut tbuf);
            if n <= 0 {
                return BOOL(1);
            }
            let mut cbuf = [0u16; 128];
            let cn = GetClassNameW(hwnd, &mut cbuf);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            items.push(Item {
                hwnd: hwnd.0,
                pid,
                class: if cn > 0 { String::from_utf16_lossy(&cbuf[..cn as usize]) } else { String::new() },
                title: String::from_utf16_lossy(&tbuf[..n as usize]),
            });
            BOOL(1)
        }

        // SAFETY: `items` outlives the synchronous EnumWindows call; the callback only pushes to it.
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut items as *mut Vec<Item> as isize));
        }

        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let pids: Vec<sysinfo::Pid> = items.iter().map(|i| sysinfo::Pid::from_u32(i.pid)).collect();
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&pids),
            true,
            ProcessRefreshKind::new().with_exe(UpdateKind::Always),
        );
        let own = std::process::id();
        items
            .into_iter()
            .map(|it| {
                let exe = if it.pid == own {
                    "nexus.exe".to_string()
                } else {
                    sys.process(sysinfo::Pid::from_u32(it.pid))
                        .and_then(|p| p.exe())
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                };
                Win { hwnd: it.hwnd, exe, class: it.class, title: it.title }
            })
            .collect()
    }

    fn close(&self, w: &Win) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        // SAFETY: posting a message to a window handle is always safe; a stale handle simply fails.
        unsafe {
            let _ = PostMessageW(HWND(w.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn win(h: isize, exe: &str, class: &str, title: &str) -> Win {
        Win { hwnd: h, exe: exe.into(), class: class.into(), title: title.into() }
    }

    /// Windows listed per poll; `close_after[i]` = the poll index at which window i disappears once asked.
    struct Fake {
        windows: Vec<Win>,
        /// hwnd -> number of polls after the close request until it is gone (None = never goes).
        goes_after: Vec<(isize, Option<u32>)>,
        asked: RefCell<Vec<isize>>,
        polls_since_ask: RefCell<u32>,
        slept: RefCell<u64>,
    }

    impl CloseEnv for Fake {
        fn list(&self) -> Vec<Win> {
            let asked = self.asked.borrow();
            let polls = *self.polls_since_ask.borrow();
            self.windows
                .iter()
                .filter(|w| {
                    let gone = asked.contains(&w.hwnd)
                        && self
                            .goes_after
                            .iter()
                            .find(|(h, _)| *h == w.hwnd)
                            .and_then(|(_, a)| *a)
                            .map(|a| polls >= a)
                            .unwrap_or(false);
                    !gone
                })
                .cloned()
                .collect()
        }
        fn close(&self, w: &Win) {
            self.asked.borrow_mut().push(w.hwnd);
        }
        fn sleep_ms(&self, ms: u64) {
            *self.slept.borrow_mut() += ms;
            *self.polls_since_ask.borrow_mut() += 1;
        }
    }

    fn fake(windows: Vec<Win>, goes_after: Vec<(isize, Option<u32>)>) -> Fake {
        Fake {
            windows,
            goes_after,
            asked: RefCell::new(vec![]),
            polls_since_ask: RefCell::new(0),
            slept: RefCell::new(0),
        }
    }

    #[test]
    fn the_shell_nexus_and_system_ui_are_never_asked_to_close() {
        assert!(!closable(&win(1, "explorer.exe", "Shell_TrayWnd", "Taskbar")));
        assert!(!closable(&win(2, "explorer.exe", "Progman", "Program Manager")));
        assert!(!closable(&win(3, "nexus.exe", "Tauri Window", "NEXUS")));
        assert!(!closable(&win(4, "searchhost.exe", "Windows.UI.Core.CoreWindow", "Search")));
        assert!(!closable(&win(5, "", "Chrome_WidgetWin_1", "Protected app")), "unreadable process = protected");
        assert!(!closable(&win(6, "notepad.exe", "Notepad", "  ")), "untitled windows are not apps");
        // ...but a real folder window and ordinary apps are.
        assert!(closable(&win(7, "explorer.exe", "CabinetWClass", "Downloads")));
        assert!(closable(&win(8, "notepad.exe", "Notepad", "notes - Notepad")));
        assert!(closable(&win(9, "brave.exe", "Chrome_WidgetWin_1", "YouTube - Brave")));
    }

    #[test]
    fn everything_that_closes_promptly_is_reported_closed_and_the_shell_is_untouched() {
        let env = fake(
            vec![
                win(1, "explorer.exe", "Shell_TrayWnd", "Taskbar"),
                win(2, "notepad.exe", "Notepad", "a - Notepad"),
                win(3, "brave.exe", "Chrome_WidgetWin_1", "Brave"),
            ],
            vec![(2, Some(1)), (3, Some(3))],
        );
        assert_eq!(close_all(&env, 8_000), Outcome::AllClosed { closed: 2 });
        assert_eq!(*env.asked.borrow(), vec![2, 3], "only the two apps were asked, never the taskbar");
        assert!(*env.slept.borrow() < 2_000, "it must not wait the full budget when everything closes");
    }

    #[test]
    fn a_window_that_stays_open_stops_the_shutdown_and_is_named() {
        let env = fake(
            vec![
                win(2, "notepad.exe", "Notepad", "unsaved - Notepad"),
                win(3, "brave.exe", "Chrome_WidgetWin_1", "Brave"),
            ],
            vec![(2, None), (3, Some(1))],
        );
        match close_all(&env, 2_000) {
            Outcome::Refused { closed, still_open } => {
                assert_eq!(closed, 1);
                assert_eq!(still_open, vec!["Notepad".to_string()]);
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(*env.slept.borrow() >= 2_000, "it waits out the budget before giving up");
    }

    #[test]
    fn nothing_open_is_an_instant_success() {
        let env = fake(vec![win(1, "explorer.exe", "Shell_TrayWnd", "Taskbar")], vec![]);
        assert_eq!(close_all(&env, 8_000), Outcome::AllClosed { closed: 0 });
    }

    #[test]
    fn refusal_lines_name_up_to_two_apps_and_count_the_rest() {
        assert!(refusal_line(&["Notepad".into()]).starts_with("Notepad is asking to save, sir."));
        assert!(refusal_line(&["Notepad".into(), "Word".into()]).starts_with("Notepad and Word are asking"));
        let many = refusal_line(&["A".into(), "B".into(), "C".into(), "D".into()]);
        assert!(many.starts_with("A, B and 2 more"), "{many}");
        assert!(refusal_line(&[]).contains("stopped the shutdown"));
        assert_eq!(friendly("notepad.exe"), "Notepad");
        assert_eq!(friendly("windowsterminal.exe"), "Windows Terminal");
        let t = refusal_line(&["Windows Terminal".into()]);
        assert!(t.starts_with("Windows Terminal wouldn't close") && !t.contains("save"), "{t}");
        assert_eq!(stayed_on_reason(&["Word".into()]), "Word was still open");
        assert_eq!(stayed_on_reason(&["Word".into(), "Excel".into()]), "Word and Excel were still open");
    }
}
