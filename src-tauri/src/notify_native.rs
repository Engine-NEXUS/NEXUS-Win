//! The computer's own notifications: Windows notification centre, macOS Notification Center, Linux D-Bus service.
//!
//! NEXUS has no message box of its own. The rest of NEXUS knows four things only: `show`, `remove`, `clear` and
//! `at_exit`; which system answers is decided here (`docs/features/266-understanding-and-actions-plan.md`, phase 6).
//!
//! - **One entry per subject.** A second report on the same subject replaces the first (`subject_tag`).
//! - **Only the opaque event id travels**, as `nexus://notify/open?event=<id>`; a click is resolved through the ledger.
//! - **A click reaches `on_click`**, set once at start. Text arrives bounded and, on Windows, is XML-escaped here.
//! - **When the system refuses**, `show` reports why. The alert stays in history; nothing else is drawn as a way out.
//!
//! What was and was not seen on a real machine: `docs/changes/274-native-notifications.md`.

use std::sync::OnceLock;

#[cfg(target_os = "linux")]
#[path = "notify_native/linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "notify_native/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "notify_native/windows.rs"]
mod system;

/// One alert as the system shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub event_id: String,
    /// From `subject_tag`: the same subject has the same tag, so a new report replaces the old one.
    pub tag: String,
    pub title: String,
    pub body: String,
    /// Only a failure: may ask to pass Do Not Disturb.
    pub urgent: bool,
    /// Update an entry that is still in the list, without a new banner. Shows nothing when the entry is gone.
    pub quiet: bool,
}

type Click = Box<dyn Fn(String) + Send + Sync>;
static ON_CLICK: OnceLock<Click> = OnceLock::new();

/// Set once at start, before the first alert (macOS hands over a click from before the start right away).
pub fn on_click(f: impl Fn(String) + Send + Sync + 'static) {
    if ON_CLICK.set(Box::new(f)).is_ok() {
        system::start();
    }
}

/// A click came back from the system. Only a valid activation id is passed on.
fn clicked(launch: &str) {
    if let (Some(id), Some(f)) = (crate::notify_activation::parse_activation(launch), ON_CLICK.get()) {
        f(id);
    }
}

/// Shows (or quietly updates) an alert. `done` hears whether the system took it, possibly later on another thread.
pub fn show(alert: Alert, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    if crate::notify_activation::activation_url(&alert.event_id).is_none() {
        return done(Err("not a ledger id".into()));
    }
    system::show(alert.bounded(), Box::new(done));
}

/// Takes a subject's entry out of the system's list (it was opened, dismissed or is over).
pub fn remove(tag: &str) {
    // Unit tests run under the real identity: they must not touch the owner's entries.
    if !cfg!(test) {
        system::remove(tag);
    }
}

/// Takes every NEXUS entry out of the system's list.
pub fn clear() {
    if !cfg!(test) {
        system::clear();
    }
}

/// NEXUS is closing. An entry whose click could not bring NEXUS back is taken out instead of left dead.
pub fn at_exit() {
    system::at_exit();
}

/// Same subject, same tag. Hashed: a subject holds thread and account ids. 16 characters, the most every Windows 10 takes.
pub fn subject_tag(entity_key: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(entity_key.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Which channel delivers an alert. Exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Toast,
    /// System notifications are switched off (`notifyNative` false): the alert stays in NEXUS history only.
    HistoryOnly,
}

pub fn channel_for(toast_enabled: bool) -> Channel {
    if toast_enabled {
        Channel::Toast
    } else {
        Channel::HistoryOnly
    }
}

const MAX_TITLE: usize = 120;
const MAX_BODY: usize = 240;

impl Alert {
    fn bounded(mut self) -> Self {
        let cut = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
        self.title = cut(&self.title, MAX_TITLE);
        self.body = cut(&self.body, MAX_BODY);
        self
    }
}

#[cfg(any(windows, test))]
fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Windows toast XML. `by_link` = Windows itself opens the `nexus://` link on a click, which also starts NEXUS when it
/// is closed; without it the click only reaches the NEXUS that showed the alert. The caller passes true only when the link
/// belongs to THIS copy, so another installed copy is never started. `scenario="urgent"`: the first such toast makes
/// Windows ask "Allow important notifications from NEXUS?"; once allowed, the banner also passes Do Not Disturb.
#[cfg(any(windows, test))]
fn toast_xml(alert: &Alert, by_link: bool) -> Option<String> {
    let url = crate::notify_activation::activation_url(&alert.event_id)?;
    let scenario = if alert.urgent { " scenario=\"urgent\"" } else { "" };
    let kind = if by_link { "protocol" } else { "foreground" };
    Some(format!(
        "<toast{scenario} activationType=\"{kind}\" launch=\"{}\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        xml_escape(&url),
        xml_escape(&alert.title),
        xml_escape(&alert.body),
    ))
}

/// Pure: does the registered open command (`"C:\\...\\nexus.exe" "%1"`) start this very program?
#[cfg(any(windows, test))]
fn command_starts(command: &str, exe: &str) -> bool {
    let plain = |s: &str| s.trim_start_matches(r"\\?\").to_lowercase();
    command
        .strip_prefix('"')
        .and_then(|c| c.split_once('"'))
        .is_some_and(|(program, _)| !exe.is_empty() && plain(program) == plain(exe))
}

/// The Windows identity toasts are shown under.
#[cfg(any(windows, test))]
const APP_ID: &str = crate::app_dirs::APP_ID;

/// Registry path (under HKCU) that gives the identity a display name so Windows shows the toast as "NEXUS".
#[cfg(any(windows, test))]
fn registration_path() -> String {
    format!("Software\\Classes\\AppUserModelId\\{APP_ID}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "ev_0123456789abcdef01234567";

    fn alert(title: &str, body: &str, urgent: bool) -> Alert {
        Alert { event_id: ID.into(), tag: subject_tag("k"), title: title.into(), body: body.into(), urgent, quiet: false }.bounded()
    }

    #[test]
    fn the_system_is_the_only_channel_unless_switched_off() {
        assert_eq!(channel_for(true), Channel::Toast);
        assert_eq!(channel_for(false), Channel::HistoryOnly);
    }

    #[test]
    fn the_toast_carries_only_the_activation_id_and_escaped_text() {
        let xml = toast_xml(&alert("Build <failed> & \"more\"", "owner/repo's run\u{7}", false), true).unwrap();
        // The scheme is profile-specific (`nexus://` in the personal build, `nexus-dev://` in the contributor build).
        let url = crate::notify_activation::activation_url(ID).unwrap();
        assert!(xml.contains(&format!("activationType=\"protocol\" launch=\"{url}\"")), "{xml}");
        assert!(xml.contains("Build &lt;failed&gt; &amp; &quot;more&quot;"));
        assert!(xml.contains("owner/repo&apos;s run<"));
        assert_eq!(xml.matches("<text>").count(), 2);
        assert!(!xml.contains("http"), "no arbitrary URL is ever put in the toast");
    }

    #[test]
    fn a_link_that_belongs_to_another_copy_is_not_used() {
        assert!(toast_xml(&alert("t", "b", false), false).unwrap().contains("activationType=\"foreground\""));
        let exe = r"C:\Users\me\AppData\Local\NEXUS\nexus.exe";
        assert!(command_starts(&format!("\"{exe}\" \"%1\""), exe));
        assert!(command_starts(&format!("\"{}\" \"%1\"", exe.to_uppercase()), &format!(r"\\?\{exe}")));
        assert!(!command_starts(r#""D:\dev\nexus.exe" "%1""#, exe));
        assert!(!command_starts("", exe) && !command_starts("\"\" \"%1\"", ""));
    }

    #[test]
    fn only_urgent_toasts_ask_to_pass_do_not_disturb() {
        assert!(toast_xml(&alert("t", "b", true), true).unwrap().starts_with("<toast scenario=\"urgent\" "));
        assert!(!toast_xml(&alert("t", "b", false), true).unwrap().contains("scenario"), "a recovery must not break through");
    }

    #[test]
    fn a_non_ledger_id_is_refused_before_any_system_sees_it() {
        for bad in ["not-an-id", "ev_x\" onclick=\"y"] {
            let a = Alert { event_id: bad.into(), ..alert("t", "b", false) };
            assert_eq!(toast_xml(&a, true), None);
            let (tx, rx) = std::sync::mpsc::channel();
            show(a, move |r| tx.send(r).unwrap());
            assert!(rx.recv().unwrap().is_err());
        }
    }

    #[test]
    fn text_is_bounded_and_has_no_control_characters() {
        let a = alert(&"t".repeat(500), &format!("\u{7}{}", "b".repeat(900)), false);
        assert_eq!((a.title.len(), a.body.as_str()), (120, "b".repeat(240).as_str()));
    }

    #[test]
    fn one_subject_has_one_short_tag_that_does_not_show_the_subject() {
        let t = subject_tag("github|owner/repo|pr|7");
        assert_eq!(t, subject_tag("github|owner/repo|pr|7"));
        assert_ne!(t, subject_tag("github|owner/repo|pr|8"));
        assert!(t.len() == 16 && t.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn the_registration_stays_inside_the_apps_own_key() {
        let p = registration_path();
        assert_eq!(p, format!("Software\\Classes\\AppUserModelId\\{}", crate::app_dirs::APP_ID));
        assert!(!p.contains(".."));
    }
}
