//! App packs (plan 251, phase A1): keyboard actions **named by data**, not by the closed `Action` enum.
//!
//! The core map (`map.rs`) keeps its 23 shared actions (new tab, copy, …). A pack adds actions that only
//! one application has — "Slack: open the channel switcher" — as `<app>.<action>` with a chord, a safety
//! level and where the chord came from. Pure data + lookup; sending goes through the router's gates
//! (`run_pack`), so a pack action gets the same protected-window, elevation and "still the same window
//! right before the keys go out" checks as every core action.
//!
//! A pack matches the foreground window by
//!   * a **domain** of the page in front, only when the foreground executable is a browser
//!     (`mail.google.com`, `github.com` — a sub-domain matches its parent: `gist.github.com` → `github.com`),
//!   * else an **executable** (`slack.exe`).
//! Browser executables cannot be claimed by a pack (it would apply to every site), and neither can
//! terminals/consoles (`Ctrl+C` interrupts there).
//!
//! Safety:
//!   * `safe`    — runs at once.
//!   * `confirm` — anything that sends, posts, deletes or closes. Never runs without `confirmed = true`.
//!   * `never`   — documented so NEXUS can say "I won't do that"; never sent.
//! A chord whose main key is Enter or Delete, or `Alt+F4`, cannot be marked `safe` (a load error).
//!
//! Every pack names its `source` and `licence`. Copyleft and non-commercial licences are load errors, so
//! a harvest can never ship GPL (Fechin/reference) or NC data by accident.

use std::collections::HashMap;

use once_cell::sync::Lazy;
use serde_json::Value;

use super::keys::{parse_chord, Chord, Modifier};
use super::map::{ShortcutMap, SEED};
use super::router::{self, Env, Outcome};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Safety {
    Safe,
    Confirm,
    Never,
}

impl Safety {
    fn parse(s: &str) -> Option<Safety> {
        match s {
            "safe" => Some(Safety::Safe),
            "confirm" => Some(Safety::Confirm),
            "never" => Some(Safety::Never),
            _ => None,
        }
    }
}

/// Licences a pack may carry. `own` = written by NEXUS from the vendor's public documentation.
const ALLOWED_LICENCES: &[&str] = &["MIT", "Apache-2.0", "MPL-2.0", "BSD-2-Clause", "BSD-3-Clause", "own"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackAction {
    pub id: String,
    pub chord: Chord,
    /// Short phrase for replies ("channel switcher").
    pub label: String,
    pub safety: Safety,
}

#[derive(Debug, Clone)]
pub struct Pack {
    pub app: String,
    pub display: String,
    pub exes: Vec<String>,
    pub domains: Vec<String>,
    pub source: String,
    pub licence: String,
    /// When / against which version the chords were checked by hand ("not checked live" is allowed).
    pub checked: String,
    pub actions: Vec<PackAction>,
}

#[derive(Debug, Default)]
pub struct AppPacks {
    packs: Vec<Pack>,
    by_exe: HashMap<String, usize>,
    by_domain: HashMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackLookup {
    Found { app: String, action: PackAction },
    /// A pack matches the window, but it has no such action.
    NoSuchAction { app: String },
    /// The action id names a different app than the one in front (`slack.x` while Discord is in front).
    OtherApp { wanted: String, front: Option<String> },
    /// No pack matches the window in front.
    NoPack,
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn is_host(s: &str) -> bool {
    !s.is_empty()
        && s.contains('.')
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// Enter (sends/submits in most apps), Delete, and Alt+F4 (closes the window).
fn is_risky_chord(c: &Chord) -> bool {
    const VK_ENTER: u16 = 0x0D;
    const VK_DELETE: u16 = 0x2E;
    const VK_F4: u16 = 0x73;
    c.vk == VK_ENTER || c.vk == VK_DELETE || (c.vk == VK_F4 && c.mods.contains(&Modifier::Alt))
}

/// Host of a page address, lower-case, without port: `https://Mail.Google.com:443/x` → `mail.google.com`.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = host.split(':').next()?.trim().trim_end_matches('.').to_lowercase();
    if is_host(&host) {
        Some(host)
    } else {
        None
    }
}

fn str_field(v: &Value, key: &str, ctx: &str) -> Result<String, String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or(format!("{ctx}: missing '{key}'"))
}

fn str_list(v: &Value, key: &str, ctx: &str) -> Result<Vec<String>, String> {
    match v.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(|s| s.trim().to_lowercase()).ok_or(format!("{ctx}: '{key}' has a non-string")))
            .collect(),
        Some(_) => Err(format!("{ctx}: '{key}' must be a list")),
    }
}

static PACKS_JSON: &str = include_str!("seed_packs.json");
/// Packs derived from MPL-2.0 data (keycut-data). MPL is file-level copyleft, so they live in their own file.
static PACKS_MPL_JSON: &str = include_str!("seed_packs_mpl.json");

/// The bundled packs (both files; an exe or host claimed in both is a load error). A load failure (caught by
/// `bundled_packs_are_valid`, so it cannot ship) degrades to no packs: every pack lookup is then `NoPack`.
pub static PACKS: Lazy<AppPacks> = Lazy::new(|| match AppPacks::from_jsons(&[PACKS_JSON, PACKS_MPL_JSON], &SEED) {
    Ok(p) => p,
    Err(e) => {
        tracing::error!("[SHORTCUT] app packs failed to load ({e}) - packs disabled");
        AppPacks::default()
    }
});

impl AppPacks {
    /// Parse and **validate** against the core map (`core` decides which executables are browsers and
    /// which are terminals). Every rule in the module comment is a load error, not a silent skip.
    pub fn from_json(text: &str, core: &ShortcutMap) -> Result<Self, String> {
        Self::from_jsons(&[text], core)
    }

    /// Several pack files loaded as one set: an app id, exe or host may appear only once across all of them.
    pub fn from_jsons(texts: &[&str], core: &ShortcutMap) -> Result<Self, String> {
        let mut out = AppPacks::default();
        for text in texts {
            out.add_json(text, core)?;
        }
        Ok(out)
    }

    fn add_json(&mut self, text: &str, core: &ShortcutMap) -> Result<(), String> {
        let root: Value = serde_json::from_str(text).map_err(|e| format!("packs json: {e}"))?;
        let list = root.get("packs").and_then(|v| v.as_array()).ok_or("packs: missing 'packs' list")?;
        let out = self;
        for p in list {
            let app = str_field(p, "app", "pack")?;
            let ctx = format!("pack '{app}'");
            if !is_id(&app) {
                return Err(format!("{ctx}: app id must be lower-case letters, digits or _"));
            }
            if out.packs.iter().any(|q| q.app == app) {
                return Err(format!("{ctx}: declared twice"));
            }
            let display = str_field(p, "display", &ctx)?;
            let source = str_field(p, "source", &ctx)?;
            let licence = str_field(p, "licence", &ctx)?;
            if !ALLOWED_LICENCES.contains(&licence.as_str()) {
                return Err(format!("{ctx}: licence '{licence}' is not allowed (allowed: {ALLOWED_LICENCES:?})"));
            }
            let checked = str_field(p, "checked", &ctx)?;
            let exes = str_list(p, "exes", &ctx)?;
            let domains = str_list(p, "domains", &ctx)?;
            if exes.is_empty() && domains.is_empty() {
                return Err(format!("{ctx}: needs at least one exe or domain"));
            }
            let idx = out.packs.len();
            for e in &exes {
                if !e.ends_with(".exe") {
                    return Err(format!("{ctx}: exe '{e}' must end in .exe"));
                }
                if core.family_of(e) == Some("browser") {
                    return Err(format!("{ctx}: '{e}' is a browser - use 'domains' instead"));
                }
                if core.is_no_global(e) {
                    return Err(format!("{ctx}: '{e}' is a terminal/console - packs may not target it"));
                }
                if out.by_exe.insert(e.clone(), idx).is_some() {
                    return Err(format!("{ctx}: exe '{e}' is claimed by two packs"));
                }
            }
            for d in &domains {
                if !is_host(d) {
                    return Err(format!("{ctx}: domain '{d}' must be a bare host like mail.google.com"));
                }
                if out.by_domain.insert(d.clone(), idx).is_some() {
                    return Err(format!("{ctx}: domain '{d}' is claimed by two packs"));
                }
            }
            let acts = p.get("actions").and_then(|v| v.as_object()).ok_or(format!("{ctx}: missing 'actions'"))?;
            if acts.is_empty() {
                return Err(format!("{ctx}: no actions"));
            }
            let mut actions: Vec<PackAction> = Vec::new();
            for (id, a) in acts {
                let actx = format!("{ctx}.{id}");
                if !is_id(id) {
                    return Err(format!("{actx}: action id must be lower-case letters, digits or _"));
                }
                let chord_text = str_field(a, "chord", &actx)?;
                let chord = parse_chord(&chord_text).map_err(|e| format!("{actx}: {e}"))?;
                let label = str_field(a, "label", &actx)?;
                let safety_text = str_field(a, "safety", &actx)?;
                let safety = Safety::parse(&safety_text)
                    .ok_or(format!("{actx}: safety must be safe, confirm or never (got '{safety_text}')"))?;
                if safety == Safety::Safe && is_risky_chord(&chord) {
                    return Err(format!("{actx}: {} sends/deletes/closes - it cannot be 'safe'", chord.display()));
                }
                if let Some(other) = actions.iter().find(|x| x.chord == chord) {
                    return Err(format!("{actx}: {} is already used by '{}'", chord.display(), other.id));
                }
                actions.push(PackAction { id: id.clone(), chord, label, safety });
            }
            out.packs.push(Pack { app, display, exes, domains, source, licence, checked, actions });
        }
        Ok(())
    }

    /// The pack for the window in front. `host` is the page host (only used when `exe` is a browser).
    pub fn pack_for(&self, core: &ShortcutMap, exe: &str, host: Option<&str>) -> Option<&Pack> {
        let exe = exe.to_lowercase();
        if core.family_of(&exe) == Some("browser") {
            let mut h = host?.to_lowercase();
            // Longest match first: mail.google.com before google.com.
            loop {
                if let Some(&i) = self.by_domain.get(&h) {
                    return self.packs.get(i);
                }
                match h.split_once('.') {
                    Some((_, rest)) if rest.contains('.') => h = rest.to_string(),
                    _ => return None,
                }
            }
        }
        self.by_exe.get(&exe).and_then(|&i| self.packs.get(i))
    }

    /// `action` is `app.action` or a bare `action` (then it means "in the app in front").
    pub fn lookup(&self, core: &ShortcutMap, exe: &str, host: Option<&str>, action: &str) -> PackLookup {
        let front = self.pack_for(core, exe, host);
        let (wanted_app, id) = match action.split_once('.') {
            Some((a, i)) => (Some(a), i),
            None => (None, action),
        };
        let Some(pack) = front else {
            return match wanted_app {
                Some(w) => PackLookup::OtherApp { wanted: w.to_string(), front: None },
                None => PackLookup::NoPack,
            };
        };
        if let Some(w) = wanted_app {
            if w != pack.app {
                return PackLookup::OtherApp { wanted: w.to_string(), front: Some(pack.app.clone()) };
            }
        }
        match pack.actions.iter().find(|a| a.id == id) {
            Some(a) => PackLookup::Found { app: pack.app.clone(), action: a.clone() },
            None => PackLookup::NoSuchAction { app: pack.app.clone() },
        }
    }

    /// Every runnable (not `never`) action for the window in front — for the Ghost planner (plan 251 A4).
    pub fn actions_for(&self, core: &ShortcutMap, exe: &str, host: Option<&str>) -> Vec<(String, PackAction)> {
        match self.pack_for(core, exe, host) {
            Some(p) => p
                .actions
                .iter()
                .filter(|a| a.safety != Safety::Never)
                .map(|a| (format!("{}.{}", p.app, a.id), a.clone()))
                .collect(),
            None => Vec::new(),
        }
    }
}

/// What happened to a pack action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackOutcome {
    /// The router ran (sent, or refused by one of its gates).
    Ran { app: String, label: String, out: Outcome },
    /// A `confirm` action asked for without confirmation: nothing sent.
    NeedsConfirm { app: String, label: String, chord: String },
    /// A `never` action: nothing sent.
    Refused { app: String, label: String },
    NotFound(PackLookup),
}

/// Run a pack action in the window in front, through the router's gates. `host` is read by the caller
/// (browser address) just before; the router still re-checks that the same window is in front before
/// sending. Pack actions are not verified (there is no cheap observable for app-specific features).
pub fn run_pack(
    env: &dyn Env,
    core: &ShortcutMap,
    packs: &AppPacks,
    action: &str,
    host: Option<&str>,
    confirmed: bool,
) -> PackOutcome {
    let (fg, identity, t0) = match router::front_gates(env) {
        Ok(v) => v,
        Err(out) => return PackOutcome::Ran { app: String::new(), label: action.to_string(), out },
    };
    let (app, pa) = match packs.lookup(core, &fg.exe, host, action) {
        PackLookup::Found { app, action } => (app, action),
        other => return PackOutcome::NotFound(other),
    };
    match pa.safety {
        Safety::Never => return PackOutcome::Refused { app, label: pa.label },
        Safety::Confirm if !confirmed => {
            return PackOutcome::NeedsConfirm { app, label: pa.label, chord: pa.chord.display() }
        }
        _ => {}
    }
    let out = match router::checked_send(env, &fg, identity, t0, &pa.chord, &|| None) {
        Ok(_) => Outcome::Sent {
            chord: pa.chord.display(),
            scope: super::map::Scope::Pack(app.clone()),
            verified: router::Verified::NotChecked,
            ms: env.now_ms().saturating_sub(t0),
        },
        Err(out) => out,
    };
    PackOutcome::Ran { app, label: pa.label, out }
}

/// One line for logs and replies. `Ok` = spoken success, `Err` = spoken reason.
pub fn spoken(action: &str, out: &PackOutcome) -> Result<String, String> {
    match out {
        PackOutcome::Ran { label, out: Outcome::Sent { .. }, .. } => {
            let mut c = label.chars();
            let first = c.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
            Ok(format!("{first}{}, sir.", c.as_str()))
        }
        PackOutcome::Ran { out, .. } => Err(match out {
            Outcome::Aborted(router::Abort::Blocked) => "That window is protected, sir.".into(),
            Outcome::Aborted(router::Abort::Elevated) => "That app runs as administrator, I can't type into it, sir.".into(),
            Outcome::Aborted(router::Abort::ForegroundChanged { .. }) => "The window changed, so I sent nothing, sir.".into(),
            Outcome::Aborted(router::Abort::Stopped) => "Stopped, sir.".into(),
            Outcome::Aborted(router::Abort::NoForeground) => "No window is in front, sir.".into(),
            Outcome::Failed(e) => format!("The keys could not be sent, sir: {e}"),
            _ => "That didn't work, sir.".into(),
        }),
        PackOutcome::NeedsConfirm { label, .. } => Err(format!("{label} needs your confirmation first, sir.")),
        PackOutcome::Refused { label, .. } => Err(format!("I won't do {label} by shortcut, sir.")),
        PackOutcome::NotFound(PackLookup::NoPack) => Err(format!("I don't know shortcuts for this app yet, sir ({action}).")),
        PackOutcome::NotFound(PackLookup::NoSuchAction { app }) => Err(format!("I don't have a '{action}' shortcut for {app}, sir.")),
        PackOutcome::NotFound(PackLookup::OtherApp { wanted, .. }) => Err(format!("That is a {wanted} shortcut and {wanted} isn't in front, sir.")),
        PackOutcome::NotFound(PackLookup::Found { .. }) => Err("That didn't work, sir.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::router::{Abort, Foreground};
    use std::cell::{Cell, RefCell};

    const GOOD: &str = r#"{"packs": [
      {"app": "slack", "display": "Slack", "exes": ["slack.exe"], "domains": ["app.slack.com"],
       "source": "test", "licence": "MIT", "checked": "test",
       "actions": {
         "channel_picker": {"chord": "Ctrl+K", "label": "channel switcher", "safety": "safe"},
         "unread_next": {"chord": "Alt+Shift+Down", "label": "next unread channel", "safety": "safe"},
         "send_message": {"chord": "Enter", "label": "send", "safety": "confirm"},
         "delete_message": {"chord": "Delete", "label": "delete the message", "safety": "never"}
       }},
      {"app": "gmail", "display": "Gmail", "domains": ["mail.google.com"],
       "source": "test", "licence": "MPL-2.0", "checked": "test",
       "actions": {"compose": {"chord": "C", "label": "new email", "safety": "safe"}}},
      {"app": "github", "display": "GitHub", "domains": ["github.com"],
       "source": "test", "licence": "own", "checked": "test",
       "actions": {"search": {"chord": "/", "label": "search", "safety": "safe"}}}
    ]}"#;

    fn packs() -> AppPacks {
        AppPacks::from_json(GOOD, &SEED).expect("test packs load")
    }

    #[test]
    fn bundled_packs_are_valid() {
        AppPacks::from_json(PACKS_JSON, &SEED).expect("seed_packs.json must parse and validate");
        AppPacks::from_json(PACKS_MPL_JSON, &SEED).expect("seed_packs_mpl.json must parse and validate");
        AppPacks::from_jsons(&[PACKS_JSON, PACKS_MPL_JSON], &SEED).expect("both pack files load together");
    }

    /// Harvested candidates (scripts/harvest-app-shortcuts.mjs) are not loaded by NEXUS, but they must pass the
    /// same loader, so promoting one into the shipped packs can never break the build.
    #[test]
    fn harvested_candidates_pass_the_loader() {
        let mit = include_str!("candidates/harvested_packs.json");
        let mpl = include_str!("candidates/harvested_packs_mpl.json");
        let all = AppPacks::from_jsons(&[mit, mpl], &SEED).expect("candidates must validate");
        assert!(all.packs.len() >= 10, "harvest produced {} packs", all.packs.len());
        // Every candidate says it has not been checked live yet.
        assert!(all.packs.iter().all(|p| p.checked.starts_with("not checked live")));
        // MPL data stays in the MPL file.
        let mpl_only = AppPacks::from_json(mpl, &SEED).unwrap();
        assert!(mpl_only.packs.iter().all(|p| p.licence == "MPL-2.0"));
        let mit_only = AppPacks::from_json(mit, &SEED).unwrap();
        assert!(mit_only.packs.iter().all(|p| p.licence == "MIT"));
    }

    #[test]
    fn two_files_cannot_claim_the_same_app_exe_or_host() {
        let a = r#"{"packs": [{"app": "a", "display": "A", "source": "s", "licence": "MIT", "checked": "c", "exes": ["x.exe"], "domains": ["x.com"], "actions": {"k": {"chord": "Ctrl+K", "label": "k", "safety": "safe"}}}]}"#;
        let same_exe = r#"{"packs": [{"app": "b", "display": "B", "source": "s", "licence": "MPL-2.0", "checked": "c", "exes": ["x.exe"], "actions": {"k": {"chord": "Ctrl+K", "label": "k", "safety": "safe"}}}]}"#;
        let same_host = r#"{"packs": [{"app": "b", "display": "B", "source": "s", "licence": "MPL-2.0", "checked": "c", "domains": ["x.com"], "actions": {"k": {"chord": "Ctrl+K", "label": "k", "safety": "safe"}}}]}"#;
        let same_app = r#"{"packs": [{"app": "a", "display": "A", "source": "s", "licence": "MIT", "checked": "c", "exes": ["y.exe"], "actions": {"k": {"chord": "Ctrl+K", "label": "k", "safety": "safe"}}}]}"#;
        assert!(AppPacks::from_jsons(&[a, same_exe], &SEED).is_err());
        assert!(AppPacks::from_jsons(&[a, same_host], &SEED).is_err());
        assert!(AppPacks::from_jsons(&[a, same_app], &SEED).is_err());
    }

    #[test]
    fn exe_and_domain_matching() {
        let p = packs();
        assert_eq!(p.pack_for(&SEED, "Slack.EXE", None).map(|x| x.app.as_str()), Some("slack"));
        // Browsers match by host only, longest suffix first.
        assert_eq!(p.pack_for(&SEED, "brave.exe", Some("mail.google.com")).map(|x| x.app.as_str()), Some("gmail"));
        assert_eq!(p.pack_for(&SEED, "chrome.exe", Some("gist.github.com")).map(|x| x.app.as_str()), Some("github"));
        assert_eq!(p.pack_for(&SEED, "msedge.exe", Some("app.slack.com")).map(|x| x.app.as_str()), Some("slack"));
        // Not a parent match on a bare second-level suffix, and no match on look-alikes.
        assert!(p.pack_for(&SEED, "brave.exe", Some("google.com")).is_none());
        assert!(p.pack_for(&SEED, "brave.exe", Some("notgithub.com")).is_none());
        assert!(p.pack_for(&SEED, "brave.exe", Some("github.com.evil.io")).is_none());
        // A browser with no known host matches nothing; a domain never matches a non-browser exe.
        assert!(p.pack_for(&SEED, "brave.exe", None).is_none());
        assert!(p.pack_for(&SEED, "notepad.exe", Some("mail.google.com")).is_none());
    }

    #[test]
    fn host_of_reads_addresses() {
        assert_eq!(host_of("https://Mail.Google.com:443/mail/u/0/#inbox").as_deref(), Some("mail.google.com"));
        assert_eq!(host_of("github.com/Engine-NEXUS").as_deref(), Some("github.com"));
        assert_eq!(host_of("https://user@app.slack.com/client").as_deref(), Some("app.slack.com"));
        assert_eq!(host_of("about:blank"), None);
        assert_eq!(host_of(""), None);
    }

    #[test]
    fn lookup_bare_and_qualified_ids() {
        let p = packs();
        assert!(matches!(p.lookup(&SEED, "slack.exe", None, "channel_picker"), PackLookup::Found { .. }));
        assert!(matches!(p.lookup(&SEED, "slack.exe", None, "slack.channel_picker"), PackLookup::Found { .. }));
        assert_eq!(
            p.lookup(&SEED, "slack.exe", None, "gmail.compose"),
            PackLookup::OtherApp { wanted: "gmail".into(), front: Some("slack".into()) }
        );
        assert_eq!(p.lookup(&SEED, "slack.exe", None, "nope"), PackLookup::NoSuchAction { app: "slack".into() });
        assert_eq!(p.lookup(&SEED, "notepad.exe", None, "compose"), PackLookup::NoPack);
    }

    #[test]
    fn actions_for_hides_never_actions() {
        let ids: Vec<String> = packs().actions_for(&SEED, "slack.exe", None).into_iter().map(|(id, _)| id).collect();
        assert!(ids.contains(&"slack.channel_picker".to_string()));
        assert!(ids.contains(&"slack.send_message".to_string()));
        assert!(!ids.contains(&"slack.delete_message".to_string()));
    }

    #[test]
    fn validation_rejects_bad_packs() {
        let one = |extra: &str, actions: &str| {
            AppPacks::from_json(
                &format!(
                    r#"{{"packs": [{{"app": "x", "display": "X", "source": "s", "licence": "MIT", "checked": "c", {extra}, "actions": {actions}}}]}}"#
                ),
                &SEED,
            )
        };
        let ok_act = r#"{"a": {"chord": "Ctrl+K", "label": "a", "safety": "safe"}}"#;
        assert!(one(r#""exes": ["x.exe"]"#, ok_act).is_ok(), "control case");
        assert!(one(r#""exes": ["brave.exe"]"#, ok_act).is_err(), "browser exe");
        assert!(one(r#""exes": ["cmd.exe"]"#, ok_act).is_err(), "console exe");
        assert!(one(r#""exes": ["windowsterminal.exe"]"#, ok_act).is_err(), "terminal exe");
        assert!(one(r#""exes": ["x"]"#, ok_act).is_err(), "exe without .exe");
        assert!(one(r#""domains": ["https://x.com"]"#, ok_act).is_err(), "domain with scheme");
        assert!(one(r#""exes": []"#, ok_act).is_err(), "no target");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Ctrl+Nope", "label": "a", "safety": "safe"}}"#).is_err(), "bad chord");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Ctrl+K", "label": "a"}}"#).is_err(), "no safety");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Ctrl+K", "label": "a", "safety": "maybe"}}"#).is_err(), "bad safety");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Enter", "label": "a", "safety": "safe"}}"#).is_err(), "Enter as safe");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Ctrl+Enter", "label": "a", "safety": "safe"}}"#).is_err(), "Ctrl+Enter as safe");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Shift+Delete", "label": "a", "safety": "safe"}}"#).is_err(), "Delete as safe");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Alt+F4", "label": "a", "safety": "safe"}}"#).is_err(), "Alt+F4 as safe");
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Enter", "label": "a", "safety": "confirm"}}"#).is_ok(), "Enter as confirm");
        assert!(
            one(r#""exes": ["x.exe"]"#, r#"{"a": {"chord": "Ctrl+K", "label": "a", "safety": "safe"}, "b": {"chord": "Ctrl+K", "label": "b", "safety": "safe"}}"#).is_err(),
            "same chord twice"
        );
        assert!(one(r#""exes": ["x.exe"]"#, r#"{"Bad-Id": {"chord": "Ctrl+K", "label": "a", "safety": "safe"}}"#).is_err(), "bad action id");
        // Licence gate.
        let lic = |l: &str| {
            AppPacks::from_json(
                &format!(r#"{{"packs": [{{"app": "x", "display": "X", "source": "s", "licence": "{l}", "checked": "c", "exes": ["x.exe"], "actions": {ok_act}}}]}}"#),
                &SEED,
            )
        };
        assert!(lic("GPL-3.0").is_err());
        assert!(lic("CC-BY-NC-SA-4.0").is_err());
        assert!(lic("Apache-2.0").is_ok());
        // Two packs claiming one exe / domain; missing source.
        let two = r#"{"packs": [
          {"app": "a", "display": "A", "source": "s", "licence": "MIT", "checked": "c", "exes": ["x.exe"], "actions": {"a": {"chord": "Ctrl+K", "label": "a", "safety": "safe"}}},
          {"app": "b", "display": "B", "source": "s", "licence": "MIT", "checked": "c", "exes": ["x.exe"], "actions": {"a": {"chord": "Ctrl+K", "label": "a", "safety": "safe"}}}]}"#;
        assert!(AppPacks::from_json(two, &SEED).is_err());
        let nosrc = r#"{"packs": [{"app": "a", "display": "A", "licence": "MIT", "checked": "c", "exes": ["x.exe"], "actions": {"a": {"chord": "Ctrl+K", "label": "a", "safety": "safe"}}}]}"#;
        assert!(AppPacks::from_json(nosrc, &SEED).is_err());
    }

    /// A fake desktop: `fg` is in front; `switch_after` makes the foreground change after N reads.
    struct Fake {
        fg: Foreground,
        reads: Cell<u32>,
        switch_after: Option<u32>,
        sent: RefCell<Vec<String>>,
        protected: bool,
    }

    impl Fake {
        fn new(exe: &str) -> Self {
            Fake {
                fg: Foreground { exe: exe.into(), title: "t".into(), hwnd: 7, elevated: false },
                reads: Cell::new(0),
                switch_after: None,
                sent: RefCell::new(Vec::new()),
                protected: false,
            }
        }
    }

    impl Env for Fake {
        fn foreground(&self) -> Option<Foreground> {
            let n = self.reads.get() + 1;
            self.reads.set(n);
            match self.switch_after {
                Some(k) if n > k => Some(Foreground { exe: "notepad.exe".into(), title: "x".into(), hwnd: 9, elevated: false }),
                _ => Some(self.fg.clone()),
            }
        }
        fn send(&self, chord: &Chord) -> Result<(), String> {
            self.sent.borrow_mut().push(chord.display());
            Ok(())
        }
        fn sleep_ms(&self, _ms: u64) {}
        fn now_ms(&self) -> u64 {
            0
        }
        fn stop_requested(&self) -> bool {
            false
        }
        fn self_elevated(&self) -> bool {
            false
        }
        fn is_protected(&self, _e: &str, _t: &str) -> bool {
            self.protected
        }
    }

    #[test]
    fn safe_action_is_sent_once() {
        let env = Fake::new("slack.exe");
        let out = run_pack(&env, &SEED, &packs(), "channel_picker", None, false);
        assert!(matches!(out, PackOutcome::Ran { out: Outcome::Sent { .. }, .. }), "{out:?}");
        assert_eq!(*env.sent.borrow(), vec!["Ctrl+K".to_string()]);
        assert_eq!(spoken("channel_picker", &out).unwrap(), "Channel switcher, sir.");
    }

    #[test]
    fn confirm_action_waits_for_confirmation() {
        let env = Fake::new("slack.exe");
        let out = run_pack(&env, &SEED, &packs(), "send_message", None, false);
        assert!(matches!(out, PackOutcome::NeedsConfirm { .. }), "{out:?}");
        assert!(env.sent.borrow().is_empty(), "nothing sent without confirmation");
        let out = run_pack(&env, &SEED, &packs(), "send_message", None, true);
        assert!(matches!(out, PackOutcome::Ran { out: Outcome::Sent { .. }, .. }), "{out:?}");
        assert_eq!(*env.sent.borrow(), vec!["Enter".to_string()]);
    }

    #[test]
    fn never_action_is_never_sent() {
        let env = Fake::new("slack.exe");
        for confirmed in [false, true] {
            let out = run_pack(&env, &SEED, &packs(), "delete_message", None, confirmed);
            assert!(matches!(out, PackOutcome::Refused { .. }), "{out:?}");
        }
        assert!(env.sent.borrow().is_empty());
    }

    #[test]
    fn window_change_before_send_sends_nothing() {
        let mut env = Fake::new("slack.exe");
        env.switch_after = Some(1); // the first read (gates 1-3) sees Slack, the re-check sees Notepad
        let out = run_pack(&env, &SEED, &packs(), "channel_picker", None, false);
        assert!(
            matches!(out, PackOutcome::Ran { out: Outcome::Aborted(Abort::ForegroundChanged { .. }), .. }),
            "{out:?}"
        );
        assert!(env.sent.borrow().is_empty(), "0 wrong-window sends");
    }

    #[test]
    fn protected_window_sends_nothing() {
        let mut env = Fake::new("slack.exe");
        env.protected = true;
        let out = run_pack(&env, &SEED, &packs(), "channel_picker", None, false);
        assert!(matches!(out, PackOutcome::Ran { out: Outcome::Aborted(Abort::Blocked), .. }), "{out:?}");
        assert!(env.sent.borrow().is_empty());
    }

    #[test]
    fn browser_domain_pack_runs_only_on_its_site() {
        let env = Fake::new("brave.exe");
        let out = run_pack(&env, &SEED, &packs(), "compose", Some("mail.google.com"), false);
        assert!(matches!(out, PackOutcome::Ran { out: Outcome::Sent { .. }, .. }), "{out:?}");
        let out = run_pack(&env, &SEED, &packs(), "compose", Some("www.youtube.com"), false);
        assert_eq!(out, PackOutcome::NotFound(PackLookup::NoPack));
        assert_eq!(env.sent.borrow().len(), 1);
    }
}
