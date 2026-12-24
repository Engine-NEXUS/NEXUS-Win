//! Live checks of `desktop_keys` on real windows: every sentence goes through the parser and runs twice, and the
//! window or the text itself is read back, never the reply alone. They open Notepad, move it, type in it and press
//! system-wide keys, so they are ignored by default. Run them on a desktop nobody is using:
//!   cargo test --lib -- desktop_keys_live --ignored --nocapture --test-threads=1
//! Wine cannot say whether a field is a password field, so NEXUS presses no editing key there. `NEXUS_LIVE_WINE=1`
//! answers that one question for the test's own Notepad.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetForegroundWindow, IsZoomed, PostMessageW, SendMessageW, WM_CLOSE, WM_GETTEXT,
    WM_SETTEXT,
};

use crate::desktop_keys::{run_with, LABEL};
use crate::intent_parser::{parse_deterministic, ParsedIntent};
use crate::live::commands::window::{focus_window, maximize_foreground_window};
use crate::window_tile::{columns, list_top_windows, visible_rect, work_area_of, RealTileEnv, Rect, TileEnv};

const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;

fn wine() -> bool {
    std::env::var_os("NEXUS_LIVE_WINE").is_some()
}

fn say(said: &str) -> String {
    let start = Instant::now();
    let Some(ParsedIntent::NluResult { intent, slots, .. }) = parse_deterministic(said).map(|r| r.intent) else {
        panic!("not understood: {said}");
    };
    assert_eq!(intent, LABEL, "{said}");
    let secure = || !wine() && crate::ghost_center::focused_field_is_secure();
    let reply = run_with(slots["id"].as_str().unwrap(), None, &AtomicBool::new(false), &secure);
    println!("  {said}: \"{reply}\" ({} ms)", start.elapsed().as_millis());
    reply
}

/// Which control has the keyboard, for the log of a failed check.
fn focused() -> String {
    let title = list_top_windows().into_iter().find(|w| w.hwnd == front()).map(|w| format!("{} \"{}\"", w.exe, w.title));
    let control = crate::desktop_native::ui_automation().ok().and_then(|a| a.get_focused_element().ok());
    let control = control.map(|c| format!("{} \"{}\"", c.get_classname().unwrap_or_default(), c.get_name().unwrap_or_default()));
    format!("front {title:?}, keyboard in {control:?}")
}

/// A mouse click in the middle of a window, so that a web page (not the browser around it) has the keyboard.
fn click_middle(window: isize) {
    use enigo::{Button, Coordinate, Direction, Enigo, Mouse, Settings};
    let r = visible_rect(window).unwrap();
    let mut mouse = Enigo::new(&Settings::default()).unwrap();
    mouse.move_mouse((r.left + r.right) / 2, (r.top + r.bottom) / 2, Coordinate::Abs).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    mouse.button(Button::Left, Direction::Click).unwrap();
    std::thread::sleep(Duration::from_millis(500));
}

fn twice(check: impl Fn(u32)) {
    for round in 1..=2 {
        println!("round {round}");
        check(round);
    }
}

fn until(ms: u64, seen: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        if seen() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    seen()
}

fn notepads() -> Vec<isize> {
    list_top_windows().iter().filter(|w| w.exe == "notepad.exe").map(|w| w.hwnd).collect()
}

fn front() -> isize {
    unsafe { GetForegroundWindow().0 }
}

/// A Notepad this test opened; emptied and closed when the test ends, also when it fails.
struct Notepad(isize);

impl Notepad {
    fn open() -> Notepad {
        let before = notepads();
        std::process::Command::new("notepad.exe").spawn().expect("start notepad");
        let new = || notepads().into_iter().find(|h| !before.contains(h));
        assert!(until(10_000, || new().is_some()), "no new Notepad window");
        let pad = Notepad(new().unwrap());
        pad.to_front();
        pad
    }

    fn to_front(&self) {
        assert!(until(5_000, || front() == self.0 || { focus_window(HWND(self.0)); front() == self.0 }), "Notepad did not come to the front");
        std::thread::sleep(Duration::from_millis(300));
    }

    fn edit(&self) -> HWND {
        unsafe extern "system" fn find(h: HWND, out: LPARAM) -> BOOL {
            let mut class = [0u16; 64];
            let n = GetClassNameW(h, &mut class).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..n]).to_lowercase();
            if class == "edit" || class.starts_with("richedit") {
                *(out.0 as *mut isize) = h.0;
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut found = 0isize;
        unsafe {
            let _ = EnumChildWindows(HWND(self.0), Some(find), LPARAM(&mut found as *mut isize as isize));
        }
        assert_ne!(found, 0, "Notepad has no text box");
        HWND(found)
    }

    /// Text with the caret (or selection) at `from..to`.
    fn set(&self, text: &str, from: usize, to: usize) {
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe {
            SendMessageW(self.edit(), WM_SETTEXT, WPARAM(0), LPARAM(wide.as_ptr() as isize));
            SendMessageW(self.edit(), EM_SETSEL, WPARAM(from), LPARAM(to as isize));
        }
    }

    fn text(&self) -> String {
        let mut buf = [0u16; 512];
        let n = unsafe { SendMessageW(self.edit(), WM_GETTEXT, WPARAM(buf.len()), LPARAM(buf.as_mut_ptr() as isize)).0 };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    /// From the return value (start and end as two 16-bit halves), not through pointers into another process.
    fn selection(&self) -> (u32, u32) {
        let both = unsafe { SendMessageW(self.edit(), EM_GETSEL, WPARAM(0), LPARAM(0)).0 } as u32;
        (both & 0xFFFF, both >> 16)
    }

    fn rect(&self) -> Rect {
        visible_rect(self.0).expect("Notepad's position")
    }
}

impl Drop for Notepad {
    fn drop(&mut self) {
        if RealTileEnv.exists(self.0) {
            self.set("", 0, 0);
            unsafe {
                // EM_SETMODIFY off: no "save?" question.
                SendMessageW(self.edit(), 0x00B9, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(HWND(self.0), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            until(3_000, || !RealTileEnv.exists(self.0));
        }
    }
}

fn near(want: Rect, got: Rect) -> bool {
    [(want.left, got.left), (want.top, got.top), (want.right, got.right), (want.bottom, got.bottom)]
        .iter()
        .all(|(a, b)| (a - b).abs() <= 4)
}

#[test]
#[ignore = "moves real windows; run by hand"]
fn live_1_snap_left_and_right() {
    let pad = Notepad::open();
    let halves = columns(work_area_of(pad.0).unwrap(), 2);
    twice(|_| {
        assert_eq!(say("snap this window to the left"), "On the left, sir.");
        assert!(near(halves[0], pad.rect()), "left: {:?} instead of {:?}", pad.rect(), halves[0]);
        assert_eq!(say("snap this window to the right"), "On the right, sir.");
        assert!(near(halves[1], pad.rect()), "right: {:?} instead of {:?}", pad.rect(), halves[1]);
    });
}

#[test]
#[ignore = "moves real windows; run by hand"]
fn live_2_center_and_resize() {
    let pad = Notepad::open();
    let work = work_area_of(pad.0).unwrap();
    twice(|_| {
        say("snap this window to the left");
        say("make this window smaller");
        let small = pad.rect();
        assert_eq!(say("center this window"), "Centered, sir.");
        let r = pad.rect();
        assert!(((r.left + r.right) - (work.left + work.right)).abs() <= 6, "not centered: {r:?} in {work:?}");
        assert!((r.width() - small.width()).abs() <= 4, "centering kept the size");
        assert_eq!(say("make this window bigger"), "Bigger, sir.");
        assert!(pad.rect().width() > r.width() && pad.rect().height() > r.height(), "{r:?} -> {:?}", pad.rect());
        let big = pad.rect();
        assert_eq!(say("make this window smaller"), "Smaller, sir.");
        assert!(pad.rect().width() < big.width() && pad.rect().height() < big.height(), "{big:?} -> {:?}", pad.rect());
    });
}

#[test]
#[ignore = "moves real windows; run by hand"]
fn live_3_restore() {
    let pad = Notepad::open();
    let zoomed = || unsafe { IsZoomed(HWND(pad.0)).as_bool() };
    twice(|_| {
        assert!(maximize_foreground_window());
        assert!(until(2_000, zoomed), "setup: maximized");
        assert_eq!(say("restore this window"), "Restored, sir.");
        assert!(!zoomed());
        assert_eq!(say("restore this window"), "It isn't maximized, sir.");
        assert!(maximize_foreground_window());
        assert!(until(2_000, zoomed));
        assert_eq!(say("snap this window to the left"), "On the left, sir.", "a maximized window can be snapped too");
        assert!(!zoomed());
    });
}

#[test]
#[ignore = "closes a real window; run by hand"]
fn live_4_close_window() {
    twice(|_| {
        let other = Notepad::open();
        let pad = Notepad::open();
        assert_eq!(say("close this window"), "Closed that window, sir.");
        assert!(!RealTileEnv.exists(pad.0), "it is gone");
        assert!(RealTileEnv.exists(other.0), "only the window in front was closed");
    });
}

/// Classic Notepad asks to save. Windows 11's Notepad keeps unsaved text by itself and just closes; both are fine as
/// long as the reply says what happened.
#[test]
#[ignore = "closes a real window; run by hand"]
fn live_5_close_with_unsaved_text() {
    twice(|_| {
        let pad = Notepad::open();
        press("X");
        assert!(until(2_000, || pad.text().to_lowercase() == "x"), "setup: typed, got {:?}", pad.text());
        let reply = say("close this window");
        if RealTileEnv.exists(pad.0) {
            assert!(reply.contains("still open"), "{reply}");
            press("Esc");
            std::thread::sleep(Duration::from_millis(500));
            assert_eq!(pad.text().to_lowercase(), "x", "nothing was lost");
        } else {
            assert_eq!(reply, "Closed that window, sir.");
        }
    });
}

fn press(chord: &str) {
    let chord = crate::shortcuts::keys::parse_chord(chord).unwrap();
    crate::shortcuts::exec::send_events(&crate::shortcuts::keys::key_events(&chord)).unwrap();
}

#[test]
#[ignore = "types in a real window; run by hand"]
fn live_6_text_keys() {
    let pad = Notepad::open();
    // (command, caret or selection before, selection after, text after)
    let line = "one two three";
    let all = line.len() as u32;
    let cases: &[(&str, (usize, usize), (u32, u32), &str)] = &[
        ("scroll to the top", (5, 5), (0, 0), line),
        ("scroll to the bottom", (5, 5), (all, all), line),
        ("start of line", (5, 5), (0, 0), line),
        ("end of line", (5, 5), (all, all), line),
        ("select to the start of the line", (7, 7), (0, 7), line),
        ("select to the end of the line", (4, 4), (4, all), line),
        ("select previous word", (13, 13), (8, 13), line),
        ("select next word", (4, 4), (4, 8), line),
        ("delete the last word", (13, 13), (8, 8), "one two "),
        ("select all", (3, 3), (0, all), line),
    ];
    twice(|round| {
        let mut wrong = vec![];
        for (id, (from, to), selected, text) in cases {
            pad.to_front();
            pad.set(line, *from, *to);
            let reply = say(id);
            let ok = until(1_000, || pad.selection() == *selected && pad.text() == *text);
            if !ok || !reply.starts_with("I pressed ") {
                wrong.push(format!("{id}: \"{reply}\" selection {:?} instead of {selected:?}, text {:?}", pad.selection(), pad.text()));
            }
        }
        assert!(wrong.is_empty(), "round {round}:\n{}", wrong.join("\n"));
    });
}

#[test]
#[ignore = "types in a real window and uses the clipboard; run by hand"]
fn live_7_copy_cut_paste_undo() {
    let pad = Notepad::open();
    twice(|_| {
        pad.set("one two", 0, 3);
        say("copy this");
        std::thread::sleep(Duration::from_millis(200));
        pad.set("", 0, 0);
        say("paste");
        assert!(until(1_000, || pad.text() == "one"), "copy, paste: {:?}", pad.text());
        pad.set("one two", 0, 4);
        say("cut this");
        assert!(until(1_000, || pad.text() == "two"), "cut: {:?}", pad.text());
        say("undo");
        assert!(until(1_000, || pad.text() == "one two"), "undo: {:?}", pad.text());
    });
}

/// These need the Windows shell. The reply must agree with what happened, and on Windows it must have happened.
#[test]
#[ignore = "presses system-wide keys; run by hand"]
fn live_8_switch_desktop_and_new_window() {
    let _other = Notepad::open();
    let pad = Notepad::open();
    twice(|round| {
        let mut wrong = vec![];
        for (said, done) in [
            ("switch window", "Switched, sir."),
            ("show desktop", "Here's your desktop, sir."),
            ("open a new window", "New window, sir."),
        ] {
            pad.to_front();
            let before = notepads();
            let reply = say(said);
            let changed = front() != pad.0;
            println!("    another window in front: {changed}; {}", focused());
            if !changed {
                let late = until(10_000, || front() != pad.0 || notepads().len() > before.len());
                println!("    within 10 s more: {late}, Notepad windows {} -> {}; {}", before.len(), notepads().len(), focused());
            }
            if (reply == done) != changed || !(changed || wine()) {
                wrong.push(format!("{said}: \"{reply}\", another window in front: {changed}"));
            }
            for extra in notepads().into_iter().filter(|h| !before.contains(h)) {
                drop(Notepad(extra));
            }
        }
        assert!(wrong.is_empty(), "round {round}:\n{}", wrong.join("\n"));
    });
}

#[test]
#[ignore = "saves a screenshot; run by hand"]
fn live_9_screenshot() {
    let _pad = Notepad::open();
    let count = || {
        dirs_next::picture_dir()
            .and_then(|p| std::fs::read_dir(p.join("Screenshots")).ok())
            .map_or(0, |d| d.count())
    };
    twice(|_| {
        let before = count();
        let reply = say("take a screenshot");
        let saved = count() > before;
        assert_eq!(reply.starts_with("Screenshot saved"), saved, "\"{reply}\"");
        assert!(saved || wine(), "no picture was saved");
    });
}

/// (current desktop, all desktops), as Explorer writes them down.
fn desktops() -> (Vec<u8>, Vec<u8>) {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops");
    let read = |name| key.as_ref().ok().and_then(|k| k.get_raw_value(name).ok()).map(|v| v.bytes.to_vec()).unwrap_or_default();
    (read("CurrentVirtualDesktop"), read("VirtualDesktopIDs"))
}

#[test]
#[ignore = "opens and closes virtual desktops; run by hand on Windows"]
fn live_c_virtual_desktops() {
    if wine() {
        println!("Wine has no virtual desktops; skipped");
        return;
    }
    let pad = Notepad::open();
    twice(|round| {
        pad.to_front();
        let mut wrong = vec![];
        let all = desktops().1;
        let created = say("open a new desktop");
        let made = until(2_000, || desktops().1.len() > all.len());
        let second = desktops().0;
        println!("    desktops: {} -> {} bytes", all.len(), desktops().1.len());
        if !made || created != "New desktop, sir." {
            wrong.push(format!("new: \"{created}\", made: {made}"));
        }
        // An empty desktop has no app window in front; these must still work from there. Windows ignores the keys while it
        // is still sliding to the new desktop, and nobody says the next command that fast.
        // Compared with the new desktop only: Explorer has not written the first one down before there are two.
        for (said, done, on_second) in [
            ("previous desktop", "Previous desktop, sir.", false),
            ("next desktop", "Next desktop, sir.", true),
        ] {
            std::thread::sleep(Duration::from_millis(1_500));
            let reply = say(said);
            let there = until(2_000, || (desktops().0 == second) == on_second && (front() == pad.0) != on_second);
            println!("    arrived: {there}; {}", focused());
            if !there || reply != done {
                wrong.push(format!("{said}: \"{reply}\", arrived: {there}"));
            }
        }
        if made {
            press("Win+Ctrl+F4");
            until(2_000, || desktops().1.len() <= all.len());
        }
        assert!(wrong.is_empty(), "round {round}:\n{}", wrong.join("\n"));
    });
}

/// Edge shows two local pages that write their own state into the window title: format, scroll position and zoom.
#[test]
#[ignore = "opens a browser window; run by hand on Windows"]
fn live_d_browser() {
    let edge = std::path::Path::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
    if !edge.exists() {
        println!("no Edge; skipped");
        return;
    }
    let dir = std::env::temp_dir().join(format!("nexus-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let page = |name: &str, body: &str, state: &str| {
        let html = format!("<!doctype html><title>x</title><body>{body}<script>setInterval(()=>{{document.title='NEXUSLIVE '+{state}}},50)</script>");
        let path = dir.join(name);
        std::fs::write(&path, html).unwrap();
        path
    };
    let edit = page(
        "edit.html",
        "<div id=e contenteditable style=height:90vh>hello world</div><script>e.focus();getSelection().selectAllChildren(e)</script>",
        "'edit b'+document.queryCommandState('bold')+' i'+document.queryCommandState('italic')+' u'+document.queryCommandState('underline')+' z'+Math.round(devicePixelRatio*100)+' '",
    );
    let long = page("long.html", "<div style=height:9000px>long</div>", "'long '+(scrollY>4000?'bottom':scrollY==0?'top':'middle')+' '");
    let before: Vec<isize> = list_top_windows().iter().map(|w| w.hwnd).collect();
    let mut browser = std::process::Command::new(edge)
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .args(["--no-first-run", "--no-default-browser-check", "--disable-sync"])
        .args([&edit, &long])
        .spawn()
        .expect("start Edge");
    let title = || list_top_windows().into_iter().find(|w| w.hwnd == front()).map(|w| w.title).unwrap_or_default();
    let ours = || list_top_windows().into_iter().find(|w| w.exe == "msedge.exe" && !before.contains(&w.hwnd)).map(|w| w.hwnd);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert!(until(30_000, || list_top_windows().iter().any(|w| w.title.contains("NEXUSLIVE"))), "the pages did not open");
        let window = ours().unwrap();
        focus_window(HWND(window));
        assert!(until(5_000, || title().contains("NEXUSLIVE")), "Edge is not in front: {:?}", title());
        if !title().contains("edit") {
            press("Ctrl+1");
        }
        assert!(until(5_000, || title().contains("edit b")), "setup: {:?}", title());
        std::thread::sleep(Duration::from_secs(2));
        println!("  before the click: {}", focused());
        click_middle(window);
        press("Ctrl+A");
        println!("  after the click: {}", focused());
        twice(|round| {
            let mut wrong = vec![];
            let zoom = title().split(" z").nth(1).unwrap_or("").split(' ').next().unwrap_or("").to_string();
            let mut check = |said: &str, want: &str| {
                let reply = say(said);
                let ok = until(3_000, || title().contains(want));
                println!("    title: {:?}", title());
                if !ok {
                    println!("    {}", focused());
                    wrong.push(format!("{said}: \"{reply}\", {:?} instead of {want:?}", title()));
                }
            };
            for (said, mark) in [("make it bold", " b"), ("italicize the selection", " i"), ("underline the selection", " u")] {
                check(said, &format!("{mark}true"));
                check(said, &format!("{mark}false"));
            }
            check("zoom in", "edit b");
            let same = format!(" z{zoom} ");
            let zoomed = until(3_000, || title().contains("edit b") && !title().contains(&same));
            check("reset zoom", &same);
            check("next tab", "long ");
            check("scroll to the bottom", "long bottom");
            check("scroll to the top", "long top");
            check("previous tab", "edit b");
            if !zoomed {
                wrong.push("it did not zoom".into());
            }
            assert!(wrong.is_empty(), "round {round}:\n{}", wrong.join("\n"));
            focus_window(HWND(window));
            assert_eq!(say("open a new window"), "New window, sir.");
            assert!(front() != window);
            assert_eq!(say("close this window"), "Closed that window, sir.");
            focus_window(HWND(window));
            assert!(until(3_000, || title().contains("edit b")), "back in the first window: {:?}", title());
        });
    }));
    let _ = browser.kill();
    let _ = browser.wait();
    std::thread::sleep(Duration::from_millis(500));
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Bringing a window forward must leave the keyboard in it. A bare Alt tap opened its menu, which then took the next keys.
#[test]
#[ignore = "types in a real window; run by hand"]
fn live_f_keys_reach_the_window_brought_forward() {
    let other = Notepad::open();
    let pad = Notepad::open();
    twice(|round| {
        pad.set("one two", 0, 0);
        for (how, from) in [("from another window", other.0), ("already in front", pad.0)] {
            focus_window(HWND(from));
            std::thread::sleep(Duration::from_millis(300));
            assert!(focus_window(HWND(pad.0)), "round {round}, {how}: not in front");
            std::thread::sleep(Duration::from_millis(300));
            press("Ctrl+A");
            assert!(until(1_000, || pad.selection() == (0, 7)), "round {round}, {how}: the keys went elsewhere; {}", focused());
            pad.set("one two", 0, 0);
        }
    });
}

/// One screen: nothing can move, and the reply must not claim it did.
#[test]
#[ignore = "presses system-wide keys; run by hand"]
fn live_e_other_monitor() {
    let pad = Notepad::open();
    twice(|_| {
        pad.to_front();
        let (before, screen) = (pad.rect(), work_area_of(pad.0).unwrap());
        let reply = say("move this window to my other monitor");
        let moved = pad.rect() != before;
        println!("    moved: {moved}, other screen: {}", work_area_of(pad.0).unwrap() != screen);
        assert_eq!(reply == "Moved it to the other screen, sir.", moved, "\"{reply}\"");
    });
}

/// The second screen: halves, centering and resizing must stay on it. Skipped with one screen.
#[test]
#[ignore = "moves real windows; run by hand"]
fn live_b_second_screen() {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOP, SWP_NOSIZE};
    let pad = Notepad::open();
    say("make this window smaller");
    let first = work_area_of(pad.0).unwrap();
    let probe = first.right + 100;
    unsafe {
        let _ = SetWindowPos(HWND(pad.0), HWND_TOP, probe, first.top + 60, 0, 0, SWP_NOSIZE);
    }
    std::thread::sleep(Duration::from_millis(500));
    let second = work_area_of(pad.0).unwrap();
    if second == first {
        println!("one screen only; skipped");
        return;
    }
    println!("first {first:?}, second {second:?}");
    let halves = columns(second, 2);
    twice(|_| {
        assert_eq!(say("snap this window to the left"), "On the left, sir.");
        assert!(near(halves[0], pad.rect()), "{:?} instead of {:?}", pad.rect(), halves[0]);
        assert_eq!(say("snap this window to the right"), "On the right, sir.");
        assert!(near(halves[1], pad.rect()), "{:?} instead of {:?}", pad.rect(), halves[1]);
        assert_eq!(say("make this window smaller"), "Smaller, sir.");
        assert_eq!(say("center this window"), "Centered, sir.");
        assert_eq!(say("make this window bigger"), "Bigger, sir.");
        assert_eq!(work_area_of(pad.0).unwrap(), second, "it stayed on the second screen");
    });
}

/// With no app window in front nothing may be moved or closed.
#[test]
#[ignore = "minimizes real windows; run by hand"]
fn live_a_nothing_in_front() {
    let pad = Notepad::open();
    twice(|_| {
        pad.to_front();
        assert!(crate::live::commands::window::minimize_foreground_window());
        std::thread::sleep(Duration::from_millis(500));
        if list_top_windows().iter().any(|w| w.hwnd == front()) {
            println!("  another app took the front; skipped so it is not touched");
            return;
        }
        for id in ["snap this window to the left", "close this window", "restore this window"] {
            let reply = say(id);
            assert!(reply.contains("no app window") || reply.contains("can't tell which window"), "{id}: \"{reply}\"");
        }
        assert!(RealTileEnv.exists(pad.0));
        focus_window(HWND(pad.0));
    });
}
