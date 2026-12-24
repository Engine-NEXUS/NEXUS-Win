//! Windows notification centre (WinRT toasts).
//!
//! Needs an AppUserModelID with a display name (per user, under HKCU, by `ensure_registered`; nothing else is touched).

use super::{clicked, command_starts, registration_path, toast_xml, Alert, APP_ID};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use windows::core::{IInspectable, Interface, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    NotificationSetting, ToastActivatedEventArgs, ToastNotification, ToastNotificationHistory, ToastNotificationManager,
};

const GROUP: &str = "alerts";

/// The click handler lives on the toast object: the newest one per subject is kept for as long as NEXUS runs.
static LIVE: LazyLock<Mutex<HashMap<String, ToastNotification>>> = LazyLock::new(Default::default);

fn live() -> std::sync::MutexGuard<'static, HashMap<String, ToastNotification>> {
    LIVE.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn start() {}

fn ensure_registered() -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(registration_path()).map_err(|e| e.to_string())?;
    key.set_value("DisplayName", &"NEXUS").map_err(|e| e.to_string())?;
    key.set_value("ShowInSettings", &1u32).map_err(|e| e.to_string())
}

/// Is the `nexus://` link registered to this very program? Then a click also works after NEXUS was closed.
fn link_is_ours() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let path = format!("Software\\Classes\\{}\\shell\\open\\command", crate::app_dirs::DEEP_LINK_SCHEME);
    let command: Result<String, _> = RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).and_then(|k| k.get_value(""));
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    command.is_ok_and(|c| command_starts(&c, &exe))
}

fn history() -> windows::core::Result<ToastNotificationHistory> {
    ToastNotificationManager::History()
}

fn still_listed(tag: &str) -> bool {
    let find = || -> windows::core::Result<bool> {
        let list = history()?.GetHistoryWithId(HSTRING::from(APP_ID))?;
        for i in 0..list.Size()? {
            if list.GetAt(i)?.Tag()?.to_string() == tag {
                return Ok(true);
            }
        }
        Ok(false)
    };
    find().unwrap_or(false)
}

fn refusal(s: NotificationSetting) -> Option<&'static str> {
    match s {
        NotificationSetting::Enabled => None,
        NotificationSetting::DisabledForApplication => Some("Notifications from NEXUS are switched off in Windows. Settings > System > Notifications > NEXUS."),
        NotificationSetting::DisabledForUser => Some("Notifications are switched off in Windows. Settings > System > Notifications."),
        NotificationSetting::DisabledByGroupPolicy => Some("Notifications are switched off by your organisation."),
        _ => Some("Windows does not allow notifications from NEXUS."),
    }
}

fn try_show(alert: &Alert) -> Result<(), String> {
    // The code, not the text: Windows often has no text for these.
    let e = |e: windows::core::Error| format!("Windows did not take the notification ({:?})", e.code());
    ensure_registered()?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(HSTRING::from(APP_ID)).map_err(e)?;
    // Windows cannot answer before the first toast of a new identity: an error here is not a refusal.
    if let Some(why) = notifier.Setting().ok().and_then(refusal) {
        return Err(why.into());
    }
    if alert.quiet && !still_listed(&alert.tag) {
        return Ok(());
    }
    let xml = toast_xml(alert, link_is_ours()).ok_or("not a ledger id")?;
    let doc = XmlDocument::new().map_err(e)?;
    doc.LoadXml(HSTRING::from(xml)).map_err(e)?;
    let toast = ToastNotification::CreateToastNotification(&doc).map_err(e)?;
    toast.SetTag(HSTRING::from(alert.tag.as_str())).map_err(e)?;
    toast.SetGroup(HSTRING::from(GROUP)).map_err(e)?;
    toast.SetSuppressPopup(alert.quiet).map_err(e)?;
    toast
        .Activated(TypedEventHandler::new(|_: &Option<ToastNotification>, args: &Option<IInspectable>| {
            if let Some(a) = args.as_ref().and_then(|a| a.cast::<ToastActivatedEventArgs>().ok()) {
                if let Ok(launch) = a.Arguments() {
                    clicked(&launch.to_string());
                }
            }
            Ok(())
        }))
        .map_err(e)?;
    notifier.Show(&toast).map_err(e)?;
    live().insert(alert.tag.clone(), toast);
    Ok(())
}

pub fn show(alert: Alert, done: Box<dyn FnOnce(Result<(), String>) + Send>) {
    done(try_show(&alert));
}

pub fn remove(tag: &str) {
    live().remove(tag);
    // An entry that is already gone is an error for Windows and nothing to us.
    let _ = history().and_then(|h| h.RemoveGroupedTagWithId(HSTRING::from(tag), HSTRING::from(GROUP), HSTRING::from(APP_ID)));
}

pub fn clear() {
    live().clear();
    let _ = history().and_then(|h| h.ClearWithId(HSTRING::from(APP_ID)));
}

pub fn at_exit() {
    if !link_is_ours() {
        clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Manual device check (`cargo test --lib -- --ignored manual_toast_smoke --nocapture`): shows real toasts through
    /// the same code the app uses and reports what Windows put in the notification centre.
    #[test]
    #[ignore = "shows a real toast on the desktop"]
    fn manual_toast_smoke() {
        let tag = crate::notify_native::subject_tag("smoke");
        let mut a = Alert {
            event_id: "ev_0123456789abcdef01234567".into(),
            tag: tag.clone(),
            title: "PR failed in selftest (Rust smoke test)".into(),
            body: "nexus-test/selftest - run 1".into(),
            urgent: true,
            quiet: false,
        };
        try_show(&a).expect("toast could not be shown");
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert!(still_listed(&tag), "Windows did not keep the toast");
        a.body = "nexus-test/selftest - run 2".into();
        a.quiet = true;
        try_show(&a).expect("toast could not be updated");
        std::thread::sleep(std::time::Duration::from_secs(1));
        let list = history().and_then(|h| h.GetHistoryWithId(HSTRING::from(APP_ID))).expect("history");
        let same = (0..list.Size().unwrap()).filter(|i| list.GetAt(*i).unwrap().Tag().unwrap().to_string() == tag).count();
        assert_eq!(same, 1, "two reports on one subject are one entry");
        remove(&tag);
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert!(!still_listed(&tag), "the entry was not removed");
    }
}
