//! Finds the coding agents on this laptop and hooks them up to NEXUS by itself, so the Agent Island and the
//! "watch this" features work without anyone saying "hook up ...".
//!
//! Runs shortly after start and then every half hour (an agent installed later is picked up too). It only adds
//! NEXUS's own entry through the same `agent_hooks::install` the voice command uses (a backup of the agent's
//! settings is made first, a foreign hook is left alone). Setting `agentAutoHook` (Command Hub > Advanced > Agent
//! Island, default on) turns it off; turning it off does not remove what was already added ("remove the Claude hook"
//! still does that).
use crate::agent_hooks::{self, Agent};
use std::path::Path;
use tauri::{AppHandle, Manager, Runtime};

const FIRST_SCAN_DELAY_SECS: u64 = 25;
const RESCAN_SECS: u64 = 30 * 60;

/// Pure: the agents that still need a hook (present, hookable, not yet installed).
pub fn missing(present: &[Agent], installed: impl Fn(Agent) -> bool) -> Vec<Agent> {
    present.iter().copied().filter(|a| !a.observe_only() && *a != Agent::Devin && !installed(*a)).collect()
}

/// Put the hook script back if it is gone. NEXUS's own file, so this does not depend on `agentAutoHook`.
fn repair_script(dir: &Path) {
    let token = agent_hooks::agent_event_token();
    match agent_hooks::ensure_script(dir, &token, crate::webhook::WEBHOOK_PORT) {
        Ok(true) => tracing::info!("[AUTOHOOK] hook script written"),
        Ok(false) => {}
        Err(e) => tracing::warn!("[AUTOHOOK] could not write the hook script: {e:?}"),
    }
}

/// Pure: the one line shown after new hooks were added.
pub fn notice(done: &[Agent]) -> Option<String> {
    let names: Vec<&str> = done.iter().map(|a| a.label()).collect();
    match names.as_slice() {
        [] => None,
        [one] => Some(format!("I found {one} on this laptop and connected it, sir. Restart it once so it starts reporting.")),
        many => Some(format!("I found {} on this laptop and connected them, sir. Restart them once so they start reporting.", many.join(", "))),
    }
}

fn enabled(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
        .and_then(|j| j.get("agentAutoHook").and_then(|v| v.as_bool()))
        .unwrap_or(true)
}

/// One scan. Returns the agents hooked up by this call.
pub fn scan_and_hook<R: Runtime>(app: &AppHandle<R>) -> Vec<Agent> {
    scan(app, false)
}

/// A scan the user asked for: runs even when the automatic scan is switched off.
pub fn scan_and_hook_forced<R: Runtime>(app: &AppHandle<R>) -> Vec<Agent> {
    scan(app, true)
}

fn scan<R: Runtime>(app: &AppHandle<R>, forced: bool) -> Vec<Agent> {
    let Ok(dir) = app.path().app_data_dir() else { return Vec::new() };
    repair_script(&dir);
    if !forced && !enabled(&dir) {
        return Vec::new();
    }
    let token = agent_hooks::agent_event_token();
    let mine = agent_hooks::script_path(&dir);
    // A hook that runs another NEXUS copy's script (a test copy) counts as missing: its events carry that copy's
    // token and this copy refuses them (live 2026-12-12).
    let todo = missing(&agent_hooks::agents_present(), |a| {
        agent_hooks::config_path(a).map_or(true, |c| {
            agent_hooks::is_installed(a, &c)
                && !agent_hooks::is_outdated(a, &c, &token, crate::webhook::WEBHOOK_PORT)
                && !agent_hooks::points_at_other_copy(&c, &mine)
        })
    });
    if todo.is_empty() {
        return Vec::new();
    }
    let script = match agent_hooks::write_script(&dir, &token, crate::webhook::WEBHOOK_PORT) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("[AUTOHOOK] could not write the hook script: {e:?}");
            return Vec::new();
        }
    };
    let target = agent_hooks::HookTarget { script: &script, token: &token, port: crate::webhook::WEBHOOK_PORT };
    let mut done = Vec::new();
    for agent in todo {
        let Some(cfg) = agent_hooks::config_path(agent) else { continue };
        match agent_hooks::install(agent, &cfg, &target) {
            Ok(_) => {
                tracing::info!("[AUTOHOOK] hooked up {}", agent.label());
                done.push(agent);
            }
            Err(e) => tracing::warn!("[AUTOHOOK] {} not hooked up: {e:?}", agent.label()),
        }
    }
    if !done.is_empty() {
        crate::watch_runner::ensure_running(app.clone());
    }
    done
}

/// One row per coding agent found on this laptop: connected or not, and whether it has reported yet.
pub fn status_rows() -> Vec<crate::agent_link::Row> {
    let seen = crate::agent_link::load_seen();
    crate::agent_link::rows_with_seen(
        &agent_hooks::agents_present(),
        |a| agent_hooks::config_path(a).map_or(false, |c| agent_hooks::is_installed(a, &c)),
        // a report this run, else the last one remembered on disk
        |a| {
            let remembered = seen.get(a.name()).map(|s| s.last_ms).filter(|t| *t > 0);
            remembered.or_else(|| agent_hooks::any_event_since(a, 0).then_some(0))
        },
    )
}

/// "Connect now" in the Command Hub: scan at once (the same scan the timer runs, whatever `agentAutoHook` says,
/// because the user asked) and return the fresh status.
#[tauri::command]
pub async fn agent_connect_now<R: Runtime>(app: AppHandle<R>) -> Result<Vec<crate::agent_link::Row>, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        scan_and_hook_forced(&app2);
        status_rows()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The Command Hub list.
#[tauri::command]
pub fn agent_connect_status() -> Vec<crate::agent_link::Row> {
    status_rows()
}

pub fn start<R: Runtime>(app: AppHandle<R>) {
    let _ = std::thread::Builder::new().name("agent-autohook".into()).spawn(move || {
        // at once: an agent already running calls the script on its very next step
        if let Ok(dir) = app.path().app_data_dir() {
            repair_script(&dir);
        }
        std::thread::sleep(std::time::Duration::from_secs(FIRST_SCAN_DELAY_SECS));
        loop {
            let done = scan_and_hook(&app);
            let summary = if done.is_empty() { None } else { crate::agent_link::first_run_summary(&status_rows()) };
            if let Some(text) = summary.or_else(|| notice(&done)) {
                crate::proactive_policy::submit(&app, format!("agent_autohook_{}", agent_hooks::now_ms()), text, crate::google::types::AlertUrgency::Medium);
            }
            // connected but silent for hours: say the one step that is missing, once a day (plan agent-hooks/01 P1)
            let due = crate::agent_link::due_reminders(&status_rows(), &chrono::Local::now().format("%Y-%m-%d").to_string());
            if !due.is_empty() {
                crate::proactive_policy::submit(&app, format!("agent_remind_{}", agent_hooks::now_ms()), due.join(" "), crate::google::types::AlertUrgency::Low);
            }
            std::thread::sleep(std::time::Duration::from_secs(RESCAN_SECS));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_present_hookable_agents_without_a_hook_are_listed() {
        let present = [Agent::Claude, Agent::OpenCode, Agent::Antigravity, Agent::Devin, Agent::Trae];
        let todo = missing(&present, |a| a == Agent::Claude);
        assert_eq!(todo, vec![Agent::OpenCode, Agent::Antigravity]);
    }

    #[test]
    fn the_script_is_repaired_at_start_and_before_the_off_switch_is_read() {
        let src = include_str!("agent_autohook.rs").split("#[cfg(test)]").next().unwrap();
        let scan = src.split("fn scan<R").nth(1).unwrap();
        assert!(scan.find("repair_script(&dir);").unwrap() < scan.find("!enabled(&dir)").unwrap());
        let start = src.split("pub fn start<R").nth(1).unwrap();
        assert!(start.find("repair_script(&dir);").unwrap() < start.find("sleep(std::time::Duration::from_secs(FIRST_SCAN_DELAY_SECS))").unwrap());
        assert!(src.contains("!agent_hooks::is_outdated(a, &c, &token"), "an old plugin is replaced");
    }

    #[test]
    fn nothing_to_do_when_everything_is_hooked() {
        assert!(missing(&[Agent::Claude], |_| true).is_empty());
        assert!(notice(&[]).is_none());
    }

    #[test]
    fn the_notice_names_each_agent() {
        let one = notice(&[Agent::OpenCode]).unwrap();
        assert!(one.contains(Agent::OpenCode.label()) && one.contains("Restart it"));
        let two = notice(&[Agent::OpenCode, Agent::Antigravity]).unwrap();
        assert!(two.contains(Agent::Antigravity.label()) && two.contains("Restart them"));
    }

    #[test]
    fn a_cli_on_path_counts_even_without_a_settings_folder() {
        let dir = std::env::temp_dir().join(format!("nexus_autohook_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("opencode.cmd"), "x").unwrap();
        std::fs::write(dir.join("agy.exe"), "x").unwrap();
        let path = std::env::join_paths([&dir]).unwrap();
        let found = agent_hooks::agents_on_path_in(&path);
        assert!(found.contains(&Agent::OpenCode) && found.contains(&Agent::Antigravity));
        assert!(!found.contains(&Agent::Claude));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
