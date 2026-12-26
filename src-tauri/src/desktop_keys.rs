//! Everyday window and keyboard commands, in any mode: "snap this window to the left", "close this window",
//! "take a screenshot", "scroll to the bottom", "delete the last word", "next tab".
//!
//! The phrases and chords for moving, selecting and formatting text are ported from Opensky's local command table
//! (`saadkamal/opensky` at `20b21ac1b82d2a05b92a70ff3d1d26b76f81ac3a`, `app/shortcuts.js`; MIT, Copyright (c) 2026
//! Saad Kamal and Opensky contributors; see THIRD_PARTY_NOTICES.md). Modified by NEXUS: ported to Rust, Windows
//! chords only, sent through the Action Router's gates, refused in terminals and password fields. The window
//! commands are NEXUS's own; Opensky has none.
//!
//! Rules: a phrase must match whole, so ordinary speech never presses a key. One command sends one chord or makes
//! one window change. A result is claimed only when it was seen; otherwise the reply says what was pressed.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::shortcuts::keys::parse_chord;
use crate::shortcuts::map::{Action, SEED};
use crate::shortcuts::router::{self, Abort, Env, Foreground, Outcome, Verified};
use crate::window_tile::{columns, Rect};

/// The intent label these commands travel under; slots are `id` and, for a tab number, `arg`.
pub(crate) const LABEL: &str = "system_desktop_key";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Left,
    Right,
    Center,
    Bigger,
    Smaller,
}

/// What must be seen before the reply may say it worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Proof {
    /// Another window (or the desktop) came to the front.
    FrontChanged,
    /// The same window is somewhere else.
    Moved,
    /// A new picture is in the Screenshots folder.
    Screenshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Place(Place),
    Restore,
    CloseWindow,
    /// Which chord opens a new window depends on the app.
    NewWindow,
    /// A Windows-wide chord, the result to look for, and what to say when it was seen.
    System(&'static str, Proof, &'static str),
    /// A chord that edits or moves in the focused text or page.
    Text(&'static str),
    DeleteWord,
}

struct Command {
    id: &'static str,
    act: Act,
    phrases: &'static [&'static str],
}

const fn cmd(id: &'static str, act: Act, phrases: &'static [&'static str]) -> Command {
    Command { id, act, phrases }
}

static COMMANDS: &[Command] = &[
    // ── Windows (NEXUS) ──
    cmd("snap_left", Act::Place(Place::Left), &[
        "snap left", "snap this left", "snap this window left", "snap this window to the left",
        "snap the window to the left", "move this window to the left", "move this window to the left half",
        "put this window on the left", "put this on the left", "dock this window left",
    ]),
    cmd("snap_right", Act::Place(Place::Right), &[
        "snap right", "snap this right", "snap this window right", "snap this window to the right",
        "snap the window to the right", "move this window to the right", "move this window to the right half",
        "put this window on the right", "put this on the right", "dock this window right",
    ]),
    cmd("center_window", Act::Place(Place::Center), &[
        "center this window", "center the window", "center window", "move this window to the center",
        "put this window in the center", "put this window in the middle",
    ]),
    cmd("window_bigger", Act::Place(Place::Bigger), &[
        "make this window bigger", "make the window bigger", "make this window larger", "enlarge this window",
    ]),
    cmd("window_smaller", Act::Place(Place::Smaller), &[
        "make this window smaller", "make the window smaller", "shrink this window",
    ]),
    cmd("next_monitor", Act::System("Win+Shift+Right", Proof::Moved, "Moved it to the other screen, sir."), &[
        "move this window to my other monitor", "move this window to the other monitor",
        "move this window to my other screen", "move this window to the other screen",
        "move this window to the next monitor", "move this window to my second monitor",
        "move this window to the second monitor", "move this to the other screen", "move this to the other monitor",
    ]),
    cmd("restore_window", Act::Restore, &[
        "restore this window", "restore the window", "restore window", "unmaximize", "unmaximize this window",
        "exit full size",
    ]),
    cmd("close_window", Act::CloseWindow, &[
        "close window", "close this window", "close the window", "close the front window",
    ]),
    cmd("new_window", Act::NewWindow, &["new window", "open new window", "open a new window", "open another window"]),
    cmd("show_desktop", Act::System("Win+D", Proof::FrontChanged, "Here's your desktop, sir."), &[
        "show desktop", "show the desktop", "show my desktop", "show me the desktop", "show me my desktop",
        "minimize everything", "minimize all windows", "minimize all the windows", "minimize all my windows",
        "minimize all",
    ]),
    cmd("switch_window", Act::System("Alt+Tab", Proof::FrontChanged, "Switched, sir."), &[
        "alt tab", "switch windows", "switch apps", "previous window", "last window", "go to the previous window",
        "go to the last window", "switch to the previous window", "switch to the last window",
        "go back to the previous window",
    ]),
    cmd("new_desktop", Act::System("Win+Ctrl+D", Proof::FrontChanged, "New desktop, sir."), &[
        "new desktop", "open a new desktop", "create a new desktop", "new virtual desktop",
        "open a new virtual desktop", "create a new virtual desktop",
    ]),
    cmd("next_desktop", Act::System("Win+Ctrl+Right", Proof::FrontChanged, "Next desktop, sir."), &[
        "next desktop", "go to the next desktop", "switch to the next desktop",
    ]),
    cmd("previous_desktop", Act::System("Win+Ctrl+Left", Proof::FrontChanged, "Previous desktop, sir."), &[
        "previous desktop", "go to the previous desktop", "switch to the previous desktop",
    ]),
    cmd("screenshot", Act::System("Win+PrintScreen", Proof::Screenshot,
        "Screenshot saved, sir. It's in Pictures, in the Screenshots folder."), &[
        "screenshot", "take screenshot", "take a screenshot", "take a screen shot", "capture the screen",
        "take a screenshot of my screen", "take a screenshot of the screen", "take a screenshot of this",
    ]),
    // ── Text and pages (ported from Opensky, `app/shortcuts.js`; phrases added by NEXUS) ──
    cmd("page_top", Act::Text("Ctrl+Home"), &[
        "scroll to the top", "scroll to top", "go to the top", "go to the top of the page",
        "scroll to the top of the page", "scroll all the way up",
    ]),
    cmd("page_bottom", Act::Text("Ctrl+End"), &[
        "scroll to the bottom", "scroll to bottom", "go to the bottom", "go to the bottom of the page",
        "scroll to the bottom of the page", "scroll all the way down",
    ]),
    cmd("line_start", Act::Text("Home"), &["start of line", "start of the line", "go to the start of the line"]),
    cmd("line_end", Act::Text("End"), &["end of line", "end of the line", "go to the end of the line"]),
    cmd("select_line_start", Act::Text("Shift+Home"), &["select to the start of the line"]),
    cmd("select_line_end", Act::Text("Shift+End"), &["select to the end of the line"]),
    cmd("select_previous_word", Act::Text("Ctrl+Shift+Left"), &[
        "select previous word", "select the previous word", "select the last word", "select last word",
    ]),
    cmd("select_next_word", Act::Text("Ctrl+Shift+Right"), &["select next word", "select the next word"]),
    cmd("delete_word", Act::DeleteWord, &[
        "delete the last word", "delete last word", "delete the previous word", "delete previous word",
        "remove the last word",
    ]),
    cmd("bold", Act::Text("Ctrl+B"), &[
        "bold the selection", "bold selected text", "make it bold", "make this bold", "bold this",
    ]),
    cmd("italic", Act::Text("Ctrl+I"), &[
        "italicize the selection", "italicize selected text", "make it italic", "make this italic", "italicize this",
    ]),
    cmd("underline", Act::Text("Ctrl+U"), &[
        "underline the selection", "underline selected text", "underline it", "underline this",
    ]),
    cmd("reset_zoom", Act::Text("Ctrl+0"), &["reset zoom", "reset the zoom", "actual size"]),
];

const POLITE: &[&str] = &["hey nexus, ", "hey nexus ", "nexus, ", "nexus ", "please ", "can you ", "could you ", "would you "];

/// Lower case, no end punctuation, no polite words, one spelling. Everything inside the sentence stays.
fn clean(text: &str) -> String {
    let lower = text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut t = lower.trim_end_matches(['.', '!', '?', ',']).trim();
    while let Some(rest) = POLITE.iter().find_map(|p| t.strip_prefix(p)) {
        t = rest.trim_start();
    }
    while let Some(rest) = [" please", " for me", " now"].iter().find_map(|s| t.strip_suffix(s)) {
        t = rest.trim_end_matches(',').trim_end();
    }
    t.replace("minimise", "minimize")
        .replace("maximise", "maximize")
        .replace("italicise", "italicize")
        .replace("centre", "center")
        .replace("the current window", "this window")
        .replace("current window", "this window")
}

/// The command a whole sentence asks for, or nothing.
pub(crate) fn parse(text: &str) -> Option<&'static str> {
    let t = clean(text);
    COMMANDS.iter().find(|c| c.phrases.contains(&t.as_str())).map(|c| c.id)
}

/// "minimise this", "minimize the current window please": the existing minimise and maximise labels.
pub(crate) fn min_max_label(text: &str) -> Option<&'static str> {
    match clean(text).as_str() {
        "minimize" | "minimize it" | "minimize this" | "minimize window" | "minimize the window" | "minimize this window" =>
            Some("system_minimize_window"),
        "maximize" | "maximize it" | "maximize this" | "maximize window" | "maximize the window" | "maximize this window" =>
            Some("system_maximize_window"),
        _ => None,
    }
}

/// A shortcut NEXUS already had but only Ghost Mode understood ("copy this", "next tab", "scroll down").
/// A lone "back", "forward" or "find" is too easily part of ordinary talk outside Ghost Mode.
pub(crate) fn parse_shortcut(text: &str) -> Option<(Action, Option<u32>)> {
    let t = clean(text);
    if matches!(t.as_str(), "back" | "forward" | "find") {
        return None;
    }
    let t = match t.as_str() {
        "reopen the closed tab" | "reopen the last tab" => "reopen tab",
        "refresh the page" | "reload the page" | "refresh this page" => "refresh page",
        "go to the next tab" => "next tab",
        "go to the previous tab" => "previous tab",
        other => other,
    };
    crate::ghost_center::shortcut_phrase(t)
}

/// Apps people name when they say "switch to X". A closed list: "switch to Hindi" must not open anything.
const SWITCHABLE: &[&str] = &[
    "chrome", "google chrome", "brave", "edge", "microsoft edge", "firefox", "browser", "my browser", "notepad",
    "vs code", "visual studio code", "cursor", "word", "excel", "powerpoint", "outlook", "teams", "slack", "discord",
    "spotify", "whatsapp", "telegram", "terminal", "file explorer", "explorer", "calculator", "paint", "settings",
    "task manager", "zoom", "notion", "obsidian", "figma", "photoshop", "vlc", "steam",
];

/// Is this one of the apps people name when they say "switch to X"?
pub(crate) fn is_switchable(name: &str) -> bool {
    SWITCHABLE.contains(&name)
}

/// "switch to Chrome", "bring Chrome to the front", "focus on VS Code", "can you open Calculator": the app to put in
/// front. `Some((name, true))` closes it instead ("can you close Notepad").
pub(crate) fn parse_app(text: &str) -> Option<(String, bool)> {
    let t = clean(text);
    let strip_the = |s: &str| s.trim().trim_start_matches("the ").trim_end_matches(" app").trim().to_string();
    let front = ["switch to ", "switch over to ", "focus on ", "focus "]
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .or_else(|| {
            t.strip_prefix("bring ").and_then(|r| {
                [" to the front", " to front", " to the foreground", " forward"].iter().find_map(|s| r.strip_suffix(s))
            })
        })
        .map(strip_the);
    if let Some(app) = front {
        return SWITCHABLE.contains(&app.as_str()).then_some((app, false));
    }
    let (rest, close) = [("open ", false), ("launch ", false), ("close ", true), ("quit ", true)]
        .iter()
        .find_map(|(p, c)| t.strip_prefix(p).map(|r| (r, *c)))?;
    let app = strip_the(rest);
    SWITCHABLE.contains(&app.as_str()).then_some((app, close))
}

/// Where the window goes. Pure: `work` is the usable area of its screen, `now` its visible rectangle.
fn placed(place: Place, work: Rect, now: Rect) -> Option<Rect> {
    let half = |i: usize| columns(work, 2).get(i).copied();
    let sized = |percent: i32| {
        let fit = |size: i32, least: i32, most: i32| (size * percent / 100).max(least.min(most)).min(most);
        let (w, h) = (fit(now.width(), 400, work.width()), fit(now.height(), 300, work.height()));
        let (cx, cy) = if place == Place::Center {
            ((work.left + work.right) / 2, (work.top + work.bottom) / 2)
        } else {
            ((now.left + now.right) / 2, (now.top + now.bottom) / 2)
        };
        let left = (cx - w / 2).clamp(work.left, work.right - w);
        let top = (cy - h / 2).clamp(work.top, work.bottom - h);
        Rect { left, top, right: left + w, bottom: top + h }
    };
    if work.width() <= 0 || work.height() <= 0 {
        return None;
    }
    match place {
        Place::Left => half(0),
        Place::Right => half(1),
        Place::Center => Some(sized(100)),
        Place::Bigger => Some(sized(120)),
        Place::Smaller => Some(sized(80)),
    }
}

fn sentence(reason: String) -> String {
    let mut c = reason.chars();
    match c.next() {
        Some(f) => format!("{}{}, sir.", f.to_uppercase(), c.as_str()),
        None => "I couldn't do that, sir.".into(),
    }
}

fn refused(out: &Outcome) -> String {
    sentence(router::reason(Action::SwitchWindow, out).unwrap_or_default())
}

/// One chord through the router's gates: a window is in front, it is not protected or running as administrator, and
/// it is still the same window when the key goes out.
fn press(env: &dyn Env, chord: &str, text: bool, secure_field: &dyn Fn() -> bool, cancel: &AtomicBool) -> Result<Foreground, String> {
    let chord = parse_chord(chord).map_err(|e| format!("I couldn't press that, sir: {e}."))?;
    let (fg, identity, t0) = router::front_gates(env).map_err(|o| refused(&o))?;
    if text && SEED.is_no_global(&fg.exe) {
        return Err("That key means something else in a terminal, so I pressed nothing, sir.".into());
    }
    if text && secure_field() {
        return Err("I can't tell that this field is safe to edit, so I pressed nothing, sir.".into());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(refused(&Outcome::Aborted(Abort::Stopped)));
    }
    router::checked_send(env, &fg, identity, t0, &chord, &|| None).map_err(|o| refused(&o))?;
    Ok(fg)
}

/// Look for `seen` for up to `budget_ms`.
fn wait_for(env: &dyn Env, budget_ms: u64, seen: &dyn Fn() -> bool) -> bool {
    let start = env.now_ms();
    loop {
        env.sleep_ms(50);
        if seen() {
            return true;
        }
        if env.now_ms().saturating_sub(start) >= budget_ms {
            return false;
        }
    }
}

fn front_changed(env: &dyn Env, before: isize, budget_ms: u64) -> bool {
    wait_for(env, budget_ms, &|| env.foreground().is_some_and(|now| now.hwnd != before))
}

/// The chord that opens another window of this app; an app whose chord is not known gets none.
fn new_window_chord(exe: &str) -> Option<&'static str> {
    match SEED.family_of(exe)? {
        "browser" | "explorer" => Some("Ctrl+N"),
        "vscode" | "notepad" => Some("Ctrl+Shift+N"),
        _ => None,
    }
}

fn unconfirmed(chord: &str) -> String {
    format!("I pressed {chord}, sir, but I couldn't confirm that it worked.")
}

/// Run a command in the window in front and return what to say. Blocking (up to about 3 s while it checks).
pub(crate) fn run(id: &str, arg: Option<u32>, cancel: &AtomicBool) -> String {
    run_with(id, arg, cancel, &crate::ghost_center::focused_field_is_secure)
}

pub(crate) fn run_with(id: &str, arg: Option<u32>, cancel: &AtomicBool, secure_field: &dyn Fn() -> bool) -> String {
    let env = &crate::shortcuts::exec::WinEnv;
    let Some(command) = COMMANDS.iter().find(|c| c.id == id) else {
        return match Action::from_id(id) {
            Some(action) => run_shortcut(action, arg, cancel, secure_field),
            None => "I don't know that command, sir.".into(),
        };
    };
    let reply = match command.act {
        Act::Place(place) => place_front(env, place),
        Act::Restore => restore_front(env),
        Act::CloseWindow => close_front(env),
        Act::NewWindow => new_window(env, cancel),
        Act::Text(chord) => press(env, chord, true, secure_field, cancel)
            .map(|_| format!("I pressed {chord}, sir.")),
        Act::DeleteWord => delete_word(env, classic_edit_focused(), secure_field, cancel),
        Act::System(chord, proof, done) => system(env, chord, proof, done, cancel),
    };
    let ok = reply.is_ok();
    let line = reply.unwrap_or_else(|e| e);
    tracing::info!("[DESKTOP-KEY] id={id} ok={ok}");
    line
}

/// Classic Windows text boxes ignore Ctrl+Backspace or type a stray character for it, so there the word is selected and
/// then removed. Only there: in Excel the same two keys would clear a cell.
fn delete_word(env: &dyn Env, classic_edit: bool, secure_field: &dyn Fn() -> bool, cancel: &AtomicBool) -> Result<String, String> {
    if !classic_edit {
        return press(env, "Ctrl+Backspace", true, secure_field, cancel).map(|_| "I pressed Ctrl+Backspace, sir.".into());
    }
    let selected_in = press(env, "Ctrl+Shift+Left", true, secure_field, cancel)?;
    if env.foreground().map(|f| f.hwnd) != Some(selected_in.hwnd) {
        return Err("Another window came to the front, so I deleted nothing, sir.".into());
    }
    press(env, "Backspace", true, secure_field, cancel)?;
    Ok("I pressed Ctrl+Shift+Left and Backspace, sir.".into())
}

#[cfg(target_os = "windows")]
fn classic_edit_focused() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
    };
    let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let mut class = [0u16; 32];
    // SAFETY: plain queries; both buffers outlive the calls and carry their own size.
    let n = unsafe {
        if !GetGUIThreadInfo(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()), &mut info).as_bool() {
            return false;
        }
        GetClassNameW(info.hwndFocus, &mut class)
    };
    String::from_utf16_lossy(&class[..n.max(0) as usize]).eq_ignore_ascii_case("edit")
}

#[cfg(not(target_os = "windows"))]
fn classic_edit_focused() -> bool {
    false
}

fn run_shortcut(action: Action, arg: Option<u32>, cancel: &AtomicBool, secure_field: &dyn Fn() -> bool) -> String {
    let edits = matches!(
        action,
        Action::Copy | Action::Paste | Action::Cut | Action::Undo | Action::Redo | Action::SelectAll
    );
    if edits && secure_field() {
        return "I can't tell that this field is safe to edit, so I pressed nothing, sir.".into();
    }
    shortcut_line(action, arg, &crate::shortcuts::exec::do_action_cancelled(action, arg, cancel))
}

fn shortcut_line(action: Action, arg: Option<u32>, out: &Outcome) -> String {
    match out {
        // Nothing to look at for a copy or a save: say what was pressed, not that it worked.
        Outcome::Sent { chord, verified: Verified::NotChecked, .. } => format!("I pressed {chord}, sir."),
        Outcome::Sent { chord, verified: Verified::Unconfirmed, .. } => unconfirmed(chord),
        _ => router::spoken(action, arg, out).unwrap_or_else(|e| e),
    }
}

fn system(env: &dyn Env, chord: &str, proof: Proof, done: &str, cancel: &AtomicBool) -> Result<String, String> {
    let rect = front_rect();
    let since = std::time::SystemTime::now();
    let fg = press(env, chord, false, &|| false, cancel)?;
    let seen = match proof {
        Proof::FrontChanged => front_changed(env, fg.hwnd, 1_500),
        Proof::Moved => rect.is_some() && wait_for(env, 1_500, &|| front_rect().is_some_and(|now| Some(now) != rect)),
        Proof::Screenshot => wait_for(env, 3_000, &|| screenshot_since(since)),
    };
    Ok(if seen { done.to_string() } else { unconfirmed(chord) })
}

fn new_window(env: &dyn Env, cancel: &AtomicBool) -> Result<String, String> {
    let (fg, _, _) = router::front_gates(env).map_err(|o| refused(&o))?;
    let chord = new_window_chord(&fg.exe)
        .ok_or("I don't know how to open a new window in this app, sir.".to_string())?;
    let fg = press(env, chord, false, &|| false, cancel)?;
    // The app may have to start another copy of itself first.
    Ok(if front_changed(env, fg.hwnd, 5_000) { "New window, sir.".into() } else { unconfirmed(chord) })
}

/// The app window in front. The desktop, the taskbar and NEXUS's own windows are not app windows.
fn front_app_window(env: &dyn Env) -> Result<crate::window_tile::TopWin, String> {
    let (fg, _, _) = router::front_gates(env).map_err(|o| refused(&o))?;
    crate::window_tile::list_top_windows()
        .into_iter()
        .find(|w| w.hwnd == fg.hwnd)
        .ok_or("There's no app window in front, sir.".to_string())
}

fn place_front(env: &dyn Env, place: Place) -> Result<String, String> {
    use crate::window_tile::{PlaceResult, RealTileEnv, TileEnv};
    let win = front_app_window(env)?;
    let couldnt = || "I couldn't read where that window is, sir.".to_string();
    let work = crate::window_tile::work_area_of(win.hwnd).ok_or_else(couldnt)?;
    let now = crate::window_tile::visible_rect(win.hwnd).ok_or_else(couldnt)?;
    let target = placed(place, work, now).ok_or_else(couldnt)?;
    if place == Place::Bigger && now.width() >= work.width() && now.height() >= work.height() {
        return Ok("It already fills the screen, sir.".into());
    }
    match RealTileEnv.place(win.hwnd, target) {
        PlaceResult::Placed => Ok(match place {
            Place::Left => "On the left, sir.",
            Place::Right => "On the right, sir.",
            Place::Center => "Centered, sir.",
            Place::Bigger => "Bigger, sir.",
            Place::Smaller => "Smaller, sir.",
        }
        .into()),
        PlaceResult::SkippedGone => Err("That window is gone, sir.".into()),
        PlaceResult::SkippedElevated => Err(refused(&Outcome::Aborted(Abort::Elevated))),
        PlaceResult::Failed(why) => Err(sentence(why)),
        PlaceResult::Unsupported => Err("I can only move windows on Windows, sir.".into()),
    }
}

fn restore_front(env: &dyn Env) -> Result<String, String> {
    let win = front_app_window(env)?;
    match crate::window_tile::restore_maximized(win.hwnd) {
        Some(true) => Ok("Restored, sir.".into()),
        Some(false) => Err("Windows didn't restore it, sir.".into()),
        None => Ok("It isn't maximized, sir.".into()),
    }
}

fn close_front(env: &dyn Env) -> Result<String, String> {
    use crate::window_tile::{RealTileEnv, TileEnv};
    let win = front_app_window(env)?;
    crate::window_tile::ask_to_close(&win);
    if wait_for(env, 2_000, &|| !RealTileEnv.exists(win.hwnd)) {
        Ok("Closed that window, sir.".into())
    } else {
        Err("I asked it to close, sir, but it's still open. It may be asking whether to save.".into())
    }
}

#[cfg(target_os = "windows")]
fn front_rect() -> Option<(i32, i32, i32, i32)> {
    crate::browser_url::foreground_window_rect()
}

#[cfg(not(target_os = "windows"))]
fn front_rect() -> Option<(i32, i32, i32, i32)> {
    None
}

/// Did a picture appear in Pictures\Screenshots since `since`?
fn screenshot_since(since: std::time::SystemTime) -> bool {
    let Some(dir) = dirs_next::picture_dir().map(|p| p.join("Screenshots")) else {
        return false;
    };
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= since))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::keys::Chord;
    use std::cell::{Cell, RefCell};

    #[test]
    fn every_chord_parses_and_no_phrase_is_claimed_twice() {
        let mut seen = std::collections::HashMap::new();
        for c in COMMANDS {
            if let Act::System(chord, _, _) | Act::Text(chord) = c.act {
                parse_chord(chord).unwrap_or_else(|e| panic!("{}: {e}", c.id));
            }
            assert!(Action::from_id(c.id).is_none() || c.id == "switch_window", "{} hides a router action", c.id);
            for p in c.phrases {
                assert_eq!(clean(p), **p, "a phrase must be written the way `clean` leaves it");
                assert!(seen.insert(*p, c.id).is_none(), "'{p}' is listed twice");
            }
        }
    }

    #[test]
    fn everyday_sentences_reach_the_right_command() {
        for (said, id) in [
            ("Snap this window to the left.", "snap_left"),
            ("can you move this window to the right half please", "snap_right"),
            ("centre this window", "center_window"),
            ("Nexus, close this window", "close_window"),
            ("minimise all windows", "show_desktop"),
            ("open a new window", "new_window"),
            ("take a screenshot", "screenshot"),
            ("go to the previous window", "switch_window"),
            ("scroll to the bottom", "page_bottom"),
            ("delete the last word", "delete_word"),
            ("make it bold", "bold"),
        ] {
            assert_eq!(parse(said), Some(id), "{said}");
        }
    }

    #[test]
    fn a_longer_sentence_is_never_a_key() {
        for said in [
            "close the window when the meeting ends",
            "he said to take a screenshot of the error and send it",
            "why did you close this window",
            "the end of the line is near",
            "delete the last word document",
            "open a new window in the kitchen",
            "",
        ] {
            assert_eq!(parse(said), None, "{said}");
        }
    }

    #[test]
    fn british_spelling_and_polite_words_minimize_too() {
        for said in ["minimise this", "Minimize the current window please.", "could you minimise the window"] {
            assert_eq!(min_max_label(said), Some("system_minimize_window"), "{said}");
        }
        assert_eq!(min_max_label("maximise"), Some("system_maximize_window"));
        assert_eq!(min_max_label("minimize the risk"), None);
    }

    #[test]
    fn ghost_shortcuts_are_understood_outside_ghost_mode() {
        assert_eq!(parse_shortcut("next tab"), Some((Action::NextTab, None)));
        assert_eq!(parse_shortcut("please copy this"), Some((Action::Copy, None)));
        assert_eq!(parse_shortcut("refresh the page"), Some((Action::Refresh, None)));
        assert_eq!(parse_shortcut("go to tab 3"), Some((Action::GotoTab, Some(3))));
        for said in ["back", "forward", "find", "click save", "copy this to my friend"] {
            assert_eq!(parse_shortcut(said), None, "{said}");
        }
    }

    #[test]
    fn only_known_apps_are_switched_to() {
        assert_eq!(parse_app("switch to chrome"), Some(("chrome".into(), false)));
        assert_eq!(parse_app("bring Chrome to the front"), Some(("chrome".into(), false)));
        assert_eq!(parse_app("focus on VS Code"), Some(("vs code".into(), false)));
        assert_eq!(parse_app("can you open calculator"), Some(("calculator".into(), false)));
        assert_eq!(parse_app("can you close the calculator app?"), Some(("calculator".into(), true)));
        for said in ["switch to hindi", "switch to friend mode", "focus on the deadline", "can you open the door"] {
            assert_eq!(parse_app(said), None, "{said}");
        }
    }

    /// Where the whole parser sends a sentence: the label and, for this module, the command id.
    fn routed(said: &str) -> String {
        use crate::intent_parser::{intent_to_label, parse_deterministic, ParsedIntent};
        match parse_deterministic(said).map(|r| r.intent) {
            Some(ParsedIntent::NluResult { intent, slots, .. }) if intent == LABEL => slots["id"].as_str().unwrap_or("").into(),
            Some(ParsedIntent::NluResult { intent, .. }) => intent,
            Some(other) => intent_to_label(&other).into(),
            None => "none".into(),
        }
    }

    #[test]
    fn the_parser_sends_window_sentences_here_and_leaves_the_rest_alone() {
        for (said, to) in [
            // Read as an app called "this window", "desktop" or "a new window" before.
            ("close this window", "close_window"),
            ("show desktop", "show_desktop"),
            ("open a new window", "new_window"),
            ("nexus scroll down", "scroll_down"),
            // Older meanings keep their owner.
            ("undo that", "file_undo"),
            ("new tab", "browser_new_tab"),
            ("close notepad", "close_app"),
            ("open notepad", "open_app"),
            ("pause", "media_play_pause"),
        ] {
            assert_eq!(routed(said), to, "{said}");
        }
        assert!(crate::center::supported_nlu_label(LABEL), "the policy gate lets the command through");
    }

    const WORK: Rect = Rect { left: 1920, top: 0, right: 3840, bottom: 1040 };

    #[test]
    fn halves_fill_the_screen_the_window_is_on() {
        let now = Rect { left: 2000, top: 100, right: 2800, bottom: 700 };
        assert_eq!(placed(Place::Left, WORK, now), Some(Rect { left: 1920, top: 0, right: 2880, bottom: 1040 }));
        assert_eq!(placed(Place::Right, WORK, now), Some(Rect { left: 2880, top: 0, right: 3840, bottom: 1040 }));
    }

    #[test]
    fn a_resized_window_never_leaves_its_screen() {
        for now in [
            Rect { left: 1920, top: 0, right: 2500, bottom: 500 },
            Rect { left: 3400, top: 700, right: 3840, bottom: 1040 },
            WORK,
            Rect { left: 1000, top: -400, right: 5000, bottom: 2000 },
        ] {
            for p in [Place::Center, Place::Bigger, Place::Smaller] {
                let r = placed(p, WORK, now).unwrap();
                assert!(r.left >= WORK.left && r.right <= WORK.right && r.top >= WORK.top && r.bottom <= WORK.bottom, "{p:?} {now:?} -> {r:?}");
                assert!(r.width() >= 400 && r.height() >= 300, "{p:?} -> {r:?}");
            }
        }
        assert_eq!(placed(Place::Bigger, Rect { left: 0, top: 0, right: 0, bottom: 0 }, WORK), None);
    }

    struct Fake {
        fronts: RefCell<Vec<Foreground>>,
        sent: RefCell<Vec<String>>,
        clock: Cell<u64>,
        protected: bool,
    }

    fn win(exe: &str, hwnd: isize) -> Foreground {
        Foreground { exe: exe.into(), title: String::new(), hwnd, elevated: false }
    }

    /// `after` comes to the front once a key was sent.
    fn fake(before: Foreground, after: Foreground) -> Fake {
        Fake { fronts: RefCell::new(vec![before, after]), sent: RefCell::default(), clock: Cell::new(0), protected: false }
    }

    impl Env for Fake {
        fn foreground(&self) -> Option<Foreground> {
            let i = usize::from(!self.sent.borrow().is_empty());
            self.fronts.borrow().get(i).cloned()
        }
        fn send(&self, chord: &Chord) -> Result<(), String> {
            self.sent.borrow_mut().push(chord.display());
            Ok(())
        }
        fn sleep_ms(&self, ms: u64) {
            self.clock.set(self.clock.get() + ms);
        }
        fn now_ms(&self) -> u64 {
            self.clock.get()
        }
        fn stop_requested(&self) -> bool {
            false
        }
        fn self_elevated(&self) -> bool {
            false
        }
        fn is_protected(&self, _: &str, _: &str) -> bool {
            self.protected
        }
    }

    fn go() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn success_is_claimed_only_when_another_window_came_forward() {
        let e = fake(win("chrome.exe", 1), win("notepad.exe", 2));
        assert_eq!(system(&e, "Alt+Tab", Proof::FrontChanged, "Switched, sir.", &go()), Ok("Switched, sir.".into()));
        let e = fake(win("chrome.exe", 1), win("chrome.exe", 1));
        let line = system(&e, "Alt+Tab", Proof::FrontChanged, "Switched, sir.", &go()).unwrap();
        assert!(line.contains("couldn't confirm"), "{line}");
        assert_eq!(*e.sent.borrow(), vec!["Alt+Tab"], "never pressed twice");
    }

    #[test]
    fn a_word_is_selected_first_only_in_a_classic_text_box() {
        let e = fake(win("notepad.exe", 1), win("notepad.exe", 1));
        delete_word(&e, true, &|| false, &go()).unwrap();
        assert_eq!(*e.sent.borrow(), ["Ctrl+Shift+Left", "Backspace"]);
        let e = fake(win("excel.exe", 1), win("excel.exe", 1));
        delete_word(&e, false, &|| false, &go()).unwrap();
        assert_eq!(*e.sent.borrow(), ["Ctrl+Backspace"]);
        let e = fake(win("notepad.exe", 1), win("outlook.exe", 2));
        assert!(delete_word(&e, true, &|| false, &go()).is_err());
        assert_eq!(*e.sent.borrow(), ["Ctrl+Shift+Left"], "nothing is deleted in the window that jumped in front");
    }

    #[test]
    fn terminals_password_fields_and_protected_windows_get_no_key() {
        let e = fake(win("windowsterminal.exe", 1), win("windowsterminal.exe", 1));
        assert!(press(&e, "Ctrl+Backspace", true, &|| false, &go()).is_err());
        assert!(e.sent.borrow().is_empty());

        let e = fake(win("chrome.exe", 1), win("chrome.exe", 1));
        assert!(press(&e, "Ctrl+Backspace", true, &|| true, &go()).is_err());
        assert!(press(&e, "Ctrl+Backspace", true, &|| false, &AtomicBool::new(true)).is_err(), "a stop wins");
        assert!(e.sent.borrow().is_empty());

        let mut e = fake(win("keepass.exe", 1), win("keepass.exe", 1));
        e.protected = true;
        assert!(press(&e, "Win+D", false, &|| false, &go()).is_err());
        assert!(e.sent.borrow().is_empty());
    }

    #[test]
    fn a_new_window_uses_the_chord_of_the_app_in_front() {
        for (exe, chord) in [("chrome.exe", "Ctrl+N"), ("code.exe", "Ctrl+Shift+N")] {
            let e = fake(win(exe, 1), win(exe, 2));
            assert_eq!(new_window(&e, &go()), Ok("New window, sir.".into()));
            assert_eq!(*e.sent.borrow(), vec![chord]);
        }
        let e = fake(win("winword.exe", 1), win("winword.exe", 2));
        assert!(new_window(&e, &go()).is_err());
        assert!(e.sent.borrow().is_empty());
    }

    #[test]
    fn an_unchecked_shortcut_says_what_was_pressed() {
        let sent = |verified| Outcome::Sent { chord: "Ctrl+C".into(), scope: crate::shortcuts::map::Scope::Global, verified, ms: 1 };
        assert_eq!(shortcut_line(Action::Copy, None, &sent(Verified::NotChecked)), "I pressed Ctrl+C, sir.");
        assert!(shortcut_line(Action::NewTab, None, &sent(Verified::Unconfirmed)).contains("couldn't confirm"));
        assert_eq!(shortcut_line(Action::NewTab, None, &sent(Verified::Yes)), "New tab sir.");
    }
}
