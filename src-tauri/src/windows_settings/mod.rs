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
        // Machine-dependent redirect: a laptop with no Ethernet adapter shows Wi-Fi.
        const KNOWN_REDIRECTS: &[&str] = &["network-ethernet"];
        for p in PAGES.iter().chain(std::iter::once(&HOME)) {
            let crumb = live.get(p.uri).unwrap_or_else(|| panic!("ms-settings:{} was not checked live", p.uri));
            assert!(!crumb.starts_with('<'), "ms-settings:{} did not open a page: {crumb}", p.uri);
            if KNOWN_REDIRECTS.contains(&p.uri) {
                continue;
            }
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
