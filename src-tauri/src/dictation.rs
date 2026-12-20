//! Dictation: safe typing of cleaned speech, with undo.
//!
//! `dictation_text::clean` decides WHAT to type; this module decides WHETHER and records HOW MUCH, so
//! that "scratch that" can take it back. Rules (each is a refusal reason that is spoken, never silent):
//! - never type into a protected window (banking / password manager / crypto wallet, the denylist in
//!   `live::safety`), into NEXUS's own windows, into an elevated window we cannot type into, or into
//!   a password field;
//! - never press Enter on its own: utterances are joined with a space, line breaks only come from
//!   the user saying "new line" / "new paragraph";
//! - undo only when the same window is still in front, otherwise Ctrl+Z.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::dictation_text::{self, Ctx};

/// A dictation session with no accepted line for this long stops itself (a TV must not type into a
/// forgotten document).
pub const IDLE_STOP: Duration = Duration::from_secs(120);

/// What is known about the window the text would go into.
#[derive(Debug, Clone, Default)]
pub struct Target {
    pub title: String,
    pub process: String,
    pub elevated_blocks_us: bool,
    pub password_field: bool,
}

/// A banking, password-manager or wallet window. Pure.
fn is_protected(t: &Target) -> bool {
    crate::live::safety::is_target_blocked(&format!("{} {}", t.title, t.process))
}

/// Why typing into `t` must not happen (None = fine). Pure.
pub fn refusal(t: &Target) -> Option<String> {
    if is_protected(t) {
        return Some("That window is protected, sir. I didn't type anything.".to_string());
    }
    if t.process.eq_ignore_ascii_case("nexus.exe") {
        return Some(
            "The focus is on NEXUS itself, sir. Click where you want the text.".to_string(),
        );
    }
    if t.elevated_blocks_us {
        return Some(
            "That window runs as administrator, so I can't type into it, sir.".to_string(),
        );
    }
    if t.password_field {
        return Some("That's a password field, sir. I never type into those.".to_string());
    }
    None
}

/// Terminals: a line break there runs the line, typed or pasted.
const TERMINALS: &[&str] = &["windowsterminal", "cmd.exe", "powershell", "pwsh", "conhost", "wezterm", "alacritty", "mintty"];

/// Heuristic: targets that take one line (Enter submits). Chat boxes, search/address fields and terminals.
pub fn single_line_target(t: &Target) -> bool {
    let p = t.process.to_lowercase();
    let title = t.title.to_lowercase();
    TERMINALS.iter().any(|name| p.starts_with(name))
        || p.contains("whatsapp")
        || p.contains("telegram")
        || p.contains("discord")
        || p.contains("slack")
        || title.contains("whatsapp")
        || title.contains("search")
}

// ── undo ────────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insertion {
    pub chars: usize,
    pub title: String,
}

#[derive(Debug, Default)]
pub struct History {
    items: Vec<Insertion>,
}

pub enum Undo {
    /// Backspace this many characters (same window still in front).
    Backspace(usize),
    /// The window changed: fall back to Ctrl+Z.
    CtrlZ,
    Nothing,
}

impl History {
    pub fn push(&mut self, ins: Insertion) {
        self.items.push(ins);
        if self.items.len() > 50 {
            self.items.remove(0);
        }
    }
    pub fn undo(&mut self, current_title: &str) -> Undo {
        match self.items.pop() {
            None => Undo::Nothing,
            Some(i) if i.title == current_title => Undo::Backspace(i.chars),
            Some(_) => Undo::CtrlZ,
        }
    }
    pub fn clear(&mut self) {
        self.items.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

static HISTORY: Mutex<History> = Mutex::new(History { items: Vec::new() });
static AT_SENTENCE_START: AtomicBool = AtomicBool::new(true);
static LAST_LINE_MS: AtomicU64 = AtomicU64::new(0);
static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// A new dictation session: fresh undo history, capitalise the first word.
pub fn begin_session() {
    if let Ok(mut h) = HISTORY.lock() {
        h.clear();
    }
    AT_SENTENCE_START.store(true, Ordering::Relaxed);
    LAST_LINE_MS.store(now_ms(), Ordering::Relaxed);
}

/// True when no line was accepted for `IDLE_STOP`.
pub fn idle_expired() -> bool {
    expired(now_ms(), LAST_LINE_MS.load(Ordering::Relaxed))
}

fn expired(now: u64, last_line: u64) -> bool {
    now.saturating_sub(last_line) >= IDLE_STOP.as_millis() as u64
}

// ── stop phrases and the user dictionary ────────────────────────────────────────────────────

/// "stop typing." / "Nexus, stop dictation" / "stop": STT adds punctuation and the odd address, so
/// compare the words, not the string.
pub fn is_stop_phrase(raw: &str) -> bool {
    let words: Vec<String> = raw
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect();
    let mut w: Vec<&str> = words.iter().map(|x| x.as_str()).collect();
    while w.first().map_or(false, |x| {
        matches!(*x, "nexus" | "hey" | "okay" | "ok" | "please")
    }) {
        w.remove(0);
    }
    while w
        .last()
        .map_or(false, |x| matches!(*x, "please" | "now" | "nexus"))
    {
        w.pop();
    }
    matches!(
        w.join(" ").as_str(),
        "stop typing"
            | "stop dictation"
            | "done typing"
            | "end typing"
            | "finish typing"
            | "exit dictation"
            | "stop"
            | "stand down"
            | "cancel"
            | "done"
            | "i'm done"
            | "i am done"
            | "we're done"
            | "all done"
            | "that's it"
            | "that is it"
            | "that's all"
            | "that is all"
            | "finished"
            | "i'm finished"
            | "i am finished"
    )
}

/// `dictionary.json` in the app data folder: {"spoken": "Written", ...}. Missing/invalid = empty.
pub fn load_dictionary(app_data_dir: &std::path::Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(app_data_dir.join("dictionary.json")) else {
        return Vec::new();
    };
    parse_dictionary(&text)
}

pub fn parse_dictionary(json: &str) -> Vec<(String, String)> {
    serde_json::from_str::<std::collections::BTreeMap<String, String>>(json)
        .map(|m| {
            m.into_iter()
                .filter(|(k, v)| !k.trim().is_empty() && !v.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

// ── the operation ───────────────────────────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Typed(String),
    Unconfirmed,
    Undone,
    /// Nothing to type (a pure command with no effect, or only fillers).
    Nothing,
    /// Not typed: say `why`. `keep` = the words may be shown again to copy (never for a password or protected place).
    Refused { why: String, keep: bool },
}

/// Continuous dictation: lines join with a space, capitalisation continues across lines.
pub fn dictate(raw: &str, dictionary: Vec<(String, String)>) -> Outcome {
    dictate_inner(raw, dictionary, false)
}

/// The space (or not) between what is already in the field and what is about to be typed. `before` is the character
/// in front of the cursor: `Some(None)` = start of the field, `None` = the field does not say, and then
/// `just_typed_here` (NEXUS typed a sentence into this window moments ago) decides. Two sentences spoken one after
/// the other used to run together ("...tomorrow.Please bring..."). Pure.
fn joiner(before: Option<Option<char>>, just_typed_here: bool, next: &str) -> &'static str {
    if next.starts_with(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '%')) {
        return "";
    }
    let glued = match before {
        Some(None) => false,
        Some(Some(c)) => {
            !(c.is_whitespace() || matches!(c, '(' | '[' | '{' | '/' | '\\' | '@' | '#' | '"' | '\'' | '\u{201c}' | '\u{2018}' | '-' | '_' | '=' | '\u{fffc}'))
        }
        None => just_typed_here,
    };
    if glued { " " } else { "" }
}

/// How long ago NEXUS typed still counts as "moments ago" when the field cannot say what is in front of the cursor.
const JUST_TYPED: Duration = Duration::from_secs(30);

/// Did the last insertion go into the window now in front, moments ago, without ending a line?
fn just_typed_here(title: &str, last_line_ms: u64) -> bool {
    last_line_ms != 0
        && now_ms().saturating_sub(last_line_ms) < JUST_TYPED.as_millis() as u64
        && !AT_SENTENCE_START_AFTER_BREAK.load(Ordering::Relaxed)
        && HISTORY.lock().is_ok_and(|h| h.items.last().is_some_and(|i| i.title == title))
}

/// One-shot "type <text>" or one held sentence: the spoken text (cleaned), joined to what is already there with one
/// space where it needs one, capitalised only for
/// document-like targets (a search box or chat box keeps what was said).
pub fn dictate_oneshot(raw: &str, dictionary: Vec<(String, String)>) -> Outcome {
    dictate_inner(raw, dictionary, true)
}

/// Clean `raw` and type it (or undo the previous insertion). Blocking: call from `spawn_blocking`.
fn dictate_inner(raw: &str, dictionary: Vec<(String, String)>, oneshot: bool) -> Outcome {
    #[cfg(debug_assertions)]
    if let Some(sink) = crate::debug_mic::typed_sink() {
        return crate::debug_mic::type_into(&sink, &dictation_text::clean(raw, &Ctx { dictionary, ..Default::default() }).text);
    }
    let target = foreground_target();
    if let Some(why) = refusal(&target) {
        let keep = !target.password_field && !is_protected(&target);
        return Outcome::Refused { why, keep };
    }
    let single = single_line_target(&target);
    let ctx = Ctx {
        at_sentence_start: if oneshot {
            !single
        } else {
            AT_SENTENCE_START.load(Ordering::Relaxed)
        },
        single_line: single,
        dictionary,
    };
    let cleaned = dictation_text::clean(raw, &ctx);
    let last_line = LAST_LINE_MS.swap(now_ms(), Ordering::Relaxed);

    if cleaned.scratch_previous {
        let undo = HISTORY
            .lock()
            .map(|mut h| h.undo(&target.title))
            .unwrap_or(Undo::Nothing);
        return match undo {
            Undo::Backspace(n) => {
                for _ in 0..n {
                    if crate::live::commands::keyboard::press_key("backspace").is_err() {
                        break;
                    }
                }
                AT_SENTENCE_START.store(true, Ordering::Relaxed);
                AT_SENTENCE_START_AFTER_BREAK.store(false, Ordering::Relaxed);
                Outcome::Undone
            }
            Undo::CtrlZ => {
                let _ = crate::live::commands::keyboard::press_hotkey(&["ctrl", "z"]);
                Outcome::Undone
            }
            Undo::Nothing => Outcome::Nothing,
        };
    }
    if cleaned.text.trim().is_empty() {
        return Outcome::Nothing;
    }

    // Join to what is already there with one space, unless it ended a line.
    let joiner = if oneshot {
        #[cfg(target_os = "windows")]
        let before = crate::desktop_native::char_before_cursor();
        #[cfg(not(target_os = "windows"))]
        let before = None;
        joiner(before, just_typed_here(&target.title, last_line), &cleaned.text)
    } else if HISTORY.lock().map(|h| h.is_empty()).unwrap_or(true)
        || AT_SENTENCE_START_AFTER_BREAK.load(Ordering::Relaxed)
    {
        ""
    } else {
        " "
    };
    let to_type = format!("{joiner}{}", cleaned.text);
    #[cfg(target_os = "windows")]
    let insertion = crate::desktop_native::insert_text_checked(&to_type, || {
        crate::live::commands::keyboard::type_text(&to_type)
    });
    #[cfg(not(target_os = "windows"))]
    let insertion = crate::live::commands::keyboard::type_text(&to_type)
        .map(|_| false)
        .map_err(crate::desktop_control::InsertError::Send);
    let verified = match insertion {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("[DICT] not typed: {}", e.code());
            return Outcome::Refused { why: e.line(), keep: e.may_keep() };
        }
    };
    AT_SENTENCE_START.store(
        dictation_text::ends_sentence(&cleaned.text),
        Ordering::Relaxed,
    );
    AT_SENTENCE_START_AFTER_BREAK.store(cleaned.text.ends_with('\n'), Ordering::Relaxed);
    if let Ok(mut h) = HISTORY.lock() {
        h.push(Insertion {
            chars: to_type.chars().count(),
            title: target.title.clone(),
        });
    }
    tracing::info!(
        "[DICT] inserted_chars={} verified={verified}",
        to_type.chars().count()
    );
    if verified {
        Outcome::Typed(cleaned.text)
    } else {
        Outcome::Unconfirmed
    }
}

static AT_SENTENCE_START_AFTER_BREAK: AtomicBool = AtomicBool::new(false);

/// Type words that are already clean: the kept ones, at the user's request. `paste` delivers them with Ctrl+V, which
/// does nothing outside a text field, where key presses could run shortcuts. Blocking.
pub fn type_kept(text: &str, paste: bool) -> Outcome {
    let target = foreground_target();
    if let Some(why) = refusal(&target) {
        let keep = !target.password_field && !is_protected(&target);
        return Outcome::Refused { why, keep };
    }
    // a line break in a chat box would send the message
    let text = if single_line_target(&target) { text.replace('\n', " ") } else { text.to_string() };
    let deliver = || {
        if paste {
            crate::live::commands::keyboard::paste_text(&text)
        } else {
            crate::live::commands::keyboard::type_text(&text)
        }
    };
    #[cfg(target_os = "windows")]
    let insertion = crate::desktop_native::insert_text_checked(&text, deliver);
    #[cfg(not(target_os = "windows"))]
    let insertion = deliver().map(|_| false).map_err(crate::desktop_control::InsertError::Send);
    match insertion {
        Ok(true) => Outcome::Typed(text),
        Ok(false) => Outcome::Unconfirmed,
        Err(e) => {
            tracing::warn!("[DICT] kept words not typed: {}", e.code());
            Outcome::Refused { why: e.line(), keep: e.may_keep() }
        }
    }
}

/// Why the window in front may not be typed into (or sent from) right now.
pub fn refusal_now() -> Option<String> {
    refusal(&foreground_target())
}

#[cfg(target_os = "windows")]
fn foreground_target() -> Target {
    let title = crate::browser_url::foreground_window_title().unwrap_or_default();
    let process = crate::browser_url::foreground_process_name().unwrap_or_default();
    let mut t = Target {
        title,
        process,
        ..Default::default()
    };
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let hwnd = GetForegroundWindow();
        if hwnd.0 != 0 {
            let target_elevated = crate::live::commands::window::window_process_elevated(hwnd);
            let ours = crate::live::commands::window::our_process_elevated();
            t.elevated_blocks_us =
                crate::live::commands::window::elevated_block_reason(target_elevated, ours)
                    .is_some();
        }
    }
    t.password_field = focused_is_password();
    t
}

#[cfg(not(target_os = "windows"))]
fn foreground_target() -> Target {
    Target::default()
}

/// UIA: is the focused control a password box? Unknown (API error) counts as no.
#[cfg(target_os = "windows")]
fn focused_is_password() -> bool {
    crate::desktop_native::ui_automation()
        .ok()
        .and_then(|a| a.get_focused_element().ok())
        .and_then(|e| e.is_password().ok())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_sentences_spoken_one_after_the_other_do_not_run_together() {
        assert_eq!(joiner(Some(Some('.')), false, "Please bring it."), " ");
        assert_eq!(joiner(Some(Some('d')), false, "and more"), " ");
        assert_eq!(joiner(Some(Some(' ')), true, "Next"), "", "there is a space already");
        assert_eq!(joiner(Some(Some('\n')), true, "Next"), "");
        assert_eq!(joiner(Some(None), true, "Next"), "", "an empty field never starts with a space");
        assert_eq!(joiner(Some(Some('(')), false, "inside"), "");
        assert_eq!(joiner(Some(Some('a')), false, ", then"), "", "punctuation stays attached");
        assert_eq!(joiner(None, true, "Next"), " ", "the field does not say, but NEXUS just typed here");
        assert_eq!(joiner(None, false, "Next"), "");
    }

    fn tgt(title: &str, process: &str) -> Target {
        Target {
            title: title.into(),
            process: process.into(),
            ..Default::default()
        }
    }

    #[test]
    fn protected_own_elevated_and_password_targets_are_refused() {
        assert!(refusal(&tgt("Untitled - Notepad", "notepad.exe")).is_none());
        assert!(refusal(&tgt("Inbox - Gmail - Brave", "brave.exe")).is_none());
        assert!(refusal(&tgt("1Password", "1password.exe")).is_some());
        assert!(refusal(&tgt("Online Banking", "brave.exe")).is_some());
        assert!(refusal(&tgt("NEXUS", "nexus.exe")).is_some());
        assert!(refusal(&Target {
            elevated_blocks_us: true,
            ..tgt("Admin shell", "cmd.exe")
        })
        .is_some());
        assert!(refusal(&Target {
            password_field: true,
            ..tgt("Sign in - Brave", "brave.exe")
        })
        .is_some());
    }

    #[test]
    fn chat_and_search_targets_are_single_line() {
        assert!(single_line_target(&tgt("WhatsApp", "whatsapp.root.exe")));
        assert!(single_line_target(&tgt("Search - Brave", "brave.exe")));
        for terminal in ["WindowsTerminal.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "mintty.exe"] {
            assert!(single_line_target(&tgt("build", terminal)), "{terminal}");
        }
        assert!(!single_line_target(&tgt(
            "Untitled - Notepad",
            "notepad.exe"
        )));
    }

    #[test]
    fn undo_backspaces_in_the_same_window_and_falls_back_to_ctrl_z_elsewhere() {
        let mut h = History::default();
        h.push(Insertion {
            chars: 12,
            title: "Notes".into(),
        });
        h.push(Insertion {
            chars: 5,
            title: "Notes".into(),
        });
        assert!(matches!(h.undo("Notes"), Undo::Backspace(5)));
        assert!(matches!(h.undo("Other window"), Undo::CtrlZ));
        assert!(matches!(h.undo("Notes"), Undo::Nothing));
    }

    #[test]
    fn history_is_bounded() {
        let mut h = History::default();
        for i in 0..80 {
            h.push(Insertion {
                chars: i,
                title: "t".into(),
            });
        }
        assert_eq!(h.items.len(), 50);
    }

    #[test]
    fn a_session_starts_fresh_and_times_out() {
        begin_session();
        assert!(!idle_expired());
        assert!(HISTORY.lock().unwrap().is_empty());
        let stop = IDLE_STOP.as_millis() as u64;
        assert!(!expired(stop - 1, 0));
        assert!(expired(stop, 0));
        assert!(expired(stop * 2, stop / 2));
    }

    #[test]
    fn stop_phrases_survive_stt_punctuation_and_an_address() {
        for p in [
            "Stop typing.",
            "stop typing",
            "Nexus, stop dictation.",
            "Okay, stop.",
            "Done typing!",
            "stand down please",
        ] {
            assert!(is_stop_phrase(p), "{p}");
        }
        for p in [
            "stop the music",
            "typing is fun",
            "please stop typing so loudly",
            "cancel my order",
        ] {
            assert!(!is_stop_phrase(p), "{p}");
        }
    }

    #[test]
    fn the_dictionary_file_is_parsed_defensively() {
        assert_eq!(
            parse_dictionary(r#"{"zinc":"Zync","":"x","empty":""}"#),
            vec![("zinc".to_string(), "Zync".to_string())]
        );
        assert!(parse_dictionary("not json").is_empty());
        assert!(load_dictionary(std::path::Path::new("Z:/definitely/not/here")).is_empty());
    }

    #[test]
    fn done_ends_dictation_but_a_sentence_with_done_in_it_is_typed() {
        for p in ["done", "Done.", "I'm done", "that's it", "That's all.", "Nexus, all done please", "finished"] {
            assert!(is_stop_phrase(p), "{p}");
        }
        for p in ["I am not done yet", "the work is done by friday", "done with the report and ready", "that is it for the meeting notes"] {
            assert!(!is_stop_phrase(p), "{p}");
        }
    }
}
