//! What the user sees for each coding agent NEXUS found on this laptop: connected or not, and whether it has actually
//! reported yet. `agent_autohook` installs the hooks by itself; this module answers "did it work?" without a guess.
//!
//! Pure over its inputs (which agents are present, which have a hook, which have reported an event), so it is tested
//! without touching the user's files. A hook that is written but never fires is shown as "waiting", never as working.
use crate::agent_hooks::{Agent, ALL_AGENTS};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    /// The hook is installed and the agent has reported at least one event since NEXUS started.
    Reporting,
    /// The hook is installed; the agent has not reported yet (it must be restarted or used once).
    WaitingForFirstEvent,
    /// The agent is here but has no NEXUS hook (auto-connect is off, or it failed).
    NotConnected,
    /// No hook mechanism exists for it (Trae): only its processes and window can be watched.
    ObserveOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub name: &'static str,
    pub label: &'static str,
    pub link: Link,
    /// One plain sentence for the user.
    pub note: String,
    /// When this agent last reported anything (Unix ms), kept across restarts. `None` = never, or not known.
    pub last_seen_ms: Option<u64>,
    /// How a task given by voice reaches it on this computer.
    pub tasks: crate::coder::registry::TaskWay,
}

/// Pure: the state of one present agent.
pub fn link_state(agent: Agent, hook_installed: bool, reported: bool) -> Link {
    if agent.observe_only() {
        return Link::ObserveOnly;
    }
    match (hook_installed, reported) {
        // an event proves the path works even when the file check cannot see the hook (Devin shares Claude's)
        (_, true) => Link::Reporting,
        (true, false) => Link::WaitingForFirstEvent,
        (false, false) => Link::NotConnected,
    }
}

fn note(agent: Agent, link: Link) -> String {
    match link {
        Link::Reporting => "Connected and reporting.".into(),
        Link::WaitingForFirstEvent => format!("Connected. {} Nothing has been reported yet.", agent.restart_note()),
        Link::NotConnected => "Found, but not connected. Press Connect now, or say \"hook up all agents\".".into(),
        Link::ObserveOnly => format!("{} NEXUS watches its window and processes instead.", agent.restart_note()),
    }
}

/// Pure: one row per present agent, in `ALL_AGENTS` order. Agents that are not on this laptop are left out.
/// (The app uses [`rows_with_seen`]; this short form keeps the tests readable.)
#[cfg(test)]
pub fn rows(present: &[Agent], hook_installed: impl Fn(Agent) -> bool, reported: impl Fn(Agent) -> bool) -> Vec<Row> {
    rows_with_seen(present, hook_installed, |a| reported(a).then_some(0))
}

/// [`rows`] with the time of the last report (0 = reported, time unknown). Pure.
pub fn rows_with_seen(present: &[Agent], hook_installed: impl Fn(Agent) -> bool, last_seen: impl Fn(Agent) -> Option<u64>) -> Vec<Row> {
    ALL_AGENTS
        .iter()
        .copied()
        .filter(|a| present.contains(a))
        .map(|a| {
            let seen = last_seen(a);
            let link = link_state(a, hook_installed(a), seen.is_some());
            Row { name: a.name(), label: a.label(), link, note: note(a, link), last_seen_ms: seen.filter(|t| *t > 0), tasks: crate::agent_task::way(a.name()) }
        })
        .collect()
}

// ─── Proof that survives a restart (plan agent-hooks/01, P1) ─────────────────────────────────────────────────────
// Before this, "reporting" meant "reported since NEXUS last started", so after every restart each agent looked
// "waiting" again and a hook broken for days looked the same as one not used yet.

/// What NEXUS remembers per agent (file `agent_last_seen.json` in its data folder; names and times only).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Seen {
    /// Last report of any kind, Unix ms (0 = never).
    #[serde(default)]
    pub last_ms: u64,
    /// When this agent was first seen connected but silent (0 = not waiting).
    #[serde(default)]
    pub waiting_since_ms: u64,
    /// The day (YYYY-MM-DD) the owner was last reminded about it.
    #[serde(default)]
    pub reminded_day: String,
    /// Codex only: a report came through Codex's own hooks file, so `notify` is now a second copy of each stop.
    #[serde(default)]
    pub via_hooks_file: bool,
}

pub type SeenMap = std::collections::BTreeMap<String, Seen>;

/// A silent agent is mentioned only after this long (time to restart it on its own) and at most once a day.
pub const REMIND_AFTER_MS: u64 = 2 * 60 * 60 * 1000;

fn seen_path() -> Option<std::path::PathBuf> {
    // tests drive the real webhook handler: they must never write into the owner's data folder
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("nexus-test-agent-last-seen-{}.json", std::process::id())));
    }
    crate::app_dirs::nexus_data_dir().map(|d| d.join("agent_last_seen.json"))
}

static SEEN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load_seen() -> SeenMap {
    seen_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_seen(map: &SeenMap) {
    let Some(p) = seen_path() else { return };
    if let Ok(text) = serde_json::to_string_pretty(map) {
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// Pure: a report updates the record. `via_hooks_file` = the body came from a hooks file (it names its event).
pub fn mark_seen(map: &mut SeenMap, agent: Agent, now_ms: u64, via_hooks_file: bool) {
    let e = map.entry(agent.name().to_string()).or_default();
    e.last_ms = now_ms;
    e.waiting_since_ms = 0;
    if via_hooks_file {
        e.via_hooks_file = true;
    }
}

/// An accepted agent event: remember it on disk (one small file write).
pub fn note_event(agent: Agent, body: &str) {
    let _g = SEEN_LOCK.lock();
    let mut map = load_seen();
    mark_seen(&mut map, agent, crate::agent_hooks::now_ms(), body_is_from_hooks_file(body));
    save_seen(&map);
}

/// Pure: hooks files (Claude-style) send JSON naming the event; Codex's `notify` sends nothing on input.
pub fn body_is_from_hooks_file(body: &str) -> bool {
    body.contains("hook_event_name") || body.contains("hookEventName")
}

/// Pure: a Codex stop from `notify` (empty input) once Codex's hooks file is known to report: the same finish again.
/// Dropped so it is announced once (live 2026-12-12: both routes are installed until the owner approves the hooks).
pub fn is_codex_duplicate(agent: Agent, event: Option<&str>, body: &str, map: &SeenMap) -> bool {
    agent == Agent::Codex && event == Some("stop") && body.trim().is_empty() && map.get(agent.name()).is_some_and(|s| s.via_hooks_file)
}

/// Pure: who to remind today. A connected agent that has never reported (or not since its hook was written) for
/// `REMIND_AFTER_MS` gets one line naming the step; at most once a day each. Updates `map`.
pub fn reminders(rows: &[Row], map: &mut SeenMap, now_ms: u64, today: &str) -> Vec<String> {
    let mut out = Vec::new();
    for r in rows {
        let e = map.entry(r.name.to_string()).or_default();
        if r.link != Link::WaitingForFirstEvent {
            e.waiting_since_ms = 0;
            continue;
        }
        if e.waiting_since_ms == 0 {
            e.waiting_since_ms = now_ms;
            continue;
        }
        if now_ms.saturating_sub(e.waiting_since_ms) >= REMIND_AFTER_MS && e.reminded_day != today {
            e.reminded_day = today.to_string();
            let step = crate::agent_hooks::Agent::from_name(r.name).map(|a| a.restart_note()).unwrap_or("");
            out.push(format!("{} is connected but has not reported anything yet, sir. {step}", r.label));
        }
    }
    out
}

/// Glue for the autohook loop: the reminder lines due now (and the record saved). `today` is the local date
/// ("2026-12-16"), passed in so this file needs no date library (it is also compiled by the offline agent-watch tests).
pub fn due_reminders(rows: &[Row], today: &str) -> Vec<String> {
    let _g = SEEN_LOCK.lock();
    let mut map = load_seen();
    let out = reminders(rows, &mut map, crate::agent_hooks::now_ms(), today);
    save_seen(&map);
    out
}

/// Pure: the sentence spoken once after the first scan, so a new user knows what was set up and what is left to do.
pub fn first_run_summary(rows: &[Row]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let names = |l: Link| rows.iter().filter(|r| r.link == l).map(|r| r.label).collect::<Vec<_>>();
    let join = |v: Vec<&str>| match v.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [a, b] => format!("{a} and {b}"),
        many => format!("{} and {}", many[..many.len() - 1].join(", "), many[many.len() - 1]),
    };
    let ok = names(Link::Reporting);
    let wait = names(Link::WaitingForFirstEvent);
    let bad = names(Link::NotConnected);
    let mut parts = Vec::new();
    if !ok.is_empty() {
        parts.push(format!("{} {} reporting", join(ok.clone()), if ok.len() == 1 { "is" } else { "are" }));
    }
    if !wait.is_empty() {
        parts.push(format!("{} {} connected, restart {} once", join(wait.clone()), if wait.len() == 1 { "is" } else { "are" }, if wait.len() == 1 { "it" } else { "them" }));
    }
    if !bad.is_empty() {
        parts.push(format!("{} could not be connected", join(bad)));
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!("Agent check done, sir: {}.", parts.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hook_that_never_fired_is_waiting_not_working() {
        assert_eq!(link_state(Agent::Claude, true, false), Link::WaitingForFirstEvent);
        assert_eq!(link_state(Agent::Claude, true, true), Link::Reporting);
        assert_eq!(link_state(Agent::Claude, false, false), Link::NotConnected);
    }

    #[test]
    fn an_event_proves_the_path_even_without_a_visible_hook() {
        assert_eq!(link_state(Agent::Devin, false, true), Link::Reporting);
    }

    #[test]
    fn trae_is_always_observe_only() {
        assert_eq!(link_state(Agent::Trae, false, false), Link::ObserveOnly);
        assert_eq!(link_state(Agent::Trae, true, true), Link::ObserveOnly);
    }

    #[test]
    fn only_agents_on_this_laptop_get_a_row_in_a_stable_order() {
        let r = rows(&[Agent::OpenCode, Agent::Claude, Agent::Antigravity], |a| a != Agent::OpenCode, |a| a == Agent::Claude);
        let names: Vec<&str> = r.iter().map(|x| x.name).collect();
        assert_eq!(names, ["claude", "antigravity", "opencode"]);
        assert_eq!(r[0].link, Link::Reporting);
        assert_eq!(r[1].link, Link::WaitingForFirstEvent);
        assert_eq!(r[2].link, Link::NotConnected);
        assert!(rows(&[], |_| true, |_| true).is_empty());
    }

    #[test]
    fn the_first_run_line_names_every_agent_once_and_says_what_is_left() {
        let r = rows(&[Agent::Claude, Agent::Antigravity, Agent::OpenCode], |a| a != Agent::OpenCode, |a| a == Agent::Claude);
        let s = first_run_summary(&r).unwrap();
        assert!(s.contains("Claude Code is reporting"), "{s}");
        assert!(s.contains("Antigravity is connected, restart it once"), "{s}");
        assert!(s.contains("OpenCode could not be connected"), "{s}");
        for l in ["Claude Code", "Antigravity", "OpenCode"] {
            assert_eq!(s.matches(l).count(), 1, "{l} in {s}");
        }
    }

    #[test]
    fn plural_wording_and_silence_when_nothing_is_found() {
        let r = rows(&[Agent::Claude, Agent::Codex], |_| true, |_| false);
        assert!(first_run_summary(&r).unwrap().contains("Claude Code and Codex are connected, restart them once"));
        assert!(first_run_summary(&[]).is_none());
    }

    #[test]
    fn a_report_is_remembered_and_codex_notify_becomes_a_duplicate_only_after_its_hooks_file_reported() {
        let mut m = SeenMap::new();
        assert!(!is_codex_duplicate(Agent::Codex, Some("stop"), "", &m), "before any hooks-file report, notify counts");
        mark_seen(&mut m, Agent::Codex, 10, body_is_from_hooks_file(r#"{"hook_event_name":"Stop"}"#));
        assert!(is_codex_duplicate(Agent::Codex, Some("stop"), "", &m));
        assert!(!is_codex_duplicate(Agent::Codex, Some("stop"), r#"{"hook_event_name":"Stop"}"#, &m), "the hooks-file stop itself stays");
        assert!(!is_codex_duplicate(Agent::Codex, Some("start"), "", &m));
        assert!(!is_codex_duplicate(Agent::Claude, Some("stop"), "", &m));
        assert_eq!(m["codex"].last_ms, 10);
    }

    #[test]
    fn a_silent_agent_is_reminded_once_a_day_after_two_hours_and_a_reporting_one_never() {
        let mk = |link: Link| Row { name: "codex", label: "Codex", link, note: String::new(), last_seen_ms: None, tasks: crate::coder::registry::TaskWay::Window };
        let waiting = [mk(Link::WaitingForFirstEvent)];
        let mut m = SeenMap::new();
        let h = 60 * 60 * 1000;
        assert!(reminders(&waiting, &mut m, 1_000, "2026-12-12").is_empty(), "first sight only starts the clock");
        assert!(reminders(&waiting, &mut m, 1_000 + h, "2026-12-12").is_empty(), "not yet two hours");
        let r = reminders(&waiting, &mut m, 1_000 + 2 * h, "2026-12-12");
        assert_eq!(r.len(), 1);
        assert!(r[0].starts_with("Codex is connected but has not reported") && r[0].contains("/hooks"), "{}", r[0]);
        assert!(reminders(&waiting, &mut m, 1_000 + 3 * h, "2026-12-12").is_empty(), "once a day");
        assert_eq!(reminders(&waiting, &mut m, 1_000 + 30 * h, "2026-12-13").len(), 1, "next day again");
        assert!(reminders(&[mk(Link::Reporting)], &mut m, 1_000 + 60 * h, "2026-12-14").is_empty());
        assert_eq!(m["codex"].waiting_since_ms, 0, "reporting clears the clock");
    }

    #[test]
    fn every_note_is_one_short_sentence_group_without_internal_ids() {
        for a in ALL_AGENTS {
            for l in [Link::Reporting, Link::WaitingForFirstEvent, Link::NotConnected, Link::ObserveOnly] {
                let n = note(a, l);
                assert!(!n.is_empty() && n.len() < 260 && !n.contains("session_") && !n.contains("::"), "{n}");
            }
        }
    }
}
