//! The Windows side: find the app's window, move it behind, read it, give the focus back.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uiautomation::controls::ControlType;
use uiautomation::patterns::{UIInvokePattern, UITextPattern, UIValuePattern};
use uiautomation::types::{Handle, TreeScope, UIProperty};
use uiautomation::{UIAutomation, UIElement};

use crate::rules::{self, yes_no, Area, Control, Kind};

mod os {
    #![allow(non_snake_case)]
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Placement {
        pub length: u32,
        pub flags: u32,
        pub show: u32,
        pub min: Point,
        pub max: Point,
        pub normal: Rect,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Monitor {
        pub size: u32,
        pub whole: Rect,
        pub work: Rect,
        pub flags: u32,
    }
    pub type EnumProc = unsafe extern "system" fn(isize, isize) -> i32;
    #[link(name = "user32")]
    extern "system" {
        pub fn EnumWindows(f: EnumProc, l: isize) -> i32;
        pub fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
        pub fn IsWindow(h: isize) -> i32;
        pub fn IsWindowVisible(h: isize) -> i32;
        pub fn IsIconic(h: isize) -> i32;
        pub fn GetWindowRect(h: isize, r: *mut Rect) -> i32;
        pub fn GetWindowTextW(h: isize, s: *mut u16, n: i32) -> i32;
        pub fn GetClassNameW(h: isize, s: *mut u16, n: i32) -> i32;
        pub fn GetForegroundWindow() -> isize;
        pub fn SetForegroundWindow(h: isize) -> i32;
        pub fn AttachThreadInput(a: u32, b: u32, on: i32) -> i32;
        pub fn ShowWindowAsync(h: isize, show: i32) -> i32;
        pub fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
        pub fn GetWindowPlacement(h: isize, p: *mut Placement) -> i32;
        pub fn SetWindowPlacement(h: isize, p: *const Placement) -> i32;
        pub fn GetCursorPos(p: *mut Point) -> i32;
        pub fn GetSystemMetrics(i: i32) -> i32;
        pub fn MonitorFromPoint(p: Point, flags: u32) -> isize;
        pub fn GetMonitorInfoW(m: isize, i: *mut Monitor) -> i32;
        pub fn SetProcessDpiAwarenessContext(c: isize) -> i32;
        pub fn PostMessageW(h: isize, msg: u32, w: usize, l: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetCurrentThreadId() -> u32;
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        pub fn CloseHandle(h: isize) -> i32;
        pub fn QueryFullProcessImageNameW(p: isize, flags: u32, s: *mut u16, n: *mut u32) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        pub fn ShellExecuteW(h: isize, op: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> isize;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        pub fn DwmGetWindowAttribute(h: isize, a: u32, out: *mut std::ffi::c_void, size: u32) -> i32;
    }
}

const SW_SHOWNORMAL: i32 = 1;
const SW_MAXIMIZE: i32 = 3;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_SHOWMINNOACTIVE: i32 = 7;
const HWND_BOTTOM: isize = 1;
const HWND_TOPMOST: isize = -1;
const HWND_NOTOPMOST: isize = -2;
const NO_MOVE_SIZE_ACTIVATE: u32 = 0x0001 | 0x0002 | 0x0010;
const WM_CLOSE: u32 = 0x0010;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn text_of(f: impl Fn(*mut u16, i32) -> i32) -> String {
    let mut b = [0u16; 512];
    let n = f(b.as_mut_ptr(), b.len() as i32).clamp(0, 512) as usize;
    String::from_utf16_lossy(&b[..n])
}

fn title(h: isize) -> String {
    text_of(|p, n| unsafe { os::GetWindowTextW(h, p, n) })
}

fn class(h: isize) -> String {
    text_of(|p, n| unsafe { os::GetClassNameW(h, p, n) })
}

fn area(h: isize) -> Area {
    let mut r = os::Rect::default();
    unsafe { os::GetWindowRect(h, &mut r) };
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn exe(h: isize) -> String {
    unsafe {
        let mut pid = 0;
        os::GetWindowThreadProcessId(h, &mut pid);
        let p = os::OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if p == 0 {
            return String::new();
        }
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = os::QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
        os::CloseHandle(p);
        if ok == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&b[..n as usize]).rsplit('\\').next().unwrap_or("").to_lowercase()
    }
}

fn front() -> isize {
    unsafe { os::GetForegroundWindow() }
}

fn minimised(h: isize) -> bool {
    unsafe { os::IsIconic(h) != 0 }
}

/// Every window a person could see: visible, titled, not hidden by Windows itself, not a sliver.
fn windows() -> Vec<isize> {
    unsafe extern "system" fn add(h: isize, l: isize) -> i32 {
        (*(l as *mut Vec<isize>)).push(h);
        1
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe { os::EnumWindows(add, &mut all as *mut Vec<isize> as isize) };
    all.retain(|&h| {
        let mut cloaked = 0u32;
        unsafe { os::DwmGetWindowAttribute(h, 14, (&mut cloaked as *mut u32).cast(), 4) };
        let a = area(h);
        let shown = unsafe { os::IsWindowVisible(h) != 0 } && cloaked == 0 && !title(h).is_empty();
        shown && (minimised(h) || (a.right - a.left > 200 && a.bottom - a.top > 150))
    });
    all
}

#[derive(Clone, Copy)]
struct App {
    name: &'static str,
    exe: &'static str,
    title: &'static str,
}

const SPOTIFY: App = App { name: "Spotify", exe: "spotify.exe", title: "" };
const WHATSAPP: App = App { name: "WhatsApp", exe: "whatsapp", title: "WhatsApp" };
const PAGE_TITLE: &str = "NEXUS background check page";
const PAGE: App = App { name: "Test page in Edge", exe: "msedge.exe", title: PAGE_TITLE };

impl App {
    fn is(&self, h: isize) -> bool {
        let e = exe(h);
        let of_app = e.starts_with(self.exe) && (self.exe != PAGE.exe || title(h).contains(self.title));
        // older WhatsApp versions live in a frame that belongs to Windows
        of_app || (e == "applicationframehost.exe" && !self.title.is_empty() && title(h).trim() == self.title)
    }
    /// Its largest window (a mini player is a window too).
    fn window(&self) -> Option<isize> {
        let size = |h: isize| {
            let a = area(h);
            i64::from(a.right - a.left) * i64::from(a.bottom - a.top)
        };
        let of_app: Vec<isize> = windows().into_iter().filter(|&h| self.is(h)).collect();
        of_app.iter().copied().filter(|&h| !minimised(h)).max_by_key(|&h| size(h)).or_else(|| of_app.first().copied())
    }
}

fn send_behind(h: isize) {
    unsafe {
        if minimised(h) {
            os::ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            std::thread::sleep(Duration::from_millis(400));
        }
        os::SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, NO_MOVE_SIZE_ACTIVATE);
    }
}

/// Pushes the window over the right edge of the screen until only a strip of it shows, above the others, without giving
/// it the keyboard. Chromium stops updating a window that is covered completely; a strip is enough to keep it going. It stays
/// on top, or the user's full-size window covers it again with the next click; `send_behind` and `PutBack` end that.
fn show_strip(h: isize) {
    const STRIP: i32 = 4;
    unsafe {
        if minimised(h) {
            os::ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            std::thread::sleep(Duration::from_millis(400));
        }
        let edge = os::GetSystemMetrics(76) + os::GetSystemMetrics(78); // right end of all screens together
        let mut m = os::Monitor { size: std::mem::size_of::<os::Monitor>() as u32, ..Default::default() };
        os::GetMonitorInfoW(os::MonitorFromPoint(os::Point { x: edge - 1, y: 0 }, 2), &mut m);
        // a window reaches a few invisible pixels past what is drawn
        let mut drawn = os::Rect::default();
        let border = if os::DwmGetWindowAttribute(h, 9, (&mut drawn as *mut os::Rect).cast(), 16) == 0 { (drawn.left - area(h).left).clamp(0, 30) } else { 0 };
        os::SetWindowPos(h, HWND_TOPMOST, edge - STRIP - border, m.work.top + 40, 0, 0, 0x0001 | 0x0010);
        if trial() != "hide" {
            order(h);
        }
    }
}

/// Out of the topmost windows and in again: the change of order makes Chromium look again at what is covered.
fn order(h: isize) {
    for z in [HWND_NOTOPMOST, HWND_TOPMOST] {
        unsafe { os::SetWindowPos(h, z, 0, 0, 0, 0, NO_MOVE_SIZE_ACTIVATE) };
    }
}

/// The way NEXUS gives the focus back (`app_registry::focus_window`).
fn focus(h: isize) {
    unsafe {
        let there = os::GetWindowThreadProcessId(front(), std::ptr::null_mut());
        let here = os::GetCurrentThreadId();
        let joined = there != 0 && there != here && os::AttachThreadInput(here, there, 1) != 0;
        os::SetForegroundWindow(h);
        if joined {
            os::AttachThreadInput(here, there, 0);
        }
    }
}

fn open(target: &str, args: &str, show: i32) -> bool {
    let (op, target, args) = (wide("open"), wide(target), wide(args));
    unsafe { os::ShellExecuteW(0, op.as_ptr(), target.as_ptr(), args.as_ptr(), std::ptr::null(), show) > 32 }
}

/// Puts the window back the way it was, except that it stays behind the one in use.
struct PutBack {
    window: isize,
    placement: os::Placement,
    user: isize,
}

impl PutBack {
    fn new(window: isize, user: isize) -> Self {
        let mut placement = os::Placement { length: std::mem::size_of::<os::Placement>() as u32, ..Default::default() };
        unsafe { os::GetWindowPlacement(window, &mut placement) };
        PutBack { window, placement, user }
    }
}

impl Drop for PutBack {
    fn drop(&mut self) {
        unsafe {
            if os::IsWindow(self.window) == 0 {
                return;
            }
            os::SetWindowPos(self.window, HWND_NOTOPMOST, 0, 0, 0, 0, NO_MOVE_SIZE_ACTIVATE);
            let was_minimised = self.placement.show == 2;
            let mut p = self.placement;
            p.show = if was_minimised { SW_SHOWMINNOACTIVE as u32 } else if p.show == SW_MAXIMIZE as u32 { p.show } else { SW_SHOWNOACTIVATE as u32 };
            if p.show == SW_MAXIMIZE as u32 {
                // out of the strip first; a window that is already full size would stay where it is
                os::SetWindowPlacement(self.window, &os::Placement { show: SW_SHOWNOACTIVATE as u32, ..p });
            }
            os::SetWindowPlacement(self.window, &p);
            if !was_minimised {
                os::SetWindowPos(self.window, HWND_BOTTOM, 0, 0, 0, 0, NO_MOVE_SIZE_ACTIVATE);
            }
            std::thread::sleep(Duration::from_millis(200));
            if front() != self.user {
                focus(self.user);
            }
        }
    }
}

/// Looks every 10 ms at which window has the keyboard.
struct Watch {
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Taken>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default, Clone, Copy)]
struct Taken {
    times: u32,
    away: Duration,
}

impl Watch {
    fn start(user: isize) -> Watch {
        let (stop, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Taken::default())));
        let (s, t) = (stop.clone(), seen.clone());
        let thread = std::thread::spawn(move || {
            let (mut was_away, mut last) = (false, Instant::now());
            while !s.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let now = front();
                let away = now != user && now != 0;
                let mut t = t.lock().unwrap();
                t.times += u32::from(away && !was_away);
                if away {
                    t.away += last.elapsed();
                }
                (was_away, last) = (away, Instant::now());
            }
        });
        Watch { stop, seen, thread: Some(thread) }
    }
    fn end(mut self) -> Taken {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let seen = *self.seen.lock().unwrap();
        seen
    }
}

impl std::fmt::Display for Taken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.times {
            0 => write!(f, "never left your window"),
            n => write!(f, "taken {n} time(s), {} ms in all", self.away.as_millis()),
        }
    }
}

struct Seen {
    controls: Vec<Control>,
    elements: Vec<UIElement>,
    took: Duration,
}

struct Reader {
    a: UIAutomation,
}

impl Reader {
    fn new() -> Result<Reader, String> {
        UIAutomation::new().or_else(|_| UIAutomation::new_direct()).map(|a| Reader { a }).map_err(|e| e.to_string())
    }

    fn read(&self, h: isize) -> Result<Seen, String> {
        self.try_read(h).map_err(|e| e.to_string())
    }

    fn try_read(&self, h: isize) -> uiautomation::Result<Seen> {
        let start = Instant::now();
        let cache = self.a.create_cache_request()?;
        for p in [
            UIProperty::Name, UIProperty::ControlType, UIProperty::BoundingRectangle, UIProperty::IsEnabled, UIProperty::IsOffscreen,
            UIProperty::IsPassword, UIProperty::IsInvokePatternAvailable, UIProperty::IsTogglePatternAvailable, UIProperty::IsValuePatternAvailable,
        ] {
            cache.add_property(p)?;
        }
        let root = self.a.element_from_handle(Handle::from(h))?;
        let elements = root.find_all_build_cache(TreeScope::Descendants, &self.a.create_true_condition()?, &cache)?;
        let has = |e: &UIElement, p| e.get_cached_property_value(p).ok().and_then(|v| TryInto::<bool>::try_into(v).ok()).unwrap_or(false);
        let controls = elements.iter().map(|e| {
            let kind = match e.get_cached_control_type() {
                Ok(ControlType::Button | ControlType::SplitButton) => Kind::Button,
                Ok(ControlType::Edit) => Kind::Box,
                _ => Kind::Other,
            };
            let secret = e.is_cached_password().unwrap_or(true);
            let r = e.get_cached_bounding_rectangle().ok();
            Control {
                kind,
                name: e.get_cached_name().unwrap_or_default(),
                text: if kind == Kind::Box && !secret { box_text(e) } else { String::new() },
                area: r.map(|r| Area { left: r.get_left(), top: r.get_top(), right: r.get_right(), bottom: r.get_bottom() }).unwrap_or_default(),
                enabled: e.is_cached_enabled().unwrap_or(false),
                offscreen: e.is_cached_offscreen().unwrap_or(false),
                pressable: has(e, UIProperty::IsInvokePatternAvailable) || has(e, UIProperty::IsTogglePatternAvailable),
                fillable: has(e, UIProperty::IsValuePatternAvailable) && !secret,
            }
        }).collect();
        Ok(Seen { controls, elements, took: start.elapsed() })
    }

    /// Chromium builds its tree only once somebody asks, so read until the number of controls stands still.
    fn read_full(&self, h: isize, longest: Duration) -> Result<(Seen, usize, Duration), String> {
        let start = Instant::now();
        let mut seen = self.read(h)?;
        let first = seen.controls.len();
        let mut same = 0;
        while same < 2 && start.elapsed() < longest {
            std::thread::sleep(Duration::from_millis(500));
            let next = self.read(h)?;
            same = if next.controls.len() == seen.controls.len() && next.controls.len() > 15 { same + 1 } else { 0 };
            seen = next;
        }
        Ok((seen, first, start.elapsed()))
    }
}

/// What stands in a box, by either of the two ways a box can tell.
fn box_text(e: &UIElement) -> String {
    let by_value = e.get_pattern::<UIValuePattern>().ok().and_then(|p| p.get_value().ok()).unwrap_or_default();
    if !by_value.trim().is_empty() {
        return by_value;
    }
    let range = e.get_pattern::<UITextPattern>().ok().and_then(|p| p.get_document_range().ok());
    range.and_then(|r| r.get_text(400).ok()).unwrap_or_default()
}

struct Report(String);

impl Report {
    fn line(&mut self, s: impl AsRef<str>) {
        println!("{}", s.as_ref());
        self.0.push_str(s.as_ref());
        self.0.push_str("\r\n");
    }
    fn save(&self) {
        let path = std::env::temp_dir().join("nexus-background-check.txt");
        match std::fs::write(&path, &self.0) {
            Ok(()) => println!("\nSaved in {}", path.display()),
            Err(e) => println!("\nThe report could not be saved ({e}); copy it from here."),
        }
    }
}

fn describe(r: &mut Report, state: &str, h: isize, user: isize, read: &Result<(Seen, usize, Duration), String>) {
    let hidden = area(user).covers(&area(h));
    let state = if state == "behind" && !hidden { "behind (partly visible)" } else { state };
    match read {
        Err(e) => r.line(format!("  {state}: could not be read ({e})")),
        Ok((seen, first, whole)) => {
            let s = rules::summary(&seen.controls);
            r.line(format!(
                "  {state}: {} controls (first look {first}, complete after {} ms, one look {} ms); buttons {}, with a name {}, pressable {}, \
                 off screen {}; boxes {}, fillable {}",
                s.controls, whole.as_millis(), seen.took.as_millis(), s.buttons, s.named_buttons, s.pressable_buttons, s.offscreen_buttons, s.boxes, s.fillable_boxes
            ));
            if !s.labels.is_empty() {
                r.line(format!("    known names: {}", s.labels.into_iter().collect::<Vec<_>>().join(", ")));
            }
        }
    }
}

/// Reads the app as it is, behind, and minimised, and puts it back.
fn look(r: &mut Report, reader: &Reader, app: &App, user: isize, may_move: bool) {
    r.line(format!("\n{}", app.name));
    let Some(h) = app.window() else {
        r.line("  no window found (not started, or only beside the clock)");
        return;
    };
    let now = if minimised(h) { "minimised" } else if h == user { "in front" } else { "as it is now" };
    r.line(format!("  window kind: {}", class(h)));
    describe(r, now, h, user, &reader.read_full(h, Duration::from_secs(20)));
    if !may_move || h == user {
        return;
    }
    let watch = Watch::start(user);
    {
        let _back = PutBack::new(h, user);
        send_behind(h);
        std::thread::sleep(Duration::from_millis(1200));
        describe(r, "behind", h, user, &reader.read_full(h, Duration::from_secs(8)));
        show_strip(h);
        std::thread::sleep(Duration::from_millis(1200));
        describe(r, "only a strip showing", h, user, &reader.read_full(h, Duration::from_secs(8)));
        unsafe { os::ShowWindowAsync(h, SW_SHOWMINNOACTIVE) };
        std::thread::sleep(Duration::from_millis(1200));
        describe(r, "minimised", h, user, &reader.read_full(h, Duration::from_secs(8)));
    }
    r.line(format!("  the keyboard while this went on: {}", watch.end()));
}

#[derive(Debug, Default)]
struct Sent {
    text_in_box: bool,
    own_chat: bool,
    send_found: bool,
    pressed: bool,
    left_the_box: bool,
}

/// Opens the link with the text, checks box, chat and button from behind, and presses Send only after `confirm`.
fn message(r: &mut Report, reader: &Reader, app: &App, user: isize, number: &str, text: &str, link: impl Fn() -> bool, confirm: impl Fn() -> bool) -> Sent {
    let mut out = Sent::default();
    r.line(format!("\n{}: a message to yourself", app.name));
    let mut back = app.window().map(|h| PutBack::new(h, user));
    let start = Instant::now();
    let mut watch = Some(Watch::start(user));
    if !link() {
        r.line("  the link could not be opened");
        return out;
    }
    // Give the keyboard back as soon as it is taken, and look for the text meanwhile: 10 s covered, then as a strip.
    let mut found = None;
    let mut strip_since: Option<Instant> = None;
    let mut tries = 0;
    let mut next_look = start + Duration::from_millis(500);
    let mut given_back = 0; // not for ever: the owner may have changed windows
    while found.is_none() && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(20));
        if front() != user && given_back < 25 {
            focus(user);
            given_back += 1;
        }
        if Instant::now() < next_look {
            continue;
        }
        if let Some(h) = app.window() {
            if back.is_none() {
                back = Some(PutBack::new(h, user));
            }
            if strip_since.is_none() && start.elapsed() > Duration::from_secs(10) {
                show_strip(h);
                strip_since = Some(Instant::now());
            }
            if let Some(t) = strip_since {
                let second = t.elapsed().as_millis() / 1000;
                if second > tries {
                    tries = second;
                    TRIES.store(second as u32, Ordering::Relaxed);
                    if trial() != "hide" {
                        order(h);
                    }
                    if trial() == "hide" || (trial() == "both" && second >= 2) {
                        unsafe {
                            os::ShowWindowAsync(h, 0);
                            std::thread::sleep(Duration::from_millis(150));
                            os::ShowWindowAsync(h, 8); // SW_SHOWNA
                            std::thread::sleep(Duration::from_millis(150));
                        }
                        show_strip(h);
                    }
                }
            }
            let seen = reader.read(h);
            found = seen.is_ok_and(|s| rules::box_with(&s.controls, text).is_some()).then_some(h);
        }
        next_look = Instant::now() + Duration::from_millis(200);
    }
    r.line(format!("  the keyboard while the link opened: {}", watch.take().map(Watch::end).unwrap_or_default()));
    let Some(h) = found else {
        r.line("  the text did not appear in a box that can be read (30 s). Nothing was pressed. If you see it in the app, delete it there.");
        return out;
    };
    out.text_in_box = true;
    match strip_since {
        None => {
            let covered = if area(user).covers(&area(h)) { "covered by your window" } else { "partly visible" };
            r.line(format!("  text in the message box: yes, {covered}, after {} ms", start.elapsed().as_millis()));
            send_behind(h);
        }
        Some(t) => r.line(format!("  text in the message box: not in 10 s while covered; yes with a strip showing, after {} ms", t.elapsed().as_millis())),
    }
    std::thread::sleep(Duration::from_millis(1200));

    // box, chat and button, all from one look
    let check = |out: &mut Sent| -> Option<UIElement> {
        let mut seen = reader.read(h).ok()?;
        let b = rules::box_with(&seen.controls, text)?;
        out.own_chat = rules::is_own_chat(&seen.controls, b, area(h), number);
        let send = rules::send_button(&seen.controls, b);
        out.send_found = send.is_some();
        send.filter(|_| out.own_chat).map(|i| seen.elements.swap_remove(i))
    };
    let ready = check(&mut out).is_some();
    r.line(format!("  the top of the chat says it is your own: {}", yes_no(out.own_chat)));
    r.line(format!("  a Send button beside the box: {}", yes_no(out.send_found)));
    if !ready || !confirm() {
        r.line("  Send was not pressed. The test text is still in the box; delete it there.");
        return out;
    }
    let watch = Watch::start(user);
    // look again right before pressing: minutes may have passed at the question
    let Some(send) = check(&mut out) else {
        r.line("  the chat changed in the meantime. Send was not pressed.");
        return out;
    };
    if let Err(e) = send.get_pattern::<UIInvokePattern>().and_then(|p| p.invoke()) {
        r.line(format!("  Send could not be pressed from behind: {e}"));
        return out;
    }
    out.pressed = true;
    let pressed = Instant::now();
    let mut strip_after = false;
    if front() != user {
        focus(user); // pressing a button can bring the app forward
    }
    while !out.left_the_box && pressed.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(150));
        if strip_since.is_none() && !strip_after && pressed.elapsed() > Duration::from_secs(4) {
            show_strip(h);
            strip_after = true;
        }
        out.left_the_box = reader.read(h).is_ok_and(|s| {
            s.controls.iter().any(|c| c.kind == Kind::Box) && s.controls.iter().all(|c| c.kind != Kind::Box || !c.text.contains(text))
        });
    }
    let how = if strip_after { ", seen only with a strip showing" } else { "" };
    r.line(format!("  Send pressed without the keyboard; the text left the box: {} ({} ms{how})", yes_no(out.left_the_box), pressed.elapsed().as_millis()));
    r.line(format!("  the keyboard while sending: {}", watch.end()));
    out
}

fn ask(question: &str) -> String {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    let _ = std::io::stdin().read_line(&mut s);
    s.trim().to_lowercase()
}

fn test_text() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("NEXUS test {:06}", t % 1_000_000)
}

fn mouse() -> (i32, i32) {
    let mut p = os::Point::default();
    unsafe { os::GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn run(args: &[String]) -> i32 {
    unsafe { os::SetProcessDpiAwarenessContext(-4) }; // real pixels, as the accessibility tree has them
    let mut r = Report(String::new());
    let reader = match Reader::new() {
        Ok(a) => a,
        Err(e) => {
            println!("Windows' accessibility did not start: {e}");
            return 1;
        }
    };
    if args.iter().any(|a| a == "--self-test") {
        return self_test(&mut r, &reader);
    }
    println!("What can NEXUS do in other apps while they are behind your window?\n");
    println!("1. Open Spotify and WhatsApp.");
    println!("2. Make THIS window full size, so that it covers them.");
    println!("3. The check then puts each of them behind this window, minimises it for a moment, and puts it back.");
    println!("It does not use your mouse or keyboard, plays nothing, and writes down no names, chats or songs.\n");
    if ask("Ready? Type y and press Enter:") != "y" {
        println!("Nothing was done.");
        return 0;
    }
    let user = front();
    r.line(format!("NEXUS background check {}", env!("CARGO_PKG_VERSION")));
    for app in [SPOTIFY, WHATSAPP] {
        look(&mut r, &reader, &app, user, true);
    }
    println!("\nThe last part sends ONE message in WhatsApp to yourself.");
    println!("Your number is used for the link only. It is not written into the report.");
    let number = ask("Your own number with country code (or just Enter to skip):");
    match rules::phone(&number) {
        None => r.line("\nWhatsApp message: skipped"),
        Some(number) => {
            let text = test_text();
            message(&mut r, &reader, &WHATSAPP, user, &number, &text, || open(&rules::whatsapp_link(&number, &text), "", SW_SHOWNORMAL), || {
                ask("  Ready to send it in your own chat. Type yes to send:") == "yes"
            });
        }
    }
    r.save();
    ask("Press Enter to close.");
    0
}

// ---- Self-test: the same steps against a page of its own, on a computer without WhatsApp ----

const PAGE_HTML: &str = include_str!("page.html");

fn wait_for<T>(longest: Duration, f: impl Fn() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if start.elapsed() > longest {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

static TRIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn trial() -> String {
    std::env::var("STRIP_TRIAL").unwrap_or_default()
}

fn self_test(r: &mut Report, reader: &Reader) -> i32 {
    let dir = std::env::temp_dir().join(format!("nexus-background-check-{}", std::process::id()));
    let page = dir.join("page.html");
    if std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&page, PAGE_HTML)).is_err() {
        println!("no place for the test page");
        return 1;
    }
    let before: Vec<isize> = windows();
    open("notepad.exe", "", SW_MAXIMIZE);
    let Some(user) = wait_for(Duration::from_secs(20), || windows().into_iter().find(|h| !before.contains(h) && exe(*h) == "notepad.exe")) else {
        println!("Notepad did not open");
        return 1;
    };
    std::thread::sleep(Duration::from_secs(1));
    focus(user);
    let started_at = mouse();
    let text = test_text();
    let url = format!("file:///{}#{}", page.display().to_string().replace('\\', "/"), text.replace(' ', "%20"));
    let args = format!("--app=\"{url}\" --user-data-dir=\"{}\" --no-first-run --no-default-browser-check --window-size=900,600", dir.join("edge").display());
    r.line(format!("Self-test. Your window: {}, in front: {}", exe(user), yes_no(front() == user)));

    let sent = message(r, reader, &PAGE, user, "919876543210", &text, || open("msedge.exe", &args, SW_SHOWNORMAL), || true);
    let mut wrong: Vec<String> = Vec::new();
    if !trial().is_empty() {
        println!("TRIAL {} tries={} text={} left={}", trial(), TRIES.load(Ordering::Relaxed), sent.text_in_box, sent.left_the_box);
        for h in [PAGE.window(), Some(user)].into_iter().flatten() {
            unsafe { os::PostMessageW(h, WM_CLOSE, 0, 0) };
        }
        std::thread::sleep(Duration::from_secs(2));
        return 0;
    }
    let mut must = |ok: bool, what: &str| {
        if !ok {
            wrong.push(what.to_string());
        }
    };
    must(sent.text_in_box, "the text was not found in the box");
    must(sent.own_chat, "the chat was not recognised as the owner's own");
    must(sent.send_found, "no Send button");
    must(sent.pressed && sent.left_the_box, "Send did not work from behind");
    if let Some(h) = PAGE.window() {
        show_page(r, reader, h, "after the message");
        let back = PutBack::new(h, user);
        show_strip(h);
        must(page_got(reader, h, &text), "the page did not receive the message");
        drop(back);
        look(r, reader, &PAGE, user, true);
        r.line("\nFilling a box without the keyboard, then Send");
        for state in ["behind", "strip", "minimised"] {
            match state {
                "behind" => send_behind(h),
                "strip" => show_strip(h),
                _ => unsafe {
                    os::ShowWindowAsync(h, SW_SHOWMINNOACTIVE);
                },
            }
            std::thread::sleep(Duration::from_millis(1200));
            let line = fill_and_send(reader, h, user, state);
            r.line(format!("  {state}: {line}"));
        }
        show_strip(h);
        std::thread::sleep(Duration::from_millis(1200));
        show_page(r, reader, h, "at the end");
        unsafe { os::PostMessageW(h, WM_CLOSE, 0, 0) };
    }
    must(front() == user, "the user's window is not in front at the end");
    must(mouse() == started_at, "the mouse moved");
    unsafe { os::PostMessageW(user, WM_CLOSE, 0, 0) };
    std::thread::sleep(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(&dir);
    r.line(format!("\nmouse moved: {}", if mouse() == started_at { "no" } else { "YES" }));
    for w in &wrong {
        r.line(format!("WRONG: {w}"));
    }
    r.line(if wrong.is_empty() { "Self-test passed." } else { "Self-test FAILED." });
    i32::from(!wrong.is_empty())
}

/// Everything on the program's own test page (never used for a real app).
fn show_page(r: &mut Report, reader: &Reader, h: isize, when: &str) {
    r.line(format!("  [page, {when}; in front: {}]", exe(front())));
    let Ok(s) = reader.read(h) else { return r.line("    could not be read") };
    for c in s.controls.iter().filter(|c| c.kind != Kind::Other || c.name.contains(':')) {
        let a = c.area;
        r.line(format!("    {:?} name={:?} text={:?} at {},{},{},{} press={} fill={}", c.kind, c.name, c.text, a.left, a.top, a.right, a.bottom, c.pressable, c.fillable));
    }
}

/// The page writes every message it gets below the header.
fn page_got(reader: &Reader, h: isize, text: &str) -> bool {
    let want = format!("sent: {text}");
    wait_for(Duration::from_secs(5), || reader.read(h).ok()?.controls.iter().any(|c| c.kind == Kind::Other && c.name.contains(&want)).then_some(())).is_some()
}

/// Fills the box through accessibility instead of a link, presses Send, and says what the page really got.
fn fill_and_send(reader: &Reader, h: isize, user: isize, state: &str) -> String {
    let text = format!("filled {state}");
    let Ok(seen) = reader.read(h) else { return "could not be read".into() };
    let Some(i) = seen.controls.iter().position(|c| c.kind == Kind::Box && c.name.trim() == "Type a message") else {
        return "no message box".into();
    };
    let watch = Watch::start(user);
    let filled = seen.elements[i].get_pattern::<UIValuePattern>().and_then(|p| p.set_value(&text));
    std::thread::sleep(Duration::from_millis(1000));
    let while_filling = watch.end();
    focus(user);
    if let Err(e) = filled {
        return format!("cannot be filled ({e})");
    }
    std::thread::sleep(Duration::from_millis(500));
    let Ok(s) = reader.read(h) else { return "could not be read after filling".into() };
    let shows = rules::box_with(&s.controls, &text).is_some();
    let noticed = s.controls.iter().any(|c| c.name.contains("typed: yes"));
    let Some(i) = s.controls.iter().position(|c| c.kind == Kind::Button && c.name == "Send") else { return "no Send button".into() };
    let watch = Watch::start(user);
    let pressed = s.elements[i].get_pattern::<UIInvokePattern>().and_then(|p| p.invoke());
    std::thread::sleep(Duration::from_millis(1000));
    let while_pressing = watch.end();
    focus(user);
    show_strip(h);
    format!(
        "box shows the text: {}, page noticed it: {}, Send {}, arrived: {}; the keyboard while filling: {while_filling}; while pressing: {while_pressing}",
        yes_no(shows), yes_no(noticed), if pressed.is_ok() { "pressed" } else { "could not be pressed" }, yes_no(page_got(reader, h, &text))
    )
}
