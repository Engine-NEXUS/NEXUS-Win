//! Where hands-free typing goes when the cursor is not already in a text box (plan 216 H1/H2).
//!
//! Before: typing looked only at the control holding keyboard focus and otherwise said "Click into a text box". Now:
//! 1. if a NEXUS window took the foreground (the sidebar does), the app the user was in comes back first;
//! 2. the focused control, if it is a text box (`typing.rs` still checks this first);
//! 3. the text box under the mouse;
//! 4. the window's one real text box: search and address bars only when nothing else is there, a known compose box
//!    ("Type a message", "Message body", "Reply"…) before other boxes, a single editor page, or one box much larger
//!    than the rest;
//! 5. several equal boxes: NEXUS names them and the user says "one", "two"…
//!
//! Password, disabled and hidden controls are never chosen; the typing refusals (`dictation::refusal`) and the
//! checked insertion still apply to the chosen box. The ranking is pure and tested without Windows.

use std::time::Duration;

// ─── pure: what a control is and which one to use ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Edit,
    Document,
    /// Combo boxes, groups, panes and custom controls (web and Electron editors often report these).
    Container,
}

/// What UI Automation says about one keyboard-focusable control. Never its text.
#[derive(Debug, Clone)]
pub(crate) struct Cand {
    pub kind: Kind,
    /// `ValueIsReadOnly`, when the control has a value pattern.
    pub read_only: Option<bool>,
    pub text_pattern: bool,
    pub name: String,
    pub automation_id: String,
    /// left, top, right, bottom in screen pixels
    pub rect: (i32, i32, i32, i32),
    pub visible: bool,
    pub enabled: bool,
    pub password: bool,
}

impl Cand {
    fn area(&self) -> i64 {
        let (l, t, r, b) = self.rect;
        ((r - l).max(0) as i64) * ((b - t).max(0) as i64)
    }
    fn contains(&self, (x, y): (i32, i32)) -> bool {
        let (l, t, r, b) = self.rect;
        x >= l && x < r && y >= t && y < b
    }
}

fn words_of(c: &Cand) -> String {
    format!("{} {}", c.name, c.automation_id).to_lowercase()
}

/// Search, address and filter boxes: typed into only when the window has nothing else. Pure.
pub(crate) fn is_search(c: &Cand) -> bool {
    let w = words_of(c);
    ["search", "find", "filter", "address", "omnibox", "url", "location bar", "go to"].iter().any(|k| w.contains(k))
}

/// A box that sets a value of the app (Paint's Zoom box, a font size): never where words are meant to go, unless the
/// user put the cursor there. Whole words only, so "resize" or "Sizes we stock" do not count. Pure.
pub(crate) fn is_setting_box(c: &Cand) -> bool {
    let w = words_of(c);
    let words: Vec<&str> = w.split(|ch: char| !ch.is_alphanumeric()).filter(|s| !s.is_empty()).collect();
    words.iter().any(|x| matches!(*x, "zoom" | "font" | "size" | "width" | "height" | "opacity" | "brush" | "volume"))
}

/// Names apps give their message box. Pure.
pub(crate) fn is_compose(c: &Cand) -> bool {
    let w = words_of(c);
    [
        "type a message", "write a message", "send a message", "message body", "compose", "reply", "chat input",
        "type your message", "write something", "add a comment", "write a comment", "message",
    ]
    .iter()
    .any(|k| w.contains(k))
}

/// Can text go into this control? `editor_app`: Notepad, Word… whose page has no editable value. Pure.
pub(crate) fn editable(c: &Cand, editor_app: bool) -> bool {
    let (l, t, r, b) = c.rect;
    if c.password || !c.enabled || !c.visible || r - l < 20 || b - t < 10 || is_setting_box(c) {
        return false;
    }
    match c.kind {
        Kind::Edit => c.read_only != Some(true),
        // a web page is a read-only document; a mail body or an editor's page is not
        Kind::Document => c.read_only == Some(false) || (c.read_only.is_none() && editor_app),
        // a web/Electron editor that reports itself as a group: only with an editable value, or a text pattern and
        // a message-box name
        Kind::Container => c.read_only == Some(false) || (c.read_only.is_none() && c.text_pattern && is_compose(c)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    One(usize),
    /// Indexes into the list, top to bottom, at most `MAX_CHOICES`.
    Several(Vec<usize>),
    None,
}

pub(crate) const MAX_CHOICES: usize = 5;

/// Which text box hands-free typing should use. `mouse`: the cursor position. Pure.
pub(crate) fn pick(cands: &[Cand], mouse: Option<(i32, i32)>, editor_app: bool) -> Pick {
    let ok: Vec<usize> = (0..cands.len()).filter(|&i| editable(&cands[i], editor_app)).collect();
    if ok.is_empty() {
        return Pick::None;
    }
    // the box under the mouse (the innermost, when boxes are nested); a search box under a resting mouse only when
    // the window has no other box
    if let Some(m) = mouse {
        let only_search = ok.iter().all(|&i| is_search(&cands[i]));
        if let Some(&i) = ok
            .iter()
            .filter(|&&i| cands[i].contains(m) && (only_search || !is_search(&cands[i])))
            .min_by_key(|&&i| cands[i].area())
        {
            return Pick::One(i);
        }
    }
    if ok.len() == 1 {
        return Pick::One(ok[0]);
    }
    let real: Vec<usize> = ok.iter().copied().filter(|&i| !is_search(&cands[i])).collect();
    if real.len() == 1 {
        return Pick::One(real[0]);
    }
    let pool = if real.is_empty() { ok } else { real };
    let compose: Vec<usize> = pool.iter().copied().filter(|&i| is_compose(&cands[i])).collect();
    if compose.len() == 1 {
        return Pick::One(compose[0]);
    }
    let docs: Vec<usize> = pool.iter().copied().filter(|&i| cands[i].kind == Kind::Document).collect();
    if docs.len() == 1 {
        return Pick::One(docs[0]);
    }
    // one box far larger than every other (an editor page next to small fields)
    let mut by_area = pool.clone();
    by_area.sort_by_key(|&i| std::cmp::Reverse(cands[i].area()));
    if by_area.len() >= 2 && cands[by_area[0]].area() >= 3 * cands[by_area[1]].area() {
        return Pick::One(by_area[0]);
    }
    let mut top_down = pool;
    top_down.sort_by_key(|&i| (cands[i].rect.1, cands[i].rect.0));
    top_down.truncate(MAX_CHOICES);
    Pick::Several(top_down)
}

/// How NEXUS names a box when asking which one. Pure.
pub(crate) fn label_of(c: &Cand) -> String {
    let name: String = c.name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    if name.is_empty() {
        "a box without a name".to_string()
    } else {
        name
    }
}

/// "one" / "the first one" / "number 2" / "3" → 1-based choice. Only a short answer counts. Pure.
pub(crate) fn choice_number(text: &str) -> Option<usize> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let words: Vec<&str> =
        words.into_iter().filter(|w| !matches!(*w, "the" | "number" | "box" | "one's" | "please" | "nexus" | "option")).collect();
    let n = |w: &str| match w {
        "one" | "first" | "1" | "won" => Some(1),
        "two" | "second" | "2" | "to" | "too" => Some(2),
        "three" | "third" | "3" => Some(3),
        "four" | "fourth" | "4" | "for" => Some(4),
        "five" | "fifth" | "5" => Some(5),
        _ => None,
    };
    match words.as_slice() {
        [w] => n(w),
        // "the first one", "second one"
        [w, "one"] => n(w).filter(|&k| k != 1 || *w == "first"),
        _ => None,
    }
}

/// The question when several boxes are equally good. Pure.
pub(crate) fn choices_line(labels: &[String]) -> String {
    const NUMS: [&str; MAX_CHOICES] = ["one", "two", "three", "four", "five"];
    let parts: Vec<String> = labels.iter().zip(NUMS).map(|(l, n)| format!("{n} for {l}")).collect();
    let list = match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        _ => format!("{}, or {}", parts[..parts.len() - 1].join(", "), parts[parts.len() - 1]),
    };
    format!("I see {} text boxes, sir. Say {list}.", labels.len())
}

/// Bring back the app the user was in? Only when a NEXUS window is in front, the remembered window is not NEXUS,
/// and the user left it recently. Pure.
pub(crate) fn should_restore(foreground_is_nexus: bool, last: Option<(isize, Duration)>) -> bool {
    foreground_is_nexus && last.is_some_and(|(hwnd, age)| hwnd != 0 && age <= RESTORE_WITHIN)
}

/// A window left longer ago than this is not brought back (the user has moved on).
pub(crate) const RESTORE_WITHIN: Duration = Duration::from_secs(10 * 60);

// ─── the last app that was not NEXUS ───────────────────────────────────────────

static LAST_EXTERNAL: parking_lot::Mutex<Option<(isize, std::time::Instant)>> = parking_lot::const_mutex(None);

/// Track the foreground window (one call every 200 ms) so typing can return to it when a NEXUS window took it.
pub(crate) fn start_tracker() {
    #[cfg(target_os = "windows")]
    std::thread::spawn(|| loop {
        let hwnd = win::foreground();
        if hwnd != 0 && !win::is_nexus_window(hwnd) && win::is_visible(hwnd) {
            *LAST_EXTERNAL.lock() = Some((hwnd, std::time::Instant::now()));
        }
        std::thread::sleep(Duration::from_millis(200));
    });
}

/// If a NEXUS window is in front, give the foreground back to the app the user was in. True when that happened.
pub(crate) fn restore_if_nexus() -> bool {
    #[cfg(target_os = "windows")]
    {
        let fg = win::foreground();
        let last = *LAST_EXTERNAL.lock();
        let last = last.filter(|(h, _)| win::exists(*h) && !win::is_nexus_window(*h)).map(|(h, at)| (h, at.elapsed()));
        if !should_restore(fg != 0 && win::is_nexus_window(fg), last) {
            return false;
        }
        let (hwnd, _) = last.expect("checked by should_restore");
        crate::live::commands::window::focus_window(windows::Win32::Foundation::HWND(hwnd));
        std::thread::sleep(Duration::from_millis(150));
        let back = win::foreground() == hwnd;
        tracing::info!("[TYPE] gave the foreground back to the app the user was in: {back}");
        back
    }
    #[cfg(not(target_os = "windows"))]
    false
}

// ─── finding and focusing the box ──────────────────────────────────────────────

/// One box offered to the user; found again by its runtime id when chosen.
#[derive(Debug, Clone)]
pub(crate) struct Choice {
    pub label: String,
    runtime_id: Vec<i32>,
    hwnd: isize,
}

#[derive(Debug)]
pub(crate) enum Miss {
    /// Nothing to type into; what was seen, for the log.
    NoBox(String),
    Several(Vec<Choice>),
}

/// Look through the foreground window for the text box to use, and put the keyboard cursor in it. `Ok` = the label
/// of the chosen box. Blocking (UI Automation); call off the UI and audio threads.
pub(crate) fn find_and_focus(editor_app: bool) -> Result<String, Miss> {
    #[cfg(target_os = "windows")]
    {
        win::find_and_focus(editor_app)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = editor_app;
        Err(Miss::NoBox("finding text boxes is not supported on this system".into()))
    }
}

/// Put the cursor in the box the user chose by number.
pub(crate) fn focus_choice(choice: &Choice) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win::focus_choice(choice)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = choice;
        Err("not supported on this system".into())
    }
}


// ─── sending: did the message leave the box? ───────────────────────────────────

/// The focused box's identity and how much text it holds (never the text itself).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BoxText {
    pub id: Vec<i32>,
    pub len: usize,
}

/// After pressing send: `Some(true)` the box emptied or shrank (sent), `Some(false)` the same box still holds the
/// text, `None` unknown (unreadable, or the cursor moved to another control: e.g. a mail window closed). Pure.
pub(crate) fn send_landed(before: Option<&BoxText>, after: Option<&BoxText>) -> Option<bool> {
    let (b, a) = (before?, after?);
    if a.id != b.id {
        return None;
    }
    Some(a.len == 0 || a.len < b.len)
}

/// A button that sends the message, by its name. "Send feedback", "Send file"… are not. Pure.
pub(crate) fn is_send_button(name: &str) -> bool {
    // Gmail's name carries invisible direction marks: "Send \u{202a}(Ctrl-Enter)\u{202c}"
    let kept: String = name.chars().filter(|c| c.is_alphanumeric() || " ()-+".contains(*c)).collect();
    let n = kept.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(n.as_str(), "send" | "send message" | "send now" | "send (ctrl-enter)" | "send (ctrl+enter)")
}

/// How much text the focused box holds now. `None` when it cannot be read (or is a password box).
pub(crate) fn focused_text() -> Option<BoxText> {
    #[cfg(target_os = "windows")]
    {
        win::focused_text()
    }
    #[cfg(not(target_os = "windows"))]
    None
}

/// Press the window's one "Send" button (UI Automation invoke). False when there is not exactly one.
pub(crate) fn press_send_button() -> bool {
    #[cfg(target_os = "windows")]
    {
        win::press_send_button()
    }
    #[cfg(not(target_os = "windows"))]
    false
}

#[cfg(target_os = "windows")]
mod win {
    use super::*;
    use uiautomation::types::{ControlType, Handle, TreeScope, UIProperty};
    use uiautomation::variants::Variant;
    use uiautomation::{UIAutomation, UIElement};
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
    };

    /// Controls fetched from the window: enough for any app, few enough to stay fast.
    const MAX_CONTROLS: usize = 400;
    const TYPES: [ControlType; 6] = [
        ControlType::Edit,
        ControlType::Document,
        ControlType::ComboBox,
        ControlType::Custom,
        ControlType::Group,
        ControlType::Pane,
    ];

    pub(super) fn foreground() -> isize {
        unsafe { GetForegroundWindow() }.0
    }
    pub(super) fn exists(hwnd: isize) -> bool {
        unsafe { IsWindow(HWND(hwnd)) }.as_bool()
    }
    pub(super) fn is_visible(hwnd: isize) -> bool {
        unsafe { IsWindowVisible(HWND(hwnd)) }.as_bool()
    }
    /// Windows of this process: the orb, sidebar, settings… (matched by process, so every NEXUS build counts).
    pub(super) fn is_nexus_window(hwnd: isize) -> bool {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(HWND(hwnd), &mut pid) };
        pid != 0 && pid == std::process::id()
    }

    fn err(e: uiautomation::Error) -> String {
        e.to_string()
    }

    /// The keyboard-focusable text-like controls of the window, with what `pick` needs, read in one cached call.
    fn controls(a: &UIAutomation, hwnd: isize) -> Result<Vec<(UIElement, Cand)>, String> {
        let root = a.element_from_handle(Handle::from(hwnd)).map_err(err)?;
        let mut types = None;
        for ct in TYPES {
            let c = a.create_property_condition(UIProperty::ControlType, Variant::from(ct as i32), None).map_err(err)?;
            types = Some(match types {
                None => c,
                Some(acc) => a.create_or_condition(acc, c).map_err(err)?,
            });
        }
        let focusable = a.create_property_condition(UIProperty::IsKeyboardFocusable, Variant::from(true), None).map_err(err)?;
        let cond = a.create_and_condition(types.ok_or("no control types")?, focusable).map_err(err)?;
        let cache = a.create_cache_request().map_err(err)?;
        for p in [
            UIProperty::Name,
            UIProperty::AutomationId,
            UIProperty::ControlType,
            UIProperty::BoundingRectangle,
            UIProperty::IsEnabled,
            UIProperty::IsOffscreen,
            UIProperty::IsPassword,
            UIProperty::IsValuePatternAvailable,
            UIProperty::ValueIsReadOnly,
            UIProperty::IsTextPatternAvailable,
        ] {
            cache.add_property(p).map_err(err)?;
        }
        let found = root.find_all_build_cache(TreeScope::Descendants, &cond, &cache).map_err(err)?;
        let flag = |el: &UIElement, p: UIProperty| -> Option<bool> {
            el.get_cached_property_value(p).ok().and_then(|v| TryInto::<bool>::try_into(v).ok())
        };
        let mut out = Vec::new();
        for el in found.into_iter().take(MAX_CONTROLS) {
            let Ok(ct) = el.get_cached_control_type() else { continue };
            let kind = match ct {
                ControlType::Edit => Kind::Edit,
                ControlType::Document => Kind::Document,
                _ => Kind::Container,
            };
            let Ok(r) = el.get_cached_bounding_rectangle() else { continue };
            let has_value = flag(&el, UIProperty::IsValuePatternAvailable).unwrap_or(false);
            let cand = Cand {
                kind,
                read_only: if has_value { flag(&el, UIProperty::ValueIsReadOnly) } else { None },
                text_pattern: flag(&el, UIProperty::IsTextPatternAvailable).unwrap_or(false),
                name: el.get_cached_name().unwrap_or_default(),
                automation_id: el.get_cached_automation_id().unwrap_or_default(),
                rect: (r.get_left(), r.get_top(), r.get_right(), r.get_bottom()),
                visible: !el.is_cached_offscreen().unwrap_or(true),
                enabled: el.is_cached_enabled().unwrap_or(false),
                password: el.is_cached_password().unwrap_or(true),
            };
            out.push((el, cand));
        }
        Ok(out)
    }

    fn mouse() -> Option<(i32, i32)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.as_bool().then_some((p.x, p.y))
    }

    /// Put the keyboard cursor in `el`: UI Automation focus first; a click at its centre only if that did not take
    /// and nothing else covers the spot.
    fn focus(a: &UIAutomation, el: &UIElement) -> Result<(), String> {
        let id = el.get_runtime_id().map_err(err)?;
        let focused_is = |a: &UIAutomation| a.get_focused_element().and_then(|f| f.get_runtime_id()).is_ok_and(|f| f == id);
        if el.set_focus().is_ok() {
            std::thread::sleep(Duration::from_millis(120));
            if focused_is(a) {
                return Ok(());
            }
        }
        let r = el.get_bounding_rectangle().map_err(err)?;
        let (x, y) = ((r.get_left() + r.get_right()) / 2, (r.get_top() + r.get_bottom()) / 2);
        let hit = a.element_from_point(uiautomation::types::Point::new(x, y)).map_err(err)?;
        if hit.get_runtime_id().map_err(err)? != id {
            return Err("another control covers the text box".into());
        }
        crate::live::commands::mouse::click_at(x, y, || false)?;
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }

    pub(super) fn find_and_focus(editor_app: bool) -> Result<String, Miss> {
        let hwnd = foreground();
        if hwnd == 0 {
            return Err(Miss::NoBox("no foreground window".into()));
        }
        if is_nexus_window(hwnd) {
            return Err(Miss::NoBox("a NEXUS window is in front".into()));
        }
        let a = crate::desktop_native::ui_automation().map_err(|e| Miss::NoBox(e.to_string()))?;
        let list = controls(&a, hwnd).map_err(Miss::NoBox)?;
        let cands: Vec<Cand> = list.iter().map(|(_, c)| c.clone()).collect();
        match pick(&cands, mouse(), editor_app) {
            Pick::One(i) => {
                let label = label_of(&cands[i]);
                focus(&a, &list[i].0).map_err(Miss::NoBox)?;
                Ok(label)
            }
            Pick::Several(idx) => Err(Miss::Several(
                idx.into_iter()
                    .filter_map(|i| {
                        Some(Choice { label: label_of(&cands[i]), runtime_id: list[i].0.get_runtime_id().ok()?, hwnd })
                    })
                    .collect(),
            )),
            Pick::None => Err(Miss::NoBox(format!("{} focusable controls, none a text box", cands.len()))),
        }
    }

    pub(super) fn focused_text() -> Option<BoxText> {
        let a = crate::desktop_native::ui_automation().ok()?;
        let el = a.get_focused_element().ok()?;
        let id = el.get_runtime_id().ok()?;
        let text = crate::desktop_native::readable_text(&el)?;
        Some(BoxText { id, len: text.chars().count() })
    }

    pub(super) fn press_send_button() -> bool {
        use uiautomation::patterns::UIInvokePattern;
        let hwnd = foreground();
        if hwnd == 0 || is_nexus_window(hwnd) {
            return false;
        }
        let Ok(a) = crate::desktop_native::ui_automation() else { return false };
        let Ok(root) = a.element_from_handle(Handle::from(hwnd)) else { return false };
        let Ok(cond) = a.create_property_condition(UIProperty::ControlType, Variant::from(ControlType::Button as i32), None) else {
            return false;
        };
        let Ok(buttons) = root.find_all(TreeScope::Descendants, &cond) else { return false };
        let sends: Vec<UIElement> = buttons
            .into_iter()
            .take(MAX_CONTROLS)
            .filter(|b| {
                is_send_button(&b.get_name().unwrap_or_default())
                    && b.is_enabled().unwrap_or(false)
                    && !b.is_offscreen().unwrap_or(true)
            })
            .collect();
        if sends.len() != 1 {
            tracing::info!("[TYPE] send button: {} candidates, not pressed", sends.len());
            return false;
        }
        sends[0].get_pattern::<UIInvokePattern>().and_then(|p| p.invoke()).is_ok()
    }

    pub(super) fn focus_choice(choice: &Choice) -> Result<(), String> {
        if foreground() != choice.hwnd {
            return Err("the window changed".into());
        }
        let a = crate::desktop_native::ui_automation().map_err(err)?;
        let list = controls(&a, choice.hwnd)?;
        let el = list
            .iter()
            .find(|(el, _)| el.get_runtime_id().is_ok_and(|id| id == choice.runtime_id))
            .map(|(el, _)| el.clone())
            .ok_or("that text box is gone")?;
        focus(&a, &el)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(kind: Kind, name: &str, rect: (i32, i32, i32, i32)) -> Cand {
        Cand {
            kind,
            read_only: if kind == Kind::Edit { Some(false) } else { None },
            text_pattern: true,
            name: name.into(),
            automation_id: String::new(),
            rect,
            visible: true,
            enabled: true,
            password: false,
        }
    }

    #[test]
    fn whatsapp_chat_list_focused_still_finds_the_message_box() {
        // the search box at the top, the message box at the bottom: never the search box
        let list = vec![
            c(Kind::Edit, "Search or start a new chat", (0, 60, 400, 100)),
            c(Kind::Edit, "Type a message", (420, 980, 1800, 1030)),
        ];
        assert_eq!(pick(&list, None, false), Pick::One(1));
        // the mouse resting on the search box does not change that
        assert_eq!(pick(&list, Some((50, 80)), false), Pick::One(1));
    }

    #[test]
    fn a_setting_box_is_never_taken_for_a_text_box() {
        // Paint has one keyboard box, its Zoom box (live 2026-12-21: NEXUS typed "hello" into it)
        let mut zoom = c(Kind::Container, "Zoom", (1958, 1532, 2158, 1606));
        zoom.read_only = Some(false);
        assert_eq!(pick(&[zoom.clone()], None, false), Pick::None);
        let font = c(Kind::Edit, "Font size", (0, 0, 80, 30));
        let body = c(Kind::Edit, "Message Body", (0, 100, 900, 700));
        assert_eq!(pick(&[font, body], None, false), Pick::One(1));
        for kept in ["Resize notes", "Message", "Sizes we stock", "Zoomed out view"] {
            assert!(!is_setting_box(&c(Kind::Edit, kept, (0, 0, 300, 40))), "{kept}");
        }
    }

    #[test]
    fn a_browser_address_bar_is_never_chosen_over_a_page_box() {
        let list = vec![
            c(Kind::Edit, "Address and search bar", (100, 40, 1800, 80)),
            c(Kind::Edit, "Message Body", (300, 300, 1500, 900)),
        ];
        assert_eq!(pick(&list, None, false), Pick::One(1));
        // only a search box in the window: it is used
        assert_eq!(pick(&list[..1], None, false), Pick::One(0));
    }

    #[test]
    fn the_box_under_the_mouse_wins() {
        let list = vec![c(Kind::Edit, "To", (0, 0, 800, 40)), c(Kind::Edit, "Subject", (0, 50, 800, 90))];
        assert_eq!(pick(&list, Some((10, 60)), false), Pick::One(1));
        // nested boxes: the innermost under the mouse
        let nested = vec![c(Kind::Container, "editor", (0, 0, 1000, 1000)), c(Kind::Edit, "line", (10, 10, 500, 40))];
        let mut nested = nested;
        nested[0].read_only = Some(false);
        assert_eq!(pick(&nested, Some((20, 20)), false), Pick::One(1));
    }

    #[test]
    fn equal_boxes_are_offered_top_to_bottom_and_never_more_than_five() {
        let list: Vec<Cand> = (0..7).map(|i| c(Kind::Edit, &format!("Field {i}"), (0, 700 - i * 100, 300, 740 - i * 100))).collect();
        match pick(&list, None, false) {
            Pick::Several(idx) => {
                assert_eq!(idx.len(), MAX_CHOICES);
                let tops: Vec<i32> = idx.iter().map(|&i| list[i].rect.1).collect();
                assert!(tops.windows(2).all(|w| w[0] <= w[1]), "{tops:?}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn password_hidden_disabled_read_only_and_tiny_controls_are_never_chosen() {
        let mut pw = c(Kind::Edit, "Password", (0, 0, 300, 40));
        pw.password = true;
        let mut hidden = c(Kind::Edit, "Hidden", (0, 50, 300, 90));
        hidden.visible = false;
        let mut off = c(Kind::Edit, "Disabled", (0, 100, 300, 140));
        off.enabled = false;
        let mut ro = c(Kind::Edit, "Read only", (0, 150, 300, 190));
        ro.read_only = Some(true);
        let tiny = c(Kind::Edit, "tiny", (0, 200, 5, 205));
        assert_eq!(pick(&[pw, hidden, off, ro, tiny], None, false), Pick::None);
    }

    #[test]
    fn web_pages_and_unnamed_groups_are_not_text_boxes_but_editors_and_compose_groups_are() {
        assert!(!editable(&Cand { read_only: Some(true), ..c(Kind::Document, "page", (0, 0, 900, 900)) }, false));
        assert!(editable(&c(Kind::Document, "Untitled - Notepad", (0, 0, 900, 900)), true));
        assert!(!editable(&c(Kind::Document, "page", (0, 0, 900, 900)), false));
        assert!(!editable(&c(Kind::Container, "toolbar", (0, 0, 900, 40)), false));
        assert!(editable(&c(Kind::Container, "Type a message", (0, 0, 900, 40)), false));
    }

    #[test]
    fn one_editor_page_or_one_much_larger_box_is_chosen() {
        let word = vec![c(Kind::Edit, "Font size", (0, 0, 60, 30)), c(Kind::Edit, "Font", (70, 0, 200, 30)), {
            let mut d = c(Kind::Document, "Page 1 content", (0, 100, 1200, 1500));
            d.read_only = Some(false);
            d
        }];
        assert_eq!(pick(&word, None, false), Pick::One(2));
        let big = vec![c(Kind::Edit, "Title", (0, 0, 400, 40)), c(Kind::Edit, "Description", (0, 60, 1200, 900))];
        assert_eq!(pick(&big, None, false), Pick::One(1));
    }

    #[test]
    fn spoken_choice_numbers() {
        for (s, n) in [("one", 1), ("Two.", 2), ("the first one", 1), ("number 3", 3), ("second one", 2), ("4", 4)] {
            assert_eq!(choice_number(s), Some(n), "{s}");
        }
        for s in ["one more thing", "send it", "two people are coming", "hello", ""] {
            assert_eq!(choice_number(s), None, "{s}");
        }
    }

    #[test]
    fn the_choice_question_names_each_box() {
        let line = choices_line(&["Search".to_string(), "Type a message".to_string()]);
        assert_eq!(line, "I see 2 text boxes, sir. Say one for Search, or two for Type a message.");
        assert_eq!(label_of(&c(Kind::Edit, "  ", (0, 0, 100, 40))), "a box without a name");
    }

    #[test]
    fn the_last_app_comes_back_only_from_a_nexus_window_and_only_recently() {
        let recent = Some((42isize, Duration::from_secs(30)));
        assert!(should_restore(true, recent));
        assert!(!should_restore(false, recent), "the user is already in an app");
        assert!(!should_restore(true, None));
        assert!(!should_restore(true, Some((42, RESTORE_WITHIN + Duration::from_secs(1)))));
        assert!(!should_restore(true, Some((0, Duration::from_secs(1)))));
    }

    #[test]
    fn a_send_counts_only_when_the_same_box_emptied_or_shrank() {
        let b = |id: i32, len: usize| BoxText { id: vec![id], len };
        assert_eq!(send_landed(Some(&b(1, 20)), Some(&b(1, 0))), Some(true));
        assert_eq!(send_landed(Some(&b(1, 20)), Some(&b(1, 5))), Some(true));
        assert_eq!(send_landed(Some(&b(1, 20)), Some(&b(1, 20))), Some(false), "still in the box");
        assert_eq!(send_landed(Some(&b(1, 20)), Some(&b(1, 21))), Some(false), "Enter only added a line");
        assert_eq!(send_landed(Some(&b(1, 20)), Some(&b(2, 50))), None, "the cursor moved: unknown, never guessed");
        assert_eq!(send_landed(None, Some(&b(1, 0))), None);
    }

    #[test]
    fn only_a_plain_send_button_is_pressed() {
        for n in ["Send", " send ", "Send message", "Send now", "Send \u{202a}(Ctrl-Enter)\u{202c}"] {
            assert!(is_send_button(n), "{n}");
        }
        for n in ["Send feedback", "Send file", "Sender", "Resend", "Send to OneNote", ""] {
            assert!(!is_send_button(n), "{n}");
        }
    }
}
