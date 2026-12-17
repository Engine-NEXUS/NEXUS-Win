//! Windows Settings pages by name (plan 251, A2): "open bluetooth settings" opens `ms-settings:bluetooth`
//! directly, instead of guessing an app called "bluetooth settings".
//!
//! Pure table + matcher; the launch happens in `command_executor::resolve_and_open_app`, so every open path
//! (voice "open X", Ghost's open, planner `open` lines) gets it.
//!
//! Rules:
//!   * A phrase matches only when it says "settings" ("camera settings" opens the page; "camera" still opens
//!     the Camera app). A short list of names that are only ever settings pages ("windows update",
//!     "airplane mode", "night light") matches without the word.
//!   * Bare "settings" is NEXUS's own Command Hub and never reaches here (`intent_parser::is_settings_command`
//!     claims it first); "windows settings" / "pc settings" / "system settings" open the Settings home page.
//!   * Every link is checked by a test against the links Windows itself ships (`seen_on_build_26300.txt`,
//!     a read-only scan of the Settings program files), so no page is written from memory alone.
//!
//! The table is written for NEXUS from the Windows Settings app itself; no third-party data.

/// One Settings page: the `ms-settings:` link, the name NEXUS says, and the spoken names that open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub uri: &'static str,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
}

impl Page {
    pub fn link(&self) -> String {
        format!("ms-settings:{}", self.uri)
    }
}

/// The Settings home page. `ms-settings:home`, not bare `ms-settings:`: the bare link only brings an open Settings
/// window forward on whatever page it was showing (checked live 2026-12-17).
pub const HOME: Page = Page { uri: "home", name: "Windows Settings", aliases: &["windows", "pc", "system", "computer", "windows system"] };

/// Spoken names, lower-case, without "settings". The first alias is the most common way to say it.
pub const PAGES: &[Page] = &[
    // Devices
    Page { uri: "bluetooth", name: "Bluetooth", aliases: &["bluetooth", "bluetooth and devices", "bluetooth devices"] },
    Page { uri: "devices", name: "Bluetooth and devices", aliases: &["devices", "device"] },
    Page { uri: "printers", name: "Printers and scanners", aliases: &["printer", "printers", "printers and scanners", "scanner", "scanners"] },
    Page { uri: "mousetouchpad", name: "Mouse", aliases: &["mouse"] },
    Page { uri: "devices-touchpad", name: "Touchpad", aliases: &["touchpad", "trackpad"] },
    Page { uri: "camera", name: "Cameras", aliases: &["camera", "webcam"] },
    Page { uri: "autoplay", name: "AutoPlay", aliases: &["autoplay", "auto play"] },
    // System
    Page { uri: "display", name: "Display", aliases: &["display", "screen", "monitor", "resolution", "screen resolution", "brightness", "scale", "scaling"] },
    Page { uri: "nightlight", name: "Night light", aliases: &["night light", "nightlight", "night mode", "blue light"] },
    Page { uri: "sound", name: "Sound", aliases: &["sound", "audio", "speaker", "speakers", "output device"] },
    Page { uri: "apps-volume", name: "Volume mixer", aliases: &["volume mixer", "app volume", "volume"] },
    Page { uri: "notifications", name: "Notifications", aliases: &["notifications", "notification"] },
    Page { uri: "powersleep", name: "Power and battery", aliases: &["power", "sleep", "power and sleep", "power and battery", "screen timeout"] },
    Page { uri: "batterysaver", name: "Power and battery", aliases: &["battery", "battery saver", "energy saver"] },
    Page { uri: "storagesense", name: "Storage", aliases: &["storage", "disk space", "storage sense"] },
    Page { uri: "multitasking", name: "Multitasking", aliases: &["multitasking", "snap", "snap windows"] },
    Page { uri: "clipboard", name: "Clipboard", aliases: &["clipboard", "clipboard history"] },
    Page { uri: "about", name: "About", aliases: &["about", "about this pc", "system info", "pc info", "device specifications", "specs"] },
    Page { uri: "activation", name: "Activation", aliases: &["activation", "windows activation"] },
    Page { uri: "troubleshoot", name: "Troubleshoot", aliases: &["troubleshoot", "troubleshooter", "troubleshooting"] },
    Page { uri: "recovery", name: "Recovery", aliases: &["recovery", "reset this pc"] },
    Page { uri: "optionalfeatures", name: "Optional features", aliases: &["optional features"] },
    // Network
    Page { uri: "network", name: "Network and internet", aliases: &["network", "internet", "network and internet"] },
    Page { uri: "network-wifi", name: "Wi-Fi", aliases: &["wifi", "wi fi", "wireless"] },
    Page { uri: "network-ethernet", name: "Ethernet", aliases: &["ethernet"] },
    Page { uri: "network-vpn", name: "VPN", aliases: &["vpn"] },
    Page { uri: "network-proxy", name: "Proxy", aliases: &["proxy"] },
    Page { uri: "network-airplanemode", name: "Airplane mode", aliases: &["airplane mode", "aeroplane mode", "flight mode"] },
    Page { uri: "network-mobilehotspot", name: "Mobile hotspot", aliases: &["mobile hotspot", "hotspot"] },
    // Personalisation
    Page { uri: "personalization", name: "Personalization", aliases: &["personalization", "personalisation", "personalize"] },
    Page { uri: "personalization-background", name: "Background", aliases: &["background", "wallpaper", "desktop background"] },
    Page { uri: "colors", name: "Colors", aliases: &["colors", "colours", "color", "colour", "dark mode", "light mode", "accent color"] },
    Page { uri: "themes", name: "Themes", aliases: &["themes", "theme"] },
    Page { uri: "lockscreen", name: "Lock screen", aliases: &["lock screen"] },
    Page { uri: "personalization-start", name: "Start", aliases: &["start", "start menu"] },
    Page { uri: "taskbar", name: "Taskbar", aliases: &["taskbar", "task bar"] },
    Page { uri: "fonts", name: "Fonts", aliases: &["fonts", "font"] },
    // Apps
    Page { uri: "appsfeatures", name: "Installed apps", aliases: &["apps", "installed apps", "apps and features", "programs", "uninstall"] },
    Page { uri: "defaultapps", name: "Default apps", aliases: &["default apps", "default app"] },
    Page { uri: "defaultbrowsersettings", name: "Default apps", aliases: &["default browser"] },
    Page { uri: "startupapps", name: "Startup", aliases: &["startup apps", "startup", "startup programs"] },
    // Accounts
    Page { uri: "accounts", name: "Accounts", aliases: &["account", "accounts", "microsoft account"] },
    Page { uri: "yourinfo", name: "Your info", aliases: &["your info", "profile picture"] },
    Page { uri: "signinoptions", name: "Sign-in options", aliases: &["sign in options", "sign in", "signin options", "password", "pin", "windows hello", "fingerprint", "face unlock"] },
    Page { uri: "emailandaccounts", name: "Your accounts", aliases: &["email accounts", "email and accounts"] },
    Page { uri: "otherusers", name: "Other users", aliases: &["other users", "family and other users", "users"] },
    // Time and language
    Page { uri: "dateandtime", name: "Date and time", aliases: &["date and time", "date", "time", "clock", "time zone", "timezone"] },
    Page { uri: "regionlanguage", name: "Language and region", aliases: &["language", "region", "language and region", "region and language"] },
    Page { uri: "typing", name: "Typing", aliases: &["typing", "keyboard", "autocorrect", "spell check"] },
    Page { uri: "speech", name: "Speech", aliases: &["speech", "speech recognition"] },
    // Gaming
    Page { uri: "gaming-gamemode", name: "Game mode", aliases: &["game mode", "gaming"] },
    Page { uri: "gaming-gamebar", name: "Game bar", aliases: &["game bar", "xbox game bar"] },
    // Accessibility
    Page { uri: "easeofaccess", name: "Accessibility", aliases: &["accessibility", "ease of access"] },
    Page { uri: "easeofaccess-narrator", name: "Narrator", aliases: &["narrator", "screen reader"] },
    Page { uri: "easeofaccess-magnifier", name: "Magnifier", aliases: &["magnifier"] },
    Page { uri: "easeofaccess-highcontrast", name: "Contrast themes", aliases: &["contrast themes", "high contrast", "contrast"] },
    Page { uri: "easeofaccess-closedcaptioning", name: "Captions", aliases: &["captions", "closed captions", "subtitles"] },
    // Privacy and security
    Page { uri: "privacy", name: "Privacy and security", aliases: &["privacy", "privacy and security"] },
    Page { uri: "privacy-microphone", name: "Microphone privacy", aliases: &["microphone", "mic", "microphone privacy", "microphone access"] },
    Page { uri: "privacy-webcam", name: "Camera privacy", aliases: &["camera privacy", "camera access", "webcam privacy"] },
    Page { uri: "privacy-location", name: "Location", aliases: &["location", "location privacy", "gps"] },
    Page { uri: "windowsdefender", name: "Windows Security", aliases: &["windows security", "security", "virus protection", "virus and threat protection", "defender", "windows defender"] },
    // Windows Update
    Page { uri: "windowsupdate", name: "Windows Update", aliases: &["windows update", "windows updates", "update", "updates", "system update"] },
    Page { uri: "windowsupdate-history", name: "Update history", aliases: &["update history"] },
    Page { uri: "backup", name: "Windows Backup", aliases: &["backup", "back up", "windows backup"] },
    Page { uri: "developers", name: "Advanced", aliases: &["developer", "developers", "developer mode", "for developers"] },
];

/// Names that are only ever Settings pages, so they match without the word "settings".
const NO_SUFFIX_NEEDED: &[&str] = &[
    "windows update",
    "windows updates",
    "update history",
    "airplane mode",
    "aeroplane mode",
    "flight mode",
    "night light",
    "mobile hotspot",
    "default apps",
    "startup apps",
    "sign in options",
    "lock screen",
    "ease of access",
    "game mode",
    "optional features",
    "date and time",
    "volume mixer",
    "installed apps",
    "apps and features",
];

const SETTINGS_WORDS: &[&str] = &["settings", "setting", "options", "option", "preferences", "page", "panel"];

/// Normalise a spoken target: lower-case, punctuation and hyphens to spaces, single spaces.
fn normalise(text: &str) -> String {
    let cleaned: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '&' { c } else { ' ' })
        .collect();
    cleaned.replace('&', " and ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The Settings page a spoken open-target names, if any. `None` = not a Settings page (open it as an app).
pub fn page_for(target: &str) -> Option<&'static Page> {
    let n = normalise(target);
    let mut words: Vec<&str> = n.split_whitespace().collect();
    // Leading filler: "the", "my", "open" (planner lines sometimes repeat the verb).
    while matches!(words.first(), Some(&"the") | Some(&"my") | Some(&"open") | Some(&"go") | Some(&"to")) {
        words.remove(0);
    }
    // "settings for bluetooth", "settings of the display"
    let mut said_settings = false;
    if words.len() >= 3 && SETTINGS_WORDS.contains(&words[0]) && matches!(words[1], "for" | "of") {
        said_settings = true;
        words.drain(..2);
        while matches!(words.first(), Some(&"the") | Some(&"my")) {
            words.remove(0);
        }
    }
    // "bluetooth settings", "display settings page", "wifi options"
    while let Some(last) = words.last() {
        if SETTINGS_WORDS.contains(last) {
            said_settings = true;
            words.pop();
        } else {
            break;
        }
    }
    // "windows bluetooth settings" -> "bluetooth"; keep "windows update"/"windows security" whole.
    let phrase = words.join(" ");
    if phrase.is_empty() {
        return None; // bare "settings" belongs to NEXUS's Command Hub
    }
    let candidates: Vec<String> = match phrase.strip_prefix("windows ") {
        Some(rest) => vec![phrase.clone(), rest.to_string()],
        None => vec![phrase.clone()],
    };
    for c in &candidates {
        if HOME.aliases.contains(&c.as_str()) {
            return said_settings.then_some(&HOME);
        }
        if let Some(page) = PAGES.iter().find(|p| p.aliases.contains(&c.as_str())) {
            if said_settings || NO_SUFFIX_NEEDED.contains(&c.as_str()) {
                return Some(page);
            }
        }
    }
    None
}

/// Request frames before the page name: "can you open", "take me to", "show me", "i want to see".
const REQUEST_FRAMES: &[&str] = &[
    "can you", "could you", "would you", "will you", "please", "i want to", "i'd like to", "i would like to",
    "let me", "i need to",
];
const OPEN_VERBS: &[&str] = &[
    "open up", "open", "show me", "show", "go to", "take me to", "bring up", "pull up", "launch", "see", "get me",
    "get to", "jump to", "navigate to",
];

const LEAD_FILLERS: &[&str] = &[
    "yeah", "yes", "yep", "okay", "ok", "alright", "all right", "right", "well", "so", "and", "um", "uh", "hmm",
    "thank you", "thanks", "hey",
];

/// Things people say that mean "open this Settings page" without naming it (A0 / settings probe 2026-12-17).
/// Plain "check for updates" is NOT here: it could mean NEXUS's own updates.
const TASK_PHRASES: &[(&str, &str)] = &[
    ("check for windows updates", "windows update"),
    ("check for windows update", "windows update"),
    ("check windows update", "windows update"),
    ("check windows updates", "windows update"),
    ("update windows", "windows update"),
    ("install windows updates", "windows update"),
    ("windows updates", "windows update"),
    ("windows update", "windows update"),
    ("change my screen resolution", "display settings"),
    ("change the screen resolution", "display settings"),
    ("change screen resolution", "display settings"),
    ("change my resolution", "display settings"),
    ("change the resolution", "display settings"),
    ("change resolution", "display settings"),
    ("change my wallpaper", "background settings"),
    ("change the wallpaper", "background settings"),
    ("change wallpaper", "background settings"),
    ("change my desktop background", "background settings"),
    ("change my background", "background settings"),
    ("change the desktop background", "background settings"),
    ("change my default browser", "default browser settings"),
    ("change the default browser", "default browser settings"),
    ("change default browser", "default browser settings"),
];

/// A whole spoken request (wake word already removed) that asks for a Settings page, turned into the open
/// target the open-app path understands ("show me bluetooth settings" -> "bluetooth settings"). `None` when the
/// sentence is not a Settings request, so every other parser still sees it. Pure.
pub fn spoken_request(text: &str) -> Option<String> {
    let mut t = normalise(text);
    for suffix in [" please", " for me", " now"] {
        if let Some(rest) = t.strip_suffix(suffix) {
            t = rest.to_string();
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        // Room words before the request ("yeah, open windows settings", "thank you airplane mode settings":
        // live voice run 2026-12-17). Only stripped here, for Settings requests; "yes" answers elsewhere are
        // untouched.
        for filler in LEAD_FILLERS {
            if let Some(rest) = t.strip_prefix(&format!("{filler} ")) {
                t = rest.to_string();
                changed = true;
            }
        }
        for frame in REQUEST_FRAMES.iter().chain(OPEN_VERBS.iter()) {
            if let Some(rest) = t.strip_prefix(&format!("{frame} ")) {
                t = rest.to_string();
                changed = true;
            }
        }
    }
    if let Some((_, target)) = TASK_PHRASES.iter().find(|(said, _)| *said == t) {
        return Some((*target).to_string());
    }
    if page_for(&t).is_some() {
        return Some(t);
    }
    request_after_room_noise(&t)
}

/// Room audio sometimes comes before the request in the same capture ("getting my yeah open windows settings":
/// isolated voice run 2026-12-18). When an open verb sits inside the sentence and what follows it names a
/// Settings page, take that part, unless the words before it negate it ("don't open bluetooth settings").
/// The table match stays strict, so a sentence that merely mentions settings is not claimed. Pure.
fn request_after_room_noise(t: &str) -> Option<String> {
    let padded = format!(" {t} ");
    // The LAST open verb wins: what was said right before the microphone stopped is the request.
    let mut best: Option<(usize, usize)> = None;
    for verb in OPEN_VERBS {
        let needle = format!(" {verb} ");
        if let Some(i) = padded.rfind(&needle) {
            if i > 0 && best.is_none_or(|(b, _)| i > b) {
                best = Some((i, needle.len()));
            }
        }
    }
    let (i, len) = best?;
    let before = &padded[..i];
    const NEGATIONS: &[&str] = &[" not ", " never ", " don t ", " dont ", " stop ", " no "];
    if NEGATIONS.iter().any(|n| format!("{before} ").contains(n)) {
        return None;
    }
    let rest = padded[i + len..].trim();
    spoken_request(rest)
}

/// The page to actually open, and the line to say. With no wired adapter, `ms-settings:network-ethernet` does
/// NOTHING: Settings stays on whatever page it showed, or opens Home from cold (checked live 2026-12-17). So
/// NEXUS opens "Network and internet" instead and says why. An unknown check result (`None`) opens the page
/// as asked: never claim what was not seen. Pure.
pub fn ethernet_fallback(page: &'static Page, has_physical_ethernet: Option<bool>) -> (&'static Page, Option<String>) {
    if page.uri == "network-ethernet" && has_physical_ethernet == Some(false) {
        if let Some(network) = PAGES.iter().find(|p| p.uri == "network") {
            return (
                network,
                Some("This PC has no Ethernet adapter, sir, so I opened Network and internet settings instead.".to_string()),
            );
        }
    }
    (page, None)
}

/// Does this PC have a physical (not virtual) wired Ethernet adapter? The same test Windows' Network page
/// uses in effect: `Get-NetAdapter -Physical` with an 802.3 medium. `None` when the check itself failed.
#[cfg(windows)]
pub fn has_physical_ethernet() -> Option<bool> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-NetAdapter -Physical | Where-Object { $_.PhysicalMediaType -eq '802.3' } | Measure-Object).Count",
        ])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse::<u32>().ok().map(|n| n > 0)
}

/// What NEXUS says when it opens a page.
pub fn opened_line(page: &Page) -> String {
    if page.uri == HOME.uri {
        "Opening Windows Settings, sir.".to_string()
    } else {
        format!("Opening {} settings, sir.", page.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: &str = include_str!("seen_on_build_26300.txt");

    #[test]
    fn every_page_is_a_link_windows_itself_ships() {
        let seen: std::collections::HashSet<&str> =
            SEEN.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(str::trim).collect();
        assert!(seen.len() > 200, "scan file looks empty");
        for p in PAGES {
            assert!(seen.contains(p.uri), "ms-settings:{} is not in the scanned list", p.uri);
        }
    }

    /// Every page was opened on this laptop (Windows 11 build 26300, 2026-12-17) and the Settings breadcrumb was
    /// read with UI Automation (`live_build_26300.tsv`, titles only). The name NEXUS says must be the page Windows
    /// actually shows: the breadcrumb's last part (with "&" read as "and"), or a part of it.
    #[test]
    fn spoken_names_match_the_pages_windows_showed() {
        const LIVE: &str = include_str!("live_build_26300.tsv");
        let live: std::collections::HashMap<&str, &str> = LIVE
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| l.split_once('\t'))
            .map(|(u, c)| (u.trim(), c.trim()))
            .collect();
        // Machine-dependent: with no Ethernet adapter the link does not navigate at all (NEXUS opens Network
        // instead, see ethernet_fallback).
        const KNOWN_REDIRECTS: &[&str] = &["network-ethernet"];
        for p in PAGES.iter().chain(std::iter::once(&HOME)) {
            let crumb = live.get(p.uri).unwrap_or_else(|| panic!("ms-settings:{} was not checked live", p.uri));
            if KNOWN_REDIRECTS.contains(&p.uri) {
                continue;
            }
            assert!(!crumb.starts_with('<'), "ms-settings:{} did not open a page: {crumb}", p.uri);
            let parts: Vec<String> = crumb.split(" > ").map(|s| s.replace('&', "and").to_lowercase()).collect();
            let name = if p.uri == HOME.uri { "home".to_string() } else { p.name.to_lowercase() };
            // Equal, or one is the other plus more words: "Bluetooth" ~ "Bluetooth and devices",
            // "Microphone privacy" ~ "Microphone".
            let fits = |part: &String| {
                part == &name || part.starts_with(&format!("{name} ")) || name.starts_with(&format!("{part} "))
            };
            assert!(
                parts.iter().any(fits),
                "ms-settings:{} showed '{crumb}' but NEXUS would say '{}'",
                p.uri,
                p.name
            );
        }
    }

    #[test]
    fn spoken_requests_become_open_targets() {
        let s = |t: &str| spoken_request(t);
        assert_eq!(s("show me bluetooth settings").as_deref(), Some("bluetooth settings"));
        assert_eq!(s("bluetooth settings").as_deref(), Some("bluetooth settings"));
        assert_eq!(s("take me to bluetooth settings").as_deref(), Some("bluetooth settings"));
        assert_eq!(s("can you open bluetooth settings").as_deref(), Some("bluetooth settings"));
        assert_eq!(s("could you please open the wifi settings for me").as_deref(), Some("the wifi settings"));
        assert_eq!(s("i want to see my display settings").as_deref(), Some("my display settings"));
        assert_eq!(s("airplane mode settings").as_deref(), Some("airplane mode settings"));
        assert_eq!(s("check for windows updates").as_deref(), Some("windows update"));
        assert_eq!(s("update windows").as_deref(), Some("windows update"));
        assert_eq!(s("change my screen resolution").as_deref(), Some("display settings"));
        assert_eq!(s("change my wallpaper").as_deref(), Some("background settings"));
        assert_eq!(s("yeah. open windows settings").as_deref(), Some("windows settings"));
        assert_eq!(s("thank you airplane mode settings").as_deref(), Some("airplane mode settings"));
        assert_eq!(s("okay so can you open the bluetooth settings").as_deref(), Some("the bluetooth settings"));
        // Room audio before the request (isolated voice run 2026-12-18).
        assert_eq!(s("getting my yeah open windows settings").as_deref(), Some("windows settings"));
        assert_eq!(s("the match is on so take me to wifi settings").as_deref(), Some("wifi settings"));
        // Negated, past tense, or a mention without an open verb: not claimed.
        for t in [
            "don't open bluetooth settings",
            "please do not open the display settings",
            "i never open wifi settings",
            "i opened bluetooth settings yesterday",
            "my bluetooth settings are broken",
            "he said to open the door",
        ] {
            assert_eq!(s(t), None, "'{t}' must not be claimed");
        }
        // Not settings requests: left for every other parser.
        for t in ["settings", "open settings", "check for updates", "open camera", "show me the weather", "bluetooth", "update my notes", "take me home", "yeah", "thank you"] {
            assert_eq!(s(t), None, "'{t}' must not be claimed");
        }
    }

    #[test]
    fn ethernet_without_an_adapter_opens_network_and_says_why() {
        let eth = PAGES.iter().find(|p| p.uri == "network-ethernet").unwrap();
        let wifi = PAGES.iter().find(|p| p.uri == "network-wifi").unwrap();
        let (page, note) = ethernet_fallback(eth, Some(false));
        assert_eq!(page.uri, "network");
        assert!(note.unwrap().contains("no Ethernet adapter"));
        assert_eq!(ethernet_fallback(eth, Some(true)), (eth, None));
        assert_eq!(ethernet_fallback(eth, None), (eth, None), "a failed check must not claim there is no adapter");
        assert_eq!(ethernet_fallback(wifi, Some(false)), (wifi, None));
    }

    /// The 50 phrasings from the settings probe (docs/testing/app-knowledge/settings-phrases.jsonl), run through
    /// the real parser and then this table: each must reach the page it asks for, NEXUS's own settings, or an app.
    #[cfg(windows)]
    #[test]
    fn probe_phrases_reach_the_right_page_through_the_parser() {
        use crate::intent_parser::{parse_deterministic, ParsedIntent};
        const PROBE: &str = include_str!("../../../docs/testing/app-knowledge/settings-phrases.jsonl");
        let mut failures = Vec::new();
        for line in PROBE.lines().filter(|l| !l.trim().is_empty()) {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (text, want) = (v["text"].as_str().unwrap(), v["want"].as_str().unwrap());
            let got = match parse_deterministic(text).map(|r| r.intent) {
                Some(ParsedIntent::OpenSettings) => "nexus".to_string(),
                Some(ParsedIntent::OpenApp { target }) => match page_for(&target) {
                    Some(p) => p.uri.to_string(),
                    None => "app".to_string(),
                },
                other => format!("{other:?}"),
            };
            if got != want {
                failures.push(format!("'{text}': want {want}, got {got}"));
            }
        }
        assert!(failures.is_empty(), "{} of the probe phrases miss:\n{}", failures.len(), failures.join("\n"));
    }

    #[test]
    fn aliases_are_unique_and_normalised() {
        let mut all = std::collections::HashSet::new();
        for p in PAGES.iter().chain(std::iter::once(&HOME)) {
            assert!(!p.aliases.is_empty(), "{} has no aliases", p.uri);
            for a in p.aliases {
                assert_eq!(normalise(a), *a, "alias '{a}' must already be normalised");
                assert!(all.insert(*a), "alias '{a}' names two pages");
            }
        }
        for n in NO_SUFFIX_NEEDED {
            assert!(PAGES.iter().any(|p| p.aliases.contains(n)), "'{n}' is in NO_SUFFIX_NEEDED but names no page");
        }
    }

    fn uri(t: &str) -> Option<&'static str> {
        page_for(t).map(|p| p.uri)
    }

    #[test]
    fn settings_phrases_open_their_page() {
        assert_eq!(uri("bluetooth settings"), Some("bluetooth"));
        assert_eq!(uri("Bluetooth Settings."), Some("bluetooth"));
        assert_eq!(uri("the display settings"), Some("display"));
        assert_eq!(uri("my wi-fi settings"), Some("network-wifi"));
        assert_eq!(uri("wifi settings"), Some("network-wifi"));
        assert_eq!(uri("settings for bluetooth"), Some("bluetooth"));
        assert_eq!(uri("settings for the sound"), Some("sound"));
        assert_eq!(uri("windows bluetooth settings"), Some("bluetooth"));
        assert_eq!(uri("sound settings page"), Some("sound"));
        assert_eq!(uri("camera settings"), Some("camera"));
        assert_eq!(uri("camera privacy settings"), Some("privacy-webcam"));
        assert_eq!(uri("microphone settings"), Some("privacy-microphone"));
        assert_eq!(uri("printers & scanners settings"), Some("printers"));
        assert_eq!(uri("dark mode settings"), Some("colors"));
        assert_eq!(uri("windows security settings"), Some("windowsdefender"));
    }

    #[test]
    fn settings_only_names_need_no_suffix() {
        assert_eq!(uri("windows update"), Some("windowsupdate"));
        assert_eq!(uri("airplane mode"), Some("network-airplanemode"));
        assert_eq!(uri("night light"), Some("nightlight"));
        assert_eq!(uri("the lock screen"), Some("lockscreen"));
        assert_eq!(uri("date and time"), Some("dateandtime"));
    }

    #[test]
    fn app_names_and_nexus_settings_are_left_alone() {
        // Real apps keep opening as apps.
        for t in ["camera", "bluetooth", "clock", "calculator", "spotify", "display", "sound recorder", "windows security", "security", "mail", "start", "update"] {
            assert_eq!(uri(t), None, "'{t}' must stay an app (or not be a settings page)");
        }
        // Other apps' settings and NEXUS's own voice settings are not Windows pages.
        for t in ["zoom settings", "voice settings"] {
            assert_eq!(uri(t), None, "'{t}' must stay an app (or not be a settings page)");
        }
        // Bare "settings" is NEXUS's Command Hub; "nexus settings" too.
        for t in ["settings", "the settings", "setting", "nexus settings", "nexus"] {
            assert_eq!(uri(t), None, "'{t}' must not open Windows Settings");
        }
        // An unknown page is not guessed.
        assert_eq!(uri("spaceship settings"), None);
        assert_eq!(uri("spotify settings"), None);
    }

    #[test]
    fn windows_settings_opens_the_home_page() {
        for t in ["windows settings", "pc settings", "system settings", "the windows settings", "computer settings"] {
            assert_eq!(page_for(t), Some(&HOME), "{t}");
        }
        assert_eq!(page_for("windows"), None, "'windows' alone is not a settings request");
        assert_eq!(HOME.link(), "ms-settings:home");
        assert_eq!(opened_line(&HOME), "Opening Windows Settings, sir.");
    }

    #[test]
    fn spoken_line_names_the_page() {
        assert_eq!(opened_line(page_for("bluetooth settings").unwrap()), "Opening Bluetooth settings, sir.");
        assert_eq!(page_for("wifi settings").unwrap().link(), "ms-settings:network-wifi");
    }
}
