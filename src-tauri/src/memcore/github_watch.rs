//! GitHub Actions watcher (task P2).
//!
//! Watches the latest completed GitHub Actions runs of the user's most recently
//! pushed repositories. Feeds the notification state machine (`notify_brain`):
//! - First failure -> announced once ("Build failed in zync, sir." / "PR failed in zync, sir.").
//! - Further failures -> silent.
//! - Recovery -> announced once ("zync is green again, sir.").
//! - Baseline (connect/startup) -> recorded quietly without speaking.
//!
//! Pure deterministic logic, 0 AI credits, ETag caching with 304 Not Modified.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};

use crate::notify_brain::{Fact, Kind, Obs};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Run {
    pub id: u64,
    /// The workflow this run belongs to. A repo has several (CI, docs, release...): one passing must never
    /// hide another that is failing.
    pub workflow_id: u64,
    /// The branch the run was for. A failing feature branch is not a failing build of the project.
    pub head_branch: String,
    pub event: String,
    pub conclusion: Option<String>,
    pub status: String,
    pub updated_at_ms: i64,
}

pub fn parse_runs(json: &str) -> Vec<Run> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let arr = val
        .get("workflow_runs")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array());
    let Some(arr) = arr else {
        return Vec::new();
    };
    let mut runs = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
            continue;
        };
        let Some(event) = item.get("event").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(status) = item.get("status").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(updated_at_str) = item.get("updated_at").and_then(|v| v.as_str()) else {
            continue;
        };
        let Ok(dt) = chrono::DateTime::parse_from_rfc3339(updated_at_str) else {
            continue;
        };
        let conclusion = item
            .get("conclusion")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        runs.push(Run {
            id,
            workflow_id: item.get("workflow_id").and_then(|v| v.as_u64()).unwrap_or(0),
            head_branch: item.get("head_branch").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            event: event.to_string(),
            conclusion,
            status: status.to_string(),
            updated_at_ms: dt.timestamp_millis(),
        });
    }
    runs
}

fn obs_of(conclusion: &str) -> Option<Obs> {
    match conclusion {
        "success" => Some(Obs::Fixed),
        "failure" | "timed_out" | "startup_failure" => Some(Obs::Failed),
        _ => None,
    }
}

fn bucket(event: &str) -> Kind {
    match event {
        "pull_request" | "pull_request_target" => Kind::Pr,
        _ => Kind::Build,
    }
}

#[cfg(test)]
pub fn facts_for_repo(repo_name: &str, runs: &[Run], now_ms: i64) -> Vec<Fact> {
    facts_for_repo_on(repo_name, runs, now_ms, None)
}

/// One fact per kind (Build, Pr) for a repo.
///
/// A repo has many workflows and many branches, so "the newest run" is the wrong question (2026-11-24 audit: a passing
/// docs workflow announced "green again" while CI was still red, and a failing feature branch announced "build
/// failed"). Instead: take the newest decided run of EACH (workflow, branch) pair; the kind is failing while any of
/// those is red, and fixed only when every one is green. Builds count only on the repo's default branch when it is
/// known. Cancelled, skipped and neutral runs decide nothing, as before.
pub fn facts_for_repo_on(repo_name: &str, runs: &[Run], now_ms: i64, default_branch: Option<&str>) -> Vec<Fact> {
    const MAX_AGE_MS: i64 = 48 * 3600 * 1000;
    let mut facts = Vec::new();
    for target_kind in [Kind::Build, Kind::Pr] {
        // newest decided run per (workflow, branch)
        let mut latest: HashMap<(u64, &str), (&Run, Obs)> = HashMap::new();
        for r in runs {
            if bucket(&r.event) != target_kind || r.status != "completed" {
                continue;
            }
            if r.updated_at_ms <= 0 || now_ms - r.updated_at_ms > MAX_AGE_MS {
                continue;
            }
            if target_kind == Kind::Build {
                if let Some(def) = default_branch {
                    if !r.head_branch.is_empty() && r.head_branch != def {
                        continue;
                    }
                }
            }
            let Some(obs) = r.conclusion.as_deref().and_then(obs_of) else { continue };
            let key = (r.workflow_id, r.head_branch.as_str());
            let newer = latest
                .get(&key)
                .map(|(cur, _)| (r.updated_at_ms, r.id) > (cur.updated_at_ms, cur.id))
                .unwrap_or(true);
            if newer {
                latest.insert(key, (r, obs));
            }
        }
        let newest_of = |want: Obs| {
            latest
                .values()
                .filter(|(_, o)| *o == want)
                .map(|(r, _)| *r)
                .max_by(|a, b| a.updated_at_ms.cmp(&b.updated_at_ms).then_with(|| a.id.cmp(&b.id)))
        };
        let pick = newest_of(Obs::Failed).map(|r| (r, Obs::Failed)).or_else(|| newest_of(Obs::Fixed).map(|r| (r, Obs::Fixed)));
        if let Some((run, obs)) = pick {
            facts.push(Fact {
                service: "github",
                project: repo_name.to_string(),
                kind: target_kind,
                obs,
                run_ref: run.id.to_string(),
            });
        }
    }
    facts
}

fn next_delay_secs(fails: u32, rate_limited: bool, remaining: Option<u32>) -> u64 {
    if rate_limited || remaining.map_or(false, |r| r <= 50) {
        return 15 * 60;
    }
    if fails == 0 {
        return 120;
    }
    (120u64.saturating_mul(1u64 << fails.min(6))).min(30 * 60)
}

/// full_name -> default branch, from the same repo list.
fn default_branches_of(json: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(json) {
        for item in arr {
            let (Some(full), Some(def)) = (
                item.get("full_name").and_then(|v| v.as_str()),
                item.get("default_branch").and_then(|v| v.as_str()),
            ) else { continue };
            if !def.trim().is_empty() {
                out.insert(full.trim().to_string(), def.trim().to_string());
            }
        }
    }
    out
}

fn pick_repos(json: &str, max: usize) -> Vec<(String, String)> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut repos = Vec::new();
    for item in arr {
        let archived = item.get("archived").and_then(|v| v.as_bool()).unwrap_or(false);
        if archived {
            continue;
        }
        let disabled = item.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false);
        if disabled {
            continue;
        }
        let fork = item.get("fork").and_then(|v| v.as_bool()).unwrap_or(false);
        if fork {
            continue;
        }
        let full_name = item.get("full_name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if !full_name.is_empty() && !name.is_empty() {
            repos.push((full_name.to_string(), name.to_string()));
            if repos.len() >= max {
                break;
            }
        }
    }
    repos
}

/// GitHub sends `x-ratelimit-remaining` on every response, so a 403 is only a rate limit when
/// the budget is really 0 or a `retry-after` is present; any other 403 means "not allowed here".
pub(crate) fn is_rate_limited(status: reqwest::StatusCode, remaining: Option<u32>, has_retry_after: bool) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || (status == reqwest::StatusCode::FORBIDDEN && (remaining == Some(0) || has_retry_after))
}

#[derive(Debug, PartialEq, Eq)]
enum PollError {
    Auth,
    RateLimited,
    /// The request never got an answer (no network yet after a wake from sleep, DNS, TLS, a timeout).
    /// Retried soon and never counted as a failure of GitHub, with the whole cause chain kept for the log.
    Transport(String),
    Other(String),
}

/// `reqwest` says only "error sending request" at the top: the reason (refused, timed out, DNS, certificate) is
/// in the sources underneath, so walk them.
fn error_chain(e: &reqwest::Error) -> String {
    use std::error::Error as _;
    let mut tags: Vec<&str> = Vec::new();
    if e.is_timeout() {
        tags.push("timed out");
    }
    if e.is_connect() {
        tags.push("could not connect");
    }
    let mut parts = vec![e.to_string()];
    let mut source = e.source();
    while let Some(inner) = source {
        parts.push(inner.to_string());
        source = inner.source();
    }
    if tags.is_empty() {
        parts.join(": ")
    } else {
        format!("{} ({})", parts.join(": "), tags.join(", "))
    }
}

/// A failed send is a transport problem; anything else stays `Other`.
fn send_error(e: reqwest::Error) -> PollError {
    if e.is_connect() || e.is_timeout() || e.is_request() {
        PollError::Transport(error_chain(&e))
    } else {
        PollError::Other(error_chain(&e))
    }
}

#[derive(Default)]
struct WatchState {
    seen_repos: HashSet<String>,
    etags: HashMap<String, String>,
    rate_limit_remaining: Option<u32>,
}

/// One observation: the fact, whether it is the quiet first look at its repository, and the repository it came from.
#[derive(Debug)]
struct Seen {
    fact: Fact,
    baseline: bool,
    full_name: String,
}

/// Repositories this watcher really reads (short name in lower case): reading since, last read (ms).
static COVERED: Mutex<Option<HashMap<String, (i64, i64)>>> = Mutex::new(None);
/// Longer than the pause between two polls, and longer than GitHub's failure mail usually takes.
const COVER_MS: i64 = 10 * 60_000;

/// Pure: the window after one more read; a long gap starts it anew.
fn cover_window(old: Option<(i64, i64)>, now_ms: i64) -> (i64, i64) {
    match old {
        Some((since, last)) if now_ms - last <= COVER_MS => (since, now_ms),
        _ => (now_ms, now_ms),
    }
}

/// Pure: read for a while already (the first look is a quiet baseline) and still being read.
fn is_covered(window: Option<(i64, i64)>, now_ms: i64) -> bool {
    window.is_some_and(|(since, last)| now_ms - since >= COVER_MS && now_ms - last <= COVER_MS)
}

fn note_covered(name: &str, now_ms: i64) {
    let mut g = COVERED.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    let key = name.to_lowercase();
    let window = cover_window(map.get(&key).copied(), now_ms);
    map.insert(key, window);
}

/// Will this watcher report a failed PR check of `project` by itself? Then GitHub's mail about it stays quiet: said
/// first, it made the watcher's own report a repeat, and the review panel never opened.
pub(crate) fn reports_failed_prs_of(project: &str) -> bool {
    let g = COVERED.lock().unwrap_or_else(|e| e.into_inner());
    let window = g.as_ref().and_then(|m| m.get(&project.to_lowercase()).copied());
    is_covered(window, chrono::Utc::now().timestamp_millis())
}

async fn poll_once(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    state: &mut WatchState,
    now_ms: i64,
) -> Result<Vec<Seen>, PollError> {
    let base = base.trim_end_matches('/');
    let repos_url = format!("{base}/user/repos?sort=pushed&per_page=10&affiliation=owner,collaborator,organization_member");
    let req = client
        .get(&repos_url)
        .header("User-Agent", "nexus-assistant")
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");

    let resp = req.send().await.map_err(send_error)?;

    if let Some(rem) = resp
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.parse::<u32>().ok())
    {
        state.rate_limit_remaining = Some(rem);
    }

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(PollError::Auth);
    }
    if is_rate_limited(status, state.rate_limit_remaining, resp.headers().contains_key("retry-after")) {
        return Err(PollError::RateLimited);
    }
    if !status.is_success() {
        return Err(PollError::Other(format!("repos returned {status}")));
    }

    let repos_json = resp.text().await.map_err(|e| PollError::Other(e.to_string()))?;
    let repos = pick_repos(&repos_json, 5);
    let default_branches = default_branches_of(&repos_json);

    let mut out = Vec::new();
    for (full_name, name) in repos {
        let runs_url = format!("{base}/repos/{full_name}/actions/runs?per_page=15&status=completed");
        let mut req = client
            .get(&runs_url)
            .header("User-Agent", "nexus-assistant")
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");

        if let Some(etag) = state.etags.get(&full_name) {
            req = req.header("If-None-Match", etag);
        }

        let resp = req.send().await.map_err(send_error)?;

        if let Some(rem) = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())
        {
            state.rate_limit_remaining = Some(rem);
        }

        let status = resp.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            note_covered(&name, now_ms);
            continue;
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(PollError::Auth);
        }
        if is_rate_limited(status, state.rate_limit_remaining, resp.headers().contains_key("retry-after")) {
            return Err(PollError::RateLimited);
        }
        if matches!(
            status,
            reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::GONE
        ) {
            // Actions not readable for this repo (disabled, no access, SSO not authorised):
            // skip it, the other repos are still worth watching.
            tracing::debug!("[GITHUB-WATCH] {full_name}: runs not readable ({status})");
            continue;
        }
        if !status.is_success() {
            return Err(PollError::Other(format!("runs for {full_name} returned {status}")));
        }

        if let Some(etag) = resp.headers().get("etag").and_then(|h| h.to_str().ok()) {
            state.etags.insert(full_name.clone(), etag.to_string());
        }

        let runs_json = resp.text().await.map_err(|e| PollError::Other(e.to_string()))?;
        note_covered(&name, now_ms);
        let runs = parse_runs(&runs_json);
        let facts = facts_for_repo_on(&name, &runs, now_ms, default_branches.get(&full_name).map(String::as_str));

        let is_first_time = !state.seen_repos.contains(&full_name);
        if is_first_time {
            state.seen_repos.insert(full_name.clone());
        }
        let baseline = is_first_time;
        for fact in facts {
            out.push(Seen { fact, baseline, full_name: full_name.clone() });
        }
    }

    Ok(out)
}

/// What decides whether a failed PR may open its panel now.
struct Moment {
    auto_open: bool,
    someone_here: bool,
    /// Full screen, presentation, focus session or lock screen (`notify_toast::shell_blocks_banner`).
    screen_taken: bool,
    meeting: bool,
    /// NEXUS is typing for the owner or working in an app: a panel would take the keyboard away.
    hands_busy: bool,
    /// The owner sent the sidebar behind their windows: a panel there would not be seen.
    sent_back: bool,
}

/// Pure: why the panel must not open (None = open it).
fn no_panel_because(m: &Moment, pr: Option<u64>, panel_taken: bool) -> Option<&'static str> {
    if !m.auto_open {
        Some("switched off")
    } else if pr.is_none() {
        Some("pull request unknown")
    } else if panel_taken {
        Some("another failed pull request has just opened")
    } else if !m.someone_here {
        Some("nobody at the PC")
    } else if m.screen_taken {
        Some("full screen, presentation or focus session")
    } else if m.meeting {
        Some("meeting")
    } else if m.hands_busy {
        Some("NEXUS is typing or working in an app")
    } else if m.sent_back {
        Some("sidebar is behind the windows")
    } else {
        None
    }
}

fn moment<R: Runtime>(app: &AppHandle<R>, dir: &std::path::Path) -> Moment {
    Moment {
        auto_open: crate::memcore::flag(dir, "coderabbitAutoOpen", true),
        someone_here: crate::proactive_policy::someone_is_here(),
        screen_taken: crate::notify_toast::shell_state().is_some_and(crate::notify_toast::shell_blocks_banner),
        meeting: crate::proactive_policy::in_meeting(app),
        hands_busy: crate::typing::active() || crate::ghost::session_active(),
        sent_back: crate::commands::sidebar_visible(app) && crate::commands::sidebar_sent_back(),
    }
}

/// One failed PR gives one sign: its panel (then the alert only goes to the history), or, when the panel cannot open,
/// one notification with one spoken sentence. `publish(true)` = history only. Returns whether the panel opened.
async fn one_sign<F: std::future::Future<Output = Result<(), String>>>(
    blocked: Option<&'static str>,
    open: impl FnOnce() -> F,
    say: impl FnOnce(),
    publish: impl FnOnce(bool),
) -> bool {
    let result = match blocked {
        Some(why) => Err(why.to_string()),
        None => open().await,
    };
    match result {
        Ok(()) => {
            tracing::info!("[GITHUB-WATCH] failed PR: panel opened, alert kept in the history only");
            publish(true);
            true
        }
        Err(why) => {
            tracing::info!("[GITHUB-WATCH] failed PR: no panel ({why}), one notification");
            say();
            publish(false);
            false
        }
    }
}

/// Opens the review and looks whether the panel is really on the screen.
async fn open_review<R: Runtime>(
    app: &AppHandle<R>,
    full_name: &str,
    pr: Option<u64>,
    failed_check: serde_json::Value,
) -> Result<(), String> {
    let pr = pr.and_then(|n| u32::try_from(n).ok()).ok_or("pull request unknown")?;
    crate::commands::show_coderabbit_pr(app.clone(), full_name.to_string(), pr, failed_check).await?;
    if crate::commands::sidebar_visible(app) { Ok(()) } else { Err("the panel is not on the screen".into()) }
}

/// The failed PRs of one poll, one after the other. Only the first gets the panel: a second one would replace it
/// before it was read.
async fn report_failed_prs<R: Runtime>(
    app: &AppHandle<R>,
    dir: &std::path::Path,
    client: &reqwest::Client,
    token: &str,
    failed: Vec<(Seen, crate::notify_brain::Line)>,
) {
    let mut panel_taken = false;
    for (seen, line) in failed {
        let (extras, check) = fetch_extras(client, token, &seen.full_name, &seen.fact.run_ref).await;
        let pr = extras.pr;
        let run_page = || format!("https://github.com/{}/actions/runs/{}", seen.full_name, seen.fact.run_ref);
        let failed_check =
            serde_json::json!({ "name": check, "url": extras.hints.html_url.clone().unwrap_or_else(run_page) });
        let blocked = no_panel_because(&moment(app, dir), pr, panel_taken);
        panel_taken |= one_sign(
            blocked,
            || open_review(app, &seen.full_name, pr, failed_check),
            || crate::notify_brain::say(app, "github", line.clone()),
            |history_only| {
                crate::notify_hub::publish_github_extras(app, &seen.full_name, &seen.fact, &line, None, extras, history_only)
            },
        )
        .await;
    }
}

fn speak_address<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let friend = crate::persona::is_friend(&crate::commands::read_persona_mode(app));
    let name = app
        .path()
        .app_data_dir()
        .ok()
        .and_then(|d| crate::memory::read_user_profile(&d))
        .and_then(|p| p.name);
    crate::persona::address(name.as_deref(), friend)
}

fn note_auth_state<R: Runtime>(app: &AppHandle<R>, dir: &std::path::Path, needs_signin: bool) {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let say = crate::memcore::with_store(dir, |s| {
        let was = s.meta_get("github_needs_signin").map(|v| !v.is_empty()).unwrap_or(false);
        if !needs_signin {
            if was {
                s.meta_set("github_needs_signin", "");
            }
            return false;
        }
        s.meta_set("github_needs_signin", "1");
        let told = s.meta_get("github_signin_alert_day").as_deref() == Some(today.as_str());
        if !told {
            s.meta_set("github_signin_alert_day", &today);
        }
        !told
    })
    .unwrap_or(false);
    if say {
        let addr = speak_address(app);
        let text = crate::memcore::mailwording::tail(addr.as_deref(), "GitHub needs you to sign in again");
        crate::proactive_policy::submit(
            app,
            "github_signin".to_string(),
            text,
            crate::google::types::AlertUrgency::Medium,
        );
    }
}

pub fn start<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let mut next_due = Instant::now();
        let mut failures: u32 = 0;
        let mut noted_auth = false;
        let mut logged_no_token = false;
        let mut transport_in_a_row: u32 = 0;
        let mut ever_ok = false;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        let mut state = WatchState::default();

        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let Ok(dir) = app.path().app_data_dir() else {
                continue;
            };
            if !crate::memcore::enabled(&dir) || !crate::memcore::flag(&dir, "memcoreGithubWatch", true) {
                continue;
            }
            if crate::focus_mode::paused() {
                crate::focus_mode::defer_log("github_watch");
                continue;
            }
            if Instant::now() < next_due {
                continue;
            }

            let (worker_url, user_id) = crate::network::get_session_info()
                .map(|(w, u, _)| (w, u))
                .unwrap_or_default();
            let token = match crate::github_cmd::get_github_token(&worker_url, &user_id).await {
                Ok(t) => {
                    logged_no_token = false;
                    t
                }
                Err(_) => {
                    if !logged_no_token {
                        tracing::info!("[GITHUB-WATCH] no token");
                        logged_no_token = true;
                    }
                    next_due = Instant::now() + Duration::from_secs(300);
                    continue;
                }
            };

            let now_ms = chrono::Utc::now().timestamp_millis();
            let poll_res = poll_once(&client, "https://api.github.com", &token, &mut state, now_ms).await;
            match poll_res {
                Ok(items) => {
                    if !ever_ok || transport_in_a_row > 0 {
                        tracing::info!("[GITHUB-WATCH] reached GitHub ({} new observation(s)); {} failed try(ies) before", items.len(), transport_in_a_row);
                        ever_ok = true;
                    }
                    transport_in_a_row = 0;
                    failures = 0;
                    noted_auth = false;
                    note_auth_state(&app, &dir, false);
                    let mut failed_prs = Vec::new();
                    for seen in items {
                        let crate::notify_brain::Decision::Say(line) =
                            crate::notify_brain::observe_fact(&app, &seen.fact, seen.baseline)
                        else {
                            continue;
                        };
                        if seen.fact.kind == Kind::Pr && seen.fact.obs == Obs::Failed {
                            failed_prs.push((seen, line));
                            continue;
                        }
                        crate::notify_brain::say(&app, "github", line.clone());
                        let extras = if seen.fact.obs == Obs::Failed {
                            fetch_extras(&client, &token, &seen.full_name, &seen.fact.run_ref).await.0
                        } else {
                            crate::notify_hub::GithubExtras::default()
                        };
                        crate::notify_hub::publish_github_extras(&app, &seen.full_name, &seen.fact, &line, None, extras, false);
                    }
                    if !failed_prs.is_empty() {
                        let (app2, dir2, client2, token2) = (app.clone(), dir.clone(), client.clone(), token.clone());
                        tauri::async_runtime::spawn(async move {
                            report_failed_prs(&app2, &dir2, &client2, &token2, failed_prs).await;
                        });
                    }
                    let delay = next_delay_secs(0, false, state.rate_limit_remaining);
                    next_due = Instant::now() + Duration::from_secs(delay);
                }
                Err(PollError::Auth) => {
                    failures += 1;
                    note_auth_state(&app, &dir, true);
                    if !noted_auth {
                        noted_auth = true;
                        tracing::warn!("[GITHUB-WATCH] authentication failed; sign-in needed");
                    }
                    let delay = next_delay_secs(failures, false, state.rate_limit_remaining);
                    next_due = Instant::now() + Duration::from_secs(delay);
                }
                Err(PollError::RateLimited) => {
                    failures += 1;
                    tracing::warn!("[GITHUB-WATCH] rate limit reached; backing off");
                    let delay = next_delay_secs(failures, true, state.rate_limit_remaining);
                    next_due = Instant::now() + Duration::from_secs(delay);
                }
                Err(PollError::Transport(e)) => {
                    transport_in_a_row += 1;
                    tracing::debug!("[GITHUB-WATCH] could not reach GitHub: {e}");
                    if transport_in_a_row == 5 {
                        tracing::warn!("[GITHUB-WATCH] GitHub unreachable for 5 tries in a row: {e}");
                    }
                    // the network is usually just not back yet (wake from sleep): try again soon, then back off
                    let delay = if transport_in_a_row <= 3 { 60 } else { next_delay_secs(transport_in_a_row - 3, false, state.rate_limit_remaining) };
                    next_due = Instant::now() + Duration::from_secs(delay);
                }
                Err(PollError::Other(e)) => {
                    failures += 1;
                    tracing::debug!("[GITHUB-WATCH] poll error: {e}");
                    let delay = next_delay_secs(failures, false, state.rate_limit_remaining);
                    next_due = Instant::now() + Duration::from_secs(delay);
                }
            }
        }
    });
}

/// The job page and first failed step of a run, from the jobs endpoint (`GET /repos/{o}/{r}/actions/runs/{id}/jobs`). Pure.
pub fn job_hints(json: &str) -> crate::notify_links::OpenHints {
    use crate::notify_links::{provider_page_ok, OpenHints};
    use crate::notify_event::Provider;
    let mut out = OpenHints::default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return out };
    let failed = |c: Option<&str>| matches!(c, Some("failure" | "timed_out" | "startup_failure" | "cancelled"));
    let Some(job) = v.get("jobs").and_then(|j| j.as_array()).and_then(|a| a.iter().find(|j| failed(j.get("conclusion").and_then(|c| c.as_str())))) else {
        return out;
    };
    out.job_id = job.get("id").and_then(|x| x.as_u64()).filter(|n| *n > 0);
    out.html_url = job.get("html_url").and_then(|x| x.as_str()).filter(|u| provider_page_ok(Provider::GitHub, u)).map(String::from);
    out.failed_step = job
        .get("steps")
        .and_then(|s| s.as_array())
        .and_then(|a| a.iter().find(|s| failed(s.get("conclusion").and_then(|c| c.as_str()))))
        .and_then(|s| s.get("number").and_then(|n| n.as_u64()))
        .filter(|n| *n > 0 && *n < 10_000)
        .map(|n| n as u32);
    out
}

/// Which job and step failed, in words ("test (windows): cargo test"), from the same answer as `job_hints`. Pure.
fn failed_check_name(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let failed = |x: &&serde_json::Value| {
        matches!(x.get("conclusion").and_then(|c| c.as_str()), Some("failure" | "timed_out" | "startup_failure" | "cancelled"))
    };
    let name = |x: &serde_json::Value| x.get("name").and_then(|n| n.as_str()).unwrap_or("").trim().to_string();
    let job = v.get("jobs")?.as_array()?.iter().find(failed)?;
    let step = job.get("steps").and_then(|s| s.as_array()).and_then(|a| a.iter().find(failed)).map(name).unwrap_or_default();
    let words: Vec<String> = [name(job), step].into_iter().filter(|w| !w.is_empty()).collect();
    (!words.is_empty()).then(|| crate::notify_event::sanitize_text(&words.join(": "), 160))
}

/// The pull request number and branch of a run (`GET /repos/{o}/{r}/actions/runs/{id}`). Pure.
pub fn run_pr_and_branch(json: &str) -> (Option<u64>, Option<String>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return (None, None) };
    let pr = v
        .get("pull_requests")
        .and_then(|p| p.as_array())
        .and_then(|a| a.first())
        .and_then(|p| p.get("number"))
        .and_then(|n| n.as_u64())
        .filter(|n| *n > 0);
    let branch = v.get("head_branch").and_then(|b| b.as_str()).map(String::from);
    (pr, branch)
}

async fn get_text(client: &reqwest::Client, token: &str, url: &str) -> Option<String> {
    let resp = client
        .get(url)
        .header("User-Agent", "nexus-assistant")
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.text().await.ok()
}

/// Two small calls for a failure that is about to be announced: the run (PR, branch) and its jobs (job page, failed step).
/// Any failure just leaves the extras empty; the alert still opens the run. Also the failed step in words.
async fn fetch_extras(client: &reqwest::Client, token: &str, full_name: &str, run_ref: &str) -> (crate::notify_hub::GithubExtras, Option<String>) {
    let base = format!("https://api.github.com/repos/{full_name}/actions/runs/{run_ref}");
    let jobs_url = format!("{base}/jobs");
    let (run, jobs) = tokio::join!(get_text(client, token, &base), get_text(client, token, &jobs_url));
    let (pr, branch) = run.as_deref().map(run_pr_and_branch).unwrap_or((None, None));
    let hints = jobs.as_deref().map(job_hints).unwrap_or_default();
    (crate::notify_hub::GithubExtras { hints, pr, branch }, jobs.as_deref().and_then(failed_check_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memcore::test_http::start_mock_server;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    #[test]
    fn rate_limit_detection_is_precise() {
        use reqwest::StatusCode as S;
        assert!(is_rate_limited(S::TOO_MANY_REQUESTS, Some(100), false));
        assert!(is_rate_limited(S::FORBIDDEN, Some(0), false));
        assert!(is_rate_limited(S::FORBIDDEN, Some(4000), true));
        assert!(!is_rate_limited(S::FORBIDDEN, Some(4000), false), "an ordinary 403 is not a rate limit");
        assert!(!is_rate_limited(S::NOT_FOUND, Some(0), false));
        assert!(!is_rate_limited(S::OK, Some(0), false));
    }

    #[test]
    fn test_parse_runs_tolerant() {
        let json = r#"{
            "total_count": 5,
            "workflow_runs": [
                {
                    "id": 101,
                    "event": "push",
                    "status": "completed",
                    "conclusion": "failure",
                    "updated_at": "2026-10-25T12:00:00Z"
                },
                {
                    "id": 102,
                    "event": "pull_request",
                    "status": "completed",
                    "conclusion": "success",
                    "updated_at": "2026-10-25T12:05:00Z"
                },
                {
                    "id": 103,
                    "event": "push",
                    "status": "in_progress",
                    "conclusion": null,
                    "updated_at": "2026-10-25T12:10:00Z"
                },
                {
                    "id": 104,
                    "event": "push",
                    "status": "completed",
                    "conclusion": "failure"
                },
                {
                    "event": "push",
                    "status": "completed",
                    "conclusion": "success",
                    "updated_at": "2026-10-25T12:15:00Z"
                },
                {
                    "id": 105,
                    "event": "push",
                    "status": "completed",
                    "conclusion": "success",
                    "updated_at": "invalid-date"
                }
            ]
        }"#;

        let runs = parse_runs(json);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].id, 101);
        assert_eq!(runs[0].event, "push");
        assert_eq!(runs[0].status, "completed");
        assert_eq!(runs[0].conclusion.as_deref(), Some("failure"));

        assert_eq!(runs[1].id, 102);
        assert_eq!(runs[1].event, "pull_request");
        assert_eq!(runs[1].status, "completed");
        assert_eq!(runs[1].conclusion.as_deref(), Some("success"));

        assert_eq!(runs[2].id, 103);
        assert_eq!(runs[2].status, "in_progress");
        assert_eq!(runs[2].conclusion, None);
    }

    #[test]
    fn test_obs_of() {
        assert_eq!(obs_of("success"), Some(Obs::Fixed));
        assert_eq!(obs_of("failure"), Some(Obs::Failed));
        assert_eq!(obs_of("timed_out"), Some(Obs::Failed));
        assert_eq!(obs_of("startup_failure"), Some(Obs::Failed));
        assert_eq!(obs_of("cancelled"), None);
        assert_eq!(obs_of("skipped"), None);
        assert_eq!(obs_of("neutral"), None);
        assert_eq!(obs_of("stale"), None);
        assert_eq!(obs_of("action_required"), None);
        assert_eq!(obs_of("unknown_conclusion"), None);
    }

    #[test]
    fn test_bucket() {
        assert_eq!(bucket("pull_request"), Kind::Pr);
        assert_eq!(bucket("pull_request_target"), Kind::Pr);
        assert_eq!(bucket("push"), Kind::Build);
        assert_eq!(bucket("schedule"), Kind::Build);
        assert_eq!(bucket("workflow_dispatch"), Kind::Build);
    }

    #[test]
    fn test_facts_for_repo_newest_wins() {
        let now = 1_000_000_000;
        let runs = vec![
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 1,
                event: "push".into(),
                conclusion: Some("failure".into()),
                status: "completed".into(),
                updated_at_ms: now - 3600 * 1000,
            },
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 2,
                event: "push".into(),
                conclusion: Some("success".into()),
                status: "completed".into(),
                updated_at_ms: now - 1800 * 1000, // newer
            },
        ];
        let facts = facts_for_repo("zync", &runs, now);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].project, "zync");
        assert_eq!(facts[0].kind, Kind::Build);
        assert_eq!(facts[0].obs, Obs::Fixed);
        assert_eq!(facts[0].run_ref, "2");
    }

    #[test]
    fn test_facts_for_repo_cancelled_ignored() {
        let now = 1_000_000_000;
        let runs = vec![
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 1,
                event: "push".into(),
                conclusion: Some("failure".into()),
                status: "completed".into(),
                updated_at_ms: now - 3600 * 1000,
            },
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 2,
                event: "push".into(),
                conclusion: Some("cancelled".into()),
                status: "completed".into(),
                updated_at_ms: now - 1800 * 1000, // newer, but cancelled
            },
        ];
        let facts = facts_for_repo("zync", &runs, now);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].kind, Kind::Build);
        assert_eq!(facts[0].obs, Obs::Failed);
        assert_eq!(facts[0].run_ref, "1");
    }

    #[test]
    fn test_facts_for_repo_pr_vs_push_independent() {
        let now = 1_000_000_000;
        let runs = vec![
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 10,
                event: "push".into(),
                conclusion: Some("success".into()),
                status: "completed".into(),
                updated_at_ms: now - 1000,
            },
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 20,
                event: "pull_request".into(),
                conclusion: Some("failure".into()),
                status: "completed".into(),
                updated_at_ms: now - 2000,
            },
        ];
        let facts = facts_for_repo("zync", &runs, now);
        assert_eq!(facts.len(), 2);
        let build = facts.iter().find(|f| f.kind == Kind::Build).unwrap();
        assert_eq!(build.obs, Obs::Fixed);
        assert_eq!(build.run_ref, "10");

        let pr = facts.iter().find(|f| f.kind == Kind::Pr).unwrap();
        assert_eq!(pr.obs, Obs::Failed);
        assert_eq!(pr.run_ref, "20");
    }

    #[test]
    fn test_facts_for_repo_stale_ignored() {
        let now = 1_000_000_000;
        let stale_ms = 49 * 3600 * 1000; // > 48h
        let runs = vec![Run {
            workflow_id: 1,
            head_branch: "main".into(),
            id: 1,
            event: "push".into(),
            conclusion: Some("failure".into()),
            status: "completed".into(),
            updated_at_ms: now - stale_ms,
        }];
        let facts = facts_for_repo("zync", &runs, now);
        assert!(facts.is_empty(), "runs older than 48h must be ignored");
    }

    #[test]
    fn test_facts_for_repo_empty() {
        let facts = facts_for_repo("zync", &[], 1_000_000_000);
        assert!(facts.is_empty());
    }

    #[test]
    fn test_facts_for_repo_tie_breaker_highest_id() {
        let now = 1_000_000_000;
        let ts = now - 1000;
        let runs = vec![
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 10,
                event: "push".into(),
                conclusion: Some("failure".into()),
                status: "completed".into(),
                updated_at_ms: ts,
            },
            Run {
                workflow_id: 1,
                head_branch: "main".into(),
                id: 20,
                event: "push".into(),
                conclusion: Some("success".into()),
                status: "completed".into(),
                updated_at_ms: ts,
            },
        ];
        let facts = facts_for_repo("zync", &runs, now);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].run_ref, "20", "tie breaker must pick highest id");
        assert_eq!(facts[0].obs, Obs::Fixed);
    }

    #[test]
    fn test_next_delay_secs() {
        assert_eq!(next_delay_secs(0, false, None), 120);
        assert_eq!(next_delay_secs(0, false, Some(100)), 120);
        assert_eq!(next_delay_secs(0, false, Some(50)), 900);
        assert_eq!(next_delay_secs(0, false, Some(10)), 900);
        assert_eq!(next_delay_secs(0, true, None), 900);
        assert_eq!(next_delay_secs(1, false, None), 240);
        assert_eq!(next_delay_secs(2, false, None), 480);
        assert_eq!(next_delay_secs(3, false, None), 960);
        assert_eq!(next_delay_secs(4, false, None), 1800);
        assert_eq!(next_delay_secs(10, false, None), 1800);
    }

    #[test]
    fn test_pick_repos() {
        let json = r#"[
            {"full_name": "owner/archived_repo", "name": "archived_repo", "archived": true},
            {"full_name": "owner/disabled_repo", "name": "disabled_repo", "disabled": true},
            {"full_name": "owner/fork_repo", "name": "fork_repo", "fork": true},
            {"full_name": "owner/repo1", "name": "repo1", "archived": false, "fork": false},
            {"full_name": "org/repo2", "name": "repo2"},
            {"full_name": "org/repo3", "name": "repo3"}
        ]"#;

        let picks = pick_repos(json, 2);
        assert_eq!(picks.len(), 2);
        assert_eq!(picks[0], ("owner/repo1".to_string(), "repo1".to_string()));
        assert_eq!(picks[1], ("org/repo2".to_string(), "repo2".to_string()));

        let picks_all = pick_repos(json, 5);
        assert_eq!(picks_all.len(), 3);
        assert_eq!(picks_all[2], ("org/repo3".to_string(), "repo3".to_string()));
    }

    #[tokio::test]
    async fn test_poll_once_mock_flow() {
        let run_cycle = Arc::new(Mutex::new(0usize));
        let run_cycle_clone = run_cycle.clone();

        let (base, requests, stop) = start_mock_server(move |req| {
            if req.starts_with("GET /user/repos") {
                return (
                    200,
                    vec![("Content-Type", "application/json".into()), ("x-ratelimit-remaining", "4999".into())],
                    r#"[{"full_name": "test-owner/zync", "name": "zync"}]"#.into(),
                );
            }
            if req.starts_with("GET /repos/test-owner/zync/actions/runs") {
                let c = *run_cycle_clone.lock().unwrap();
                if c == 0 {
                    // First call: 200 with initial success run and ETag tag-1
                    return (
                        200,
                        vec![
                            ("Content-Type", "application/json".into()),
                            ("ETag", "\"tag-1\"".into()),
                            ("x-ratelimit-remaining", "4998".into()),
                        ],
                        r#"{
                            "workflow_runs": [
                                {
                                    "id": 100,
                                    "event": "push",
                                    "status": "completed",
                                    "conclusion": "success",
                                    "updated_at": "2026-10-25T12:00:00Z"
                                }
                            ]
                        }"#.into(),
                    );
                } else if c == 1 {
                    // Second call: if If-None-Match: "tag-1" is present, return 304
                    if req.to_lowercase().contains("if-none-match: \"tag-1\"") {
                        return (304, vec![], "".into());
                    } else {
                        return (400, vec![], "missing if-none-match".into());
                    }
                } else {
                    // Third call: 200 with new failing run
                    return (
                        200,
                        vec![
                            ("Content-Type", "application/json".into()),
                            ("ETag", "\"tag-2\"".into()),
                            ("x-ratelimit-remaining", "4997".into()),
                        ],
                        r#"{
                            "workflow_runs": [
                                {
                                    "id": 101,
                                    "event": "push",
                                    "status": "completed",
                                    "conclusion": "failure",
                                    "updated_at": "2026-10-25T12:30:00Z"
                                }
                            ]
                        }"#.into(),
                    );
                }
            }
            (404, vec![], "{}".into())
        });

        let client = reqwest::Client::new();
        let mut state = WatchState::default();
        // Pinned: the fixture runs are dated, and runs older than 48 h are ignored by design.
        let now_ms = chrono::DateTime::parse_from_rfc3339("2026-10-25T13:00:00Z")
            .unwrap()
            .timestamp_millis();

        // 1. First call: every fact has baseline == true
        let facts1 = poll_once(&client, &base, "tok_123", &mut state, now_ms)
            .await
            .expect("first poll should succeed");
        assert_eq!(facts1.len(), 1);
        assert_eq!(facts1[0].fact.project, "zync");
        assert_eq!(facts1[0].fact.obs, Obs::Fixed);
        assert!(facts1[0].baseline, "first call must set baseline == true");
        assert_eq!(state.etags.get("test-owner/zync").map(|s| s.as_str()), Some("\"tag-1\""));

        // 2. Second call with 304 -> no facts, and ETag was sent
        *run_cycle.lock().unwrap() = 1;
        let facts2 = poll_once(&client, &base, "tok_123", &mut state, now_ms)
            .await
            .expect("second poll 304 should succeed");
        assert!(facts2.is_empty(), "304 response must yield no facts");

        // Verify that If-None-Match was sent on second request
        let reqs = requests.lock().unwrap();
        let runs_req2 = reqs
            .iter()
            .filter(|r| r.starts_with("GET /repos/test-owner/zync/actions/runs"))
            .nth(1)
            .expect("should have second runs request");
        assert!(
            runs_req2.to_lowercase().contains("if-none-match: \"tag-1\""),
            "ETag must be sent in If-None-Match header: {runs_req2}"
        );
        drop(reqs);

        // 3. Third call: new failing run id -> baseline == false
        *run_cycle.lock().unwrap() = 2;
        let facts3 = poll_once(&client, &base, "tok_123", &mut state, now_ms)
            .await
            .expect("third poll should succeed");
        assert_eq!(facts3.len(), 1);
        assert_eq!(facts3[0].fact.obs, Obs::Failed);
        assert_eq!(facts3[0].fact.run_ref, "101");
        assert!(!facts3[0].baseline, "subsequent call must set baseline == false");

        stop.store(true, Ordering::Relaxed);
    }

    #[tokio::test]
    async fn test_poll_once_auth_error() {
        let (base, _, stop) = start_mock_server(|_| {
            (401, vec![("Content-Type", "application/json".into())], r#"{"message":"Bad credentials"}"#.into())
        });

        let client = reqwest::Client::new();
        let mut state = WatchState::default();
        let now_ms = chrono::Utc::now().timestamp_millis();

        let err = poll_once(&client, &base, "bad_tok", &mut state, now_ms)
            .await
            .expect_err("should return auth error");
        assert_eq!(err, PollError::Auth);
        stop.store(true, Ordering::Relaxed);
    }

    #[tokio::test]
    async fn a_connection_that_cannot_be_made_is_a_transport_error_that_shows_why() {
        let client = reqwest::Client::new();
        let mut state = WatchState::default();
        let err = poll_once(&client, "http://127.0.0.1:1", "tok", &mut state, 0).await.expect_err("nothing listens on port 1");
        let PollError::Transport(why) = err else { panic!("a refused connection is a transport error, got {err:?}") };
        assert!(why.len() > "error sending request".len() + 8, "the underlying cause must be in the text: {why}");
        assert!(why.contains("could not connect") || why.to_lowercase().contains("refused") || why.contains("os error"), "{why}");
    }

    #[test]
    fn the_watcher_loop_treats_transport_errors_apart_from_github_errors() {
        let all = include_str!("github_watch.rs").replace("\r\n", "\n");
        let body = all.split("pub fn start<R: Runtime>").nth(1).expect("start").split("/// The job page and first failed step").next().unwrap();
        assert!(body.contains("Err(PollError::Transport(e))"), "its own arm");
        let arm = body.split("Err(PollError::Transport(e)) => {").nth(1).unwrap().split("Err(PollError::Other(e))").next().unwrap();
        assert!(!arm.contains("failures += 1"), "not counted as GitHub failing");
        assert!(arm.contains("transport_in_a_row"));
    }

    #[tokio::test]
    async fn test_poll_once_rate_limited() {
        let (base, _, stop) = start_mock_server(|_| {
            (
                403,
                vec![
                    ("Content-Type", "application/json".into()),
                    ("x-ratelimit-remaining", "0".into()),
                ],
                r#"{"message":"API rate limit exceeded"}"#.into(),
            )
        });

        let client = reqwest::Client::new();
        let mut state = WatchState::default();
        let now_ms = chrono::Utc::now().timestamp_millis();

        let err = poll_once(&client, &base, "tok", &mut state, now_ms)
            .await
            .expect_err("should return rate limited error");
        assert_eq!(err, PollError::RateLimited);
        stop.store(true, Ordering::Relaxed);
    }

    #[tokio::test]
    async fn an_unreadable_repo_is_skipped_and_the_others_still_report() {
        let (base, _, stop) = start_mock_server(|req| {
            if req.starts_with("GET /user/repos") {
                return (
                    200,
                    vec![("Content-Type", "application/json".into()), ("x-ratelimit-remaining", "4999".into())],
                    r#"[{"full_name": "org/secret", "name": "secret"}, {"full_name": "me/zync", "name": "zync"}]"#.into(),
                );
            }
            if req.starts_with("GET /repos/org/secret/actions/runs") {
                // an ordinary 403 (SSO not authorised / Actions off): not a rate limit
                return (
                    403,
                    vec![("Content-Type", "application/json".into()), ("x-ratelimit-remaining", "4990".into())],
                    r#"{"message":"Resource protected by organization SAML enforcement"}"#.into(),
                );
            }
            (
                200,
                vec![("Content-Type", "application/json".into()), ("x-ratelimit-remaining", "4980".into())],
                r#"{"workflow_runs":[{"id":7,"event":"push","status":"completed","conclusion":"failure","updated_at":"2026-10-25T12:00:00Z"}]}"#.into(),
            )
        });

        let client = reqwest::Client::new();
        let mut state = WatchState::default();
        let now_ms = chrono::DateTime::parse_from_rfc3339("2026-10-25T13:00:00Z").unwrap().timestamp_millis();

        let facts = poll_once(&client, &base, "tok", &mut state, now_ms)
            .await
            .expect("a 403 on one repo must not fail the whole poll");
        assert_eq!(facts.len(), 1);
        assert_eq!((facts[0].fact.project.as_str(), facts[0].full_name.as_str()), ("zync", "me/zync"));
        assert!(facts[0].baseline, "first sight of the repo is a quiet baseline");
        stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod link_tests {
    use super::*;

    const JOBS: &str = r#"{"total_count":2,"jobs":[
        {"id":11,"conclusion":"success","html_url":"https://github.com/o/r/actions/runs/7/job/11","steps":[{"number":1,"conclusion":"success"}]},
        {"id":22,"conclusion":"failure","html_url":"https://github.com/o/r/actions/runs/7/job/22","steps":[
            {"number":1,"name":"Set up job","conclusion":"success"},
            {"number":2,"name":"Checkout","conclusion":"success"},
            {"number":5,"name":"cargo test","conclusion":"failure"},
            {"number":6,"name":"Post","conclusion":"skipped"}]}]}"#;

    #[test]
    fn the_first_failed_job_and_its_first_failed_step_are_found() {
        let h = job_hints(JOBS);
        assert_eq!(h.job_id, Some(22));
        assert_eq!(failed_check_name(JOBS).as_deref(), Some("cargo test"), "this answer has no job names");
        let named = JOBS.replace(r#""id":22,"#, r#""id":22,"name":"test (windows)","#);
        assert_eq!(failed_check_name(&named).as_deref(), Some("test (windows): cargo test"));
        assert_eq!(failed_check_name("not json"), None);
        assert_eq!(h.failed_step, Some(5));
        assert_eq!(h.html_url.as_deref(), Some("https://github.com/o/r/actions/runs/7/job/22"));
    }

    #[test]
    fn a_job_url_on_another_host_or_garbage_gives_no_hints() {
        let evil = JOBS.replace("https://github.com/o/r/actions/runs/7/job/22", "https://evil.example/x");
        assert_eq!(job_hints(&evil).html_url, None);
        assert_eq!(job_hints("not json"), crate::notify_links::OpenHints::default());
        assert_eq!(job_hints(r#"{"jobs":[{"id":1,"conclusion":"success"}]}"#), crate::notify_links::OpenHints::default());
    }

    #[test]
    fn the_run_gives_its_pull_request_and_branch() {
        let run = r#"{"id":7,"head_branch":"feat/x","pull_requests":[{"number":34,"url":"u"}]}"#;
        assert_eq!(run_pr_and_branch(run), (Some(34), Some("feat/x".to_string())));
        assert_eq!(run_pr_and_branch(r#"{"head_branch":"main","pull_requests":[]}"#), (None, Some("main".to_string())));
        assert_eq!(run_pr_and_branch("{}"), (None, None));
    }
}

/// The GitHub watcher took the newest run of ANY workflow or branch, so a passing docs workflow said "green again" while
/// CI was red, and a failing feature branch said "build failed" (2026-11-24 audit). Real payload: a public repo's
/// Actions list captured unauthenticated (tests/fixtures/github/actions_runs_public_tokio.json).
#[cfg(test)]
mod grouping_tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const MIN: i64 = 60_000;

    fn run(id: u64, workflow: u64, branch: &str, event: &str, conclusion: &str, age_min: i64) -> Run {
        Run {
            id,
            workflow_id: workflow,
            head_branch: branch.into(),
            event: event.into(),
            conclusion: Some(conclusion.into()),
            status: "completed".into(),
            updated_at_ms: NOW - age_min * MIN,
        }
    }
    fn only(facts: &[Fact], kind: Kind) -> Option<&Fact> {
        facts.iter().find(|f| f.kind == kind)
    }

    #[test]
    fn a_passing_docs_workflow_does_not_hide_a_failing_ci_workflow() {
        // CI failed 30 min ago; the docs workflow passed 5 min ago. The old code said Fixed.
        let runs = vec![run(1, 10, "main", "push", "failure", 30), run(2, 20, "main", "push", "success", 5)];
        let f = facts_for_repo_on("zync", &runs, NOW, Some("main"));
        let b = only(&f, Kind::Build).expect("a build fact");
        assert_eq!(b.obs, Obs::Failed, "CI is still red");
        assert_eq!(b.run_ref, "1", "and the failing run is the one named");
    }

    #[test]
    fn it_is_fixed_only_when_every_workflow_is_green() {
        let runs = vec![
            run(1, 10, "main", "push", "failure", 60),
            run(3, 10, "main", "push", "success", 20), // CI re-run passed
            run(2, 20, "main", "push", "success", 5),
        ];
        let f = facts_for_repo_on("zync", &runs, NOW, Some("main"));
        assert_eq!(only(&f, Kind::Build).unwrap().obs, Obs::Fixed);
        assert_eq!(only(&f, Kind::Build).unwrap().run_ref, "2", "the newest green run");
    }

    #[test]
    fn a_failing_feature_branch_is_not_a_failing_build_of_the_project() {
        let runs = vec![run(1, 10, "feature/x", "push", "failure", 10), run(2, 10, "main", "push", "success", 40)];
        let f = facts_for_repo_on("zync", &runs, NOW, Some("main"));
        assert_eq!(only(&f, Kind::Build).unwrap().obs, Obs::Fixed, "main is green");
        // with no default branch known nothing is dropped (the safe, older behaviour)
        let g = facts_for_repo_on("zync", &runs, NOW, None);
        assert_eq!(only(&g, Kind::Build).unwrap().obs, Obs::Failed);
    }

    #[test]
    fn a_pr_check_is_failing_while_any_open_pr_branch_is_red() {
        let runs = vec![run(1, 10, "fix/a", "pull_request", "failure", 20), run(2, 10, "fix/b", "pull_request", "success", 5)];
        let f = facts_for_repo_on("zync", &runs, NOW, Some("main"));
        assert_eq!(only(&f, Kind::Pr).unwrap().obs, Obs::Failed, "PR b passing does not fix PR a");
        assert!(only(&f, Kind::Build).is_none(), "PR runs never count as the build");
    }

    #[test]
    fn cancelled_skipped_and_neutral_runs_decide_nothing() {
        let runs = vec![
            run(1, 10, "main", "push", "failure", 30),
            run(2, 10, "main", "push", "cancelled", 5),
            run(3, 10, "main", "push", "skipped", 4),
            run(4, 10, "main", "push", "neutral", 3),
        ];
        let f = facts_for_repo_on("zync", &runs, NOW, Some("main"));
        assert_eq!(only(&f, Kind::Build).unwrap().obs, Obs::Failed, "the earlier failure still stands");
        assert!(facts_for_repo_on("zync", &runs[1..], NOW, Some("main")).is_empty(), "only undecided runs: no fact");
    }

    #[test]
    fn the_real_captured_payload_parses_completely_and_decides_sensibly() {
        let json = include_str!("../../tests/fixtures/github/actions_runs_public_tokio.json");
        let runs = parse_runs(json);
        assert_eq!(runs.len(), 15, "every run in a real GitHub payload parses");
        assert!(runs.iter().all(|r| r.workflow_id != 0 && !r.head_branch.is_empty()), "workflow and branch come through");
        let workflows: std::collections::HashSet<u64> = runs.iter().map(|r| r.workflow_id).collect();
        assert!(workflows.len() >= 2, "the sample really has several workflows: {workflows:?}");
        let newest = runs.iter().map(|r| r.updated_at_ms).max().unwrap();
        let now = newest + 5 * MIN;
        let f = facts_for_repo_on("tokio", &runs, now, None);
        assert!(f.iter().all(|x| x.obs == Obs::Fixed), "this sample is all green: nothing may be reported as failed");
        // turn ONE real run red: the repo must now be failing, whichever other workflows pass after it
        let mut red = runs.clone();
        let victim = red.iter_mut().filter(|r| r.event == "push" && r.conclusion.as_deref() == Some("success")).min_by_key(|r| r.updated_at_ms).unwrap();
        victim.conclusion = Some("failure".into());
        let (wf, br, id) = (victim.workflow_id, victim.head_branch.clone(), victim.id);
        let latest_same = red.iter().filter(|r| r.workflow_id == wf && r.head_branch == br && r.id != id && r.updated_at_ms > red.iter().find(|x| x.id == id).unwrap().updated_at_ms).count();
        let g = facts_for_repo_on("tokio", &red, now, None);
        if latest_same == 0 {
            assert_eq!(only(&g, Kind::Build).unwrap().obs, Obs::Failed, "the red run is the newest of its workflow and branch");
        } else {
            assert_eq!(only(&g, Kind::Build).unwrap().obs, Obs::Fixed, "a later run of the same workflow and branch passed, so it is fixed");
        }
    }
}

#[cfg(test)]
mod one_sign_tests {
    use super::*;
    use std::cell::RefCell;

    fn free() -> Moment {
        Moment { auto_open: true, someone_here: true, screen_taken: false, meeting: false, hands_busy: false, sent_back: false }
    }

    /// Runs one failure; returns what the owner got: "say", "banner" or "history".
    async fn signs(blocked: Option<&'static str>, open: Result<(), String>) -> (bool, Vec<&'static str>) {
        let got = RefCell::new(Vec::new());
        let opened = one_sign(
            blocked,
            || async { open },
            || got.borrow_mut().push("say"),
            |history_only| got.borrow_mut().push(if history_only { "history" } else { "banner" }),
        )
        .await;
        (opened, got.into_inner())
    }

    #[tokio::test]
    async fn a_failed_pr_gives_its_panel_or_exactly_one_notification() {
        assert_eq!(signs(None, Ok(())).await, (true, vec!["history"]), "the panel is the only sign");
        assert_eq!(signs(None, Err("GitHub answered 404".into())).await, (false, vec!["say", "banner"]));
        assert_eq!(signs(Some("meeting"), Ok(())).await, (false, vec!["say", "banner"]), "blocked: never tried to open");
    }

    #[test]
    fn the_panel_opens_only_when_the_owner_can_see_it() {
        assert_eq!(no_panel_because(&free(), Some(5), false), None);
        assert!(no_panel_because(&free(), None, false).is_some(), "pull request not found");
        assert!(no_panel_because(&free(), Some(5), true).is_some(), "a second failure must not replace the first");
        for m in [
            Moment { auto_open: false, ..free() },
            Moment { someone_here: false, ..free() },
            Moment { screen_taken: true, ..free() },
            Moment { meeting: true, ..free() },
            Moment { hands_busy: true, ..free() },
            Moment { sent_back: true, ..free() },
        ] {
            assert!(no_panel_because(&m, Some(5), false).is_some());
        }
    }

    #[test]
    fn the_failure_mail_stays_quiet_only_while_the_watcher_really_reads_that_repo() {
        let min = 60_000;
        assert!(!is_covered(None, 0), "never read: the mail speaks");
        let w = cover_window(None, 0);
        assert!(!is_covered(Some(w), 2 * min), "the first look is silent, so the mail still speaks");
        let w = (1..=6).fold(w, |w, i| cover_window(Some(w), i * 2 * min));
        assert_eq!(w, (0, 12 * min));
        assert!(is_covered(Some(w), 13 * min));
        assert!(!is_covered(Some(w), 23 * min), "GitHub out of reach: the mail speaks again");
        assert_eq!(cover_window(Some(w), 60 * min), (60 * min, 60 * min), "a long gap starts anew");
    }
}
