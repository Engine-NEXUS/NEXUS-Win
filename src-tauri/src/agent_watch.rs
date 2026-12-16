//! Agent-completion watcher — lazy Node.js sidecar manager.
//!
//! Watches an external coding-agent CLI (Claude Code, Gemini CLI, Codex,
//! Aider, Hermes Agent, opencode — and any future tool via its own small
//! adapter) and hands completion evidence to the shared lifecycle. Generic
//! output words and file silence cannot finish desktop watches. Local hooks
//! and process exits need no model/API call.
//!
//! The actual spawn-and-watch logic lives in the maintained, MIT-licensed
//! `pty-manager` + `coding-agent-adapters` npm packages
//! (resources/agent_watch_sidecar/), run as a lazily-started local sidecar
//! — exactly like `lazy_stt.rs` manages the Python STT server. This module
//! is the Rust-side process manager + HTTP client + keep-awake/notify glue;
//! it holds no tool-specific knowledge at all. Adding a tool later means
//! adding an adapter inside the sidecar's own node_modules dependency tree
//! (or a small custom adapter file next to `server.cjs`), never touching
//! this file.

use std::io::BufRead;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::Emitter;

use crate::google::types::AlertUrgency;
use crate::keep_awake::KeepAwakeLease;

const AGENT_WATCH_PORT: u16 = 39222;
const SIDECAR_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often Rust polls the sidecar for a given watch's status.
const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// Safety cap so a watch can never leak a keep-awake lease forever if the
/// underlying agent truly never signals completion (e.g. it crashed in a
/// way the adapter doesn't recognize). This is generous on purpose.
const MAX_WATCH_DURATION: Duration = Duration::from_secs(6 * 60 * 60);

/// Per-run secret shared with the sidecar: it refuses every request without it, so no other local
/// process can start coding agents through that port.
fn token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| {
        use ring::rand::SecureRandom;
        let mut bytes = [0u8; 32];
        ring::rand::SystemRandom::new().fill(&mut bytes).expect("system random");
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    })
}

/// HTTP client that always carries the sidecar token.
fn client() -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Ok(v) = reqwest::header::HeaderValue::from_str(token()) {
        headers.insert("x-nexus-token", v);
    }
    reqwest::Client::builder().default_headers(headers).build().unwrap_or_else(|_| reqwest::Client::new())
}

static SIDECAR_CHILD: Mutex<Option<Child>> = Mutex::new(None);
static SIDECAR_RUNNING: AtomicBool = AtomicBool::new(false);
static SIDECAR_STARTING: AtomicBool = AtomicBool::new(false);
static LAST_ACTIVITY: Mutex<Option<Instant>> = Mutex::new(None);

/// Active watches, keyed by the sidecar-issued watch id, holding the
/// keep-awake lease for as long as the watch is in flight.
static ACTIVE_WATCHES: Mutex<Vec<(String, Option<KeepAwakeLease>)>> = Mutex::new(Vec::new());

/// Agents the owner asked NEXUS to watch by voice: (watch id, canonical agent name, quiet-until ms once it has finished).
/// While one is listed the background "has finished" announcer stays quiet for that agent, because the watch says its own
/// line; the entry outlives the finish by `VOICE_WATCH_GRACE_MS` so the two never both speak.
static VOICE_WATCHED: Mutex<Vec<(String, String, Option<u64>)>> = Mutex::new(Vec::new());
const VOICE_WATCH_GRACE_MS: u64 = 45_000;

/// Pure: is an entry still muting the background announcer at `now`?
pub fn voice_watch_mutes(until: Option<u64>, now: u64) -> bool {
    until.map_or(true, |t| now < t)
}

/// Is a watch the owner asked for (by voice) running, or just finished, for this agent?
pub fn is_voice_watched(agent_name: &str) -> bool {
    let now = crate::agent_hooks::now_ms();
    VOICE_WATCHED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, a, until)| a == agent_name && voice_watch_mutes(*until, now))
}

fn canonical_agent_name(target: &str) -> String {
    let lower = target.trim().to_lowercase();
    crate::agent_hooks::Agent::from_name(&lower).map(|a| a.name().to_string()).unwrap_or(lower)
}

/// Whether NEXUS can tell when the agent the owner named stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchHook {
    /// Hooked up: the watch starts.
    Ready(String),
    /// A known agent without its hook installed yet.
    NotInstalled { label: String, name: String },
    /// A known agent that has no hook at all.
    NoHook(String),
    /// Not one of the agents NEXUS can follow.
    Unknown,
}

/// What NEXUS says back to "watch / keep the laptop awake until <agent> finishes". It only promises what it will do.
pub fn watch_reply(state: &WatchHook, spoken_list: &str) -> String {
    match state {
        WatchHook::Ready(label) => format!("Understood, sir. I'll keep the laptop awake and tell you when {label} finishes."),
        WatchHook::NotInstalled { label, name } => format!("I can't tell when {label} stops without its hook, sir. Say hook up {name} first, then ask me again."),
        WatchHook::NoHook(label) => format!("{label} has no hook, sir, so I can't tell when it stops."),
        WatchHook::Unknown => format!("I can only tell when {spoken_list} stops, sir. Say which one, for example keep the laptop awake until Claude finishes."),
    }
}

/// What the watch says when its agent ends.
pub fn finish_line(label: &str, ok: bool) -> String {
    if ok { format!("{label} has finished, sir.") } else { format!("{label} stopped with an error, sir.") }
}

fn agent_label(adapter: &str) -> String {
    crate::agent_hooks::Agent::from_name(&canonical_agent_name(adapter))
        .map(|a| a.label().to_string())
        .unwrap_or_else(|| adapter.to_string())
}

/// The most the sidebar is given. A longer answer keeps its end, where agents put their conclusion.
const ANSWER_MAX_CHARS: usize = 12_000;

/// The agent's cleaned output as sidebar text; None when there is nothing to show.
fn answer_for_sidebar(answer: &str) -> Option<String> {
    let text = answer.trim();
    if text.is_empty() {
        return None;
    }
    let count = text.chars().count();
    if count <= ANSWER_MAX_CHARS {
        return Some(text.to_string());
    }
    let tail: String = text.chars().skip(count - ANSWER_MAX_CHARS).collect();
    Some(format!("(earlier output left out)\n\n{tail}"))
}

/// What to say when a sidecar task ends. A task the user stopped says nothing.
fn spoken_end(adapter: &str, status: &str) -> Option<String> {
    let label = agent_label(adapter);
    match status {
        "done" => Some(finish_line(&label, true)),
        "error" => Some(finish_line(&label, false)),
        "expired" => Some(format!("I stopped watching {label}, sir. I could not confirm that it finished.")),
        _ => None,
    }
}

/// The tools the sidecar can start and watch (its own `adapters` list). Voice tasks are routed to the sidecar only
/// for these; Antigravity, Cursor, Trae, Windsurf and VS Code stay on the direct path because nothing here can
/// follow them to the end.
pub const SIDECAR_ADAPTERS: &[&str] = &["claude", "gemini", "codex", "aider", "hermes", "opencode"];

/// Which sidecar adapter a spoken agent name means. Whole words only, so "strategy" never matches "agy" and
/// "claude code" still means "claude".
pub fn sidecar_adapter_for(spoken: &str) -> Option<&'static str> {
    let lower = spoken.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    SIDECAR_ADAPTERS.iter().copied().find(|id| words.contains(id))
}

/// A watch needs a real project folder: with none the agent would start in the sidecar's own folder, inside the
/// NEXUS install, with permission to edit it.
pub fn usable_workdir(workdir: Option<&str>) -> Option<&str> {
    workdir.map(str::trim).filter(|w| !w.is_empty())
}

/// The health-check request the sidecar accepts: it answers 403 to anything without its token and a Host that
/// carries the port (DNS-rebinding guard in server.cjs). The first version sent neither, so the check always failed
/// and no watch could ever start.
fn health_request(token: &str) -> String {
    format!(
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{AGENT_WATCH_PORT}\r\nx-nexus-token: {token}\r\nConnection: close\r\n\r\n"
    )
}

/// True when the sidecar's Node process has ended (crash, kill). Pure over the child handle.
fn child_has_exited(child: &mut Child) -> bool {
    !matches!(child.try_wait(), Ok(None))
}

fn sidecar_dir() -> Option<std::path::PathBuf> {
    let candidates = [
        // Dev: .../src-tauri/target/release/../../../resources/agent_watch_sidecar
        std::env::current_exe()
            .ok()?
            .parent()? // target/release
            .parent()? // target
            .parent()? // src-tauri
            .join("resources")
            .join("agent_watch_sidecar"),
        // Production: <app_dir>/resources/agent_watch_sidecar
        std::env::current_exe()
            .ok()?
            .parent()?
            .join("resources")
            .join("agent_watch_sidecar"),
    ];
    for path in &candidates {
        if path.join("server.cjs").exists() {
            return Some(path.clone());
        }
    }
    None
}

/// Find a working Node.js interpreter on PATH. Node is not bundled with
/// NEXUS (unlike the Python STT sidecar's own `find_python`, there is no
/// Windows-registry fallback here yet) — a user running coding-agent CLIs
/// almost certainly already has Node installed for those tools themselves,
/// but this is a real, known gap for a user who somehow has agent CLIs
/// without Node. Reported honestly via `sidecar_unavailable_reason()`.
fn find_node() -> Option<String> {
    for cmd in &["node", "node.exe"] {
        if let Ok(output) = crate::no_window::command(cmd).arg("--version").output() {
            if output.status.success() {
                return Some(cmd.to_string());
            }
        }
    }
    None
}

/// Human-readable reason the feature is unavailable, or `None` if it's
/// ready to use. Checked by the frontend before showing the watch UI.
pub fn sidecar_unavailable_reason() -> Option<String> {
    if sidecar_dir().is_none() {
        return Some("agent-watch sidecar files not found".to_string());
    }
    if find_node().is_none() {
        return Some(
            "Node.js not found on PATH — install Node.js to use agent-completion watching"
                .to_string(),
        );
    }
    None
}

/// Blocking raw-socket health check — callable from any thread, no tokio
/// runtime required. Mirrors `lazy_stt.rs::is_stt_responsive`.
fn is_sidecar_responsive() -> bool {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let addr = format!("127.0.0.1:{AGENT_WATCH_PORT}");
    let timeout = Duration::from_millis(500);
    let Ok(parsed) = addr.parse() else { return false };
    match TcpStream::connect_timeout(&parsed, timeout) {
        Ok(mut stream) => {
            stream.set_read_timeout(Some(timeout)).ok();
            stream.set_write_timeout(Some(timeout)).ok();
            let request = health_request(token());
            if stream.write_all(request.as_bytes()).is_err() {
                return false;
            }
            let mut response = Vec::new();
            if stream.read_to_end(&mut response).is_err() {
                return false;
            }
            let response_str = String::from_utf8_lossy(&response);
            response_str.contains("200") && response_str.contains("\"ok\":true")
        }
        Err(_) => false,
    }
}

/// Install the sidecar's npm dependencies (`pty-manager` +
/// `coding-agent-adapters`, ~68 MB incl. node-pty's native prebuilt
/// binary) the first time this feature is used. Not bundled in the
/// installer — mirrors how Kokoro's model/voice files are downloaded on
/// first use rather than shipped, to keep the installer small for the
/// large majority of users who never touch this feature. Blocking; call
/// via `spawn_blocking` from async code.
fn ensure_deps_installed(dir: &std::path::Path) -> Result<(), String> {
    if dir.join("node_modules").join("pty-manager").exists() {
        return Ok(());
    }
    tracing::info!("agent_watch: installing sidecar dependencies (one-time, ~68 MB)...");
    let npm_cmd = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let mut cmd = Command::new(npm_cmd);
    cmd.arg("install")
        .arg("--no-audit")
        .arg("--no-fund")
        .current_dir(dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("could not run npm install: {e} (is Node.js/npm installed?)"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("npm install failed: {stderr}"));
    }
    tracing::info!("agent_watch: sidecar dependencies installed");
    Ok(())
}

/// Start the sidecar if it's not already running. Safe to call repeatedly;
/// a compare-and-swap guard prevents concurrent spawns, exactly like
/// `lazy_stt.rs::ensure_stt_running`.
fn ensure_sidecar_running() {
    if SIDECAR_RUNNING.load(Ordering::Relaxed) {
        // "Running" was never reset when Node died, so a crashed sidecar was never started again.
        let died = SIDECAR_CHILD.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map_or(false, child_has_exited);
        if !died {
            return;
        }
        tracing::warn!("agent_watch: the sidecar process ended on its own, starting it again");
        SIDECAR_CHILD.lock().unwrap_or_else(|e| e.into_inner()).take();
        SIDECAR_RUNNING.store(false, Ordering::Relaxed);
    }
    if SIDECAR_STARTING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    if is_sidecar_responsive() {
        SIDECAR_RUNNING.store(true, Ordering::Relaxed);
        SIDECAR_STARTING.store(false, Ordering::SeqCst);
        *LAST_ACTIVITY.lock().unwrap() = Some(Instant::now());
        return;
    }

    let Some(dir) = sidecar_dir() else {
        SIDECAR_STARTING.store(false, Ordering::SeqCst);
        tracing::warn!("agent_watch: sidecar files not found, skipping");
        return;
    };
    let Some(node_cmd) = find_node() else {
        SIDECAR_STARTING.store(false, Ordering::SeqCst);
        tracing::warn!("agent_watch: Node.js not found on PATH, skipping");
        return;
    };

    let mut cmd = crate::no_window::command(&node_cmd);
    cmd.arg("server.cjs")
        .current_dir(&dir)
        .env("AGENT_WATCH_PORT", AGENT_WATCH_PORT.to_string())
        .env("AGENT_WATCH_TOKEN", token())
        .env("NEXUS_PARENT_PID", std::process::id().to_string())
        // the open pipe is the sidecar's lifeline: when this process ends it closes and the sidecar exits
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    match cmd.spawn() {
        Ok(mut child) => {
            let pid = child.id();
            if let Some(out) = child.stdout.take() {
                spawn_drain("OUT", out);
            }
            if let Some(err) = child.stderr.take() {
                spawn_drain("ERR", err);
            }
            *SIDECAR_CHILD.lock().unwrap() = Some(child);
            SIDECAR_RUNNING.store(true, Ordering::Relaxed);
            SIDECAR_STARTING.store(false, Ordering::SeqCst);
            *LAST_ACTIVITY.lock().unwrap() = Some(Instant::now());
            tracing::info!("agent_watch: sidecar started (PID {pid})");

            std::thread::spawn(move || {
                for _ in 0..30 {
                    std::thread::sleep(Duration::from_millis(500));
                    if is_sidecar_responsive() {
                        tracing::info!("agent_watch: sidecar ready");
                        return;
                    }
                }
                tracing::warn!("agent_watch: sidecar did not become ready in 15s");
            });
        }
        Err(e) => {
            SIDECAR_STARTING.store(false, Ordering::SeqCst);
            tracing::error!("agent_watch: failed to start sidecar: {e}");
        }
    }
}

fn spawn_drain<R: std::io::Read + Send + 'static>(label: &'static str, pipe: R) {
    std::thread::Builder::new()
        .name(format!("agent-watch-{label}"))
        .spawn(move || {
            for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
                tracing::info!("[AGENT-WATCH-{label}] {line}");
            }
        })
        .ok();
}

fn mark_activity() {
    *LAST_ACTIVITY.lock().unwrap() = Some(Instant::now());
}

/// Kill the sidecar if nothing has watched anything for a while. Called
/// periodically from a background thread, mirroring `lazy_stt.rs`'s idle
/// monitor shape (this feature's idle RAM cost is small — a bare Node
/// process with no PTY children — but the convention is kept for parity
/// and because a PTY session that somehow outlives its watch record should
/// still be reaped by killing the whole sidecar).
pub fn check_sidecar_idle() {
    if !SIDECAR_RUNNING.load(Ordering::Relaxed) {
        return;
    }
    if !ACTIVE_WATCHES.lock().unwrap().is_empty() {
        mark_activity();
        return;
    }
    let should_kill = {
        let last = LAST_ACTIVITY.lock().unwrap();
        matches!(*last, Some(t) if Instant::now().duration_since(t) > SIDECAR_IDLE_TIMEOUT)
    };
    if should_kill {
        tracing::info!("agent_watch: sidecar idle, stopping");
        let mut guard = SIDECAR_CHILD.lock().unwrap();
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        SIDECAR_RUNNING.store(false, Ordering::Relaxed);
        *LAST_ACTIVITY.lock().unwrap() = None;
    }
}

pub fn start_idle_monitor() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(30));
        check_sidecar_idle();
    });
}

fn sidecar_url(path: &str) -> String {
    format!("http://127.0.0.1:{AGENT_WATCH_PORT}{path}")
}

/// Start watching an agent. `adapter_type` must be in `SIDECAR_ADAPTERS`; `workdir` must be a real folder.
/// `prompt`, if given, is sent as the task once the
/// session is up (works for both the adapters' non-interactive automation
/// mode and their interactive mode — either way it's the one line the
/// caller asked the agent to do). Returns the sidecar-issued watch id.
pub async fn start_watch<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    adapter_type: String,
    workdir: Option<String>,
    prompt: Option<String>,
) -> Result<String, String> {
    if let Some(reason) = sidecar_unavailable_reason() {
        return Err(reason);
    }
    let workdir = usable_workdir(workdir.as_deref()).map(str::to_string);
    if workdir.is_none() {
        return Err("no project folder to run it in".to_string());
    }
    let Some(dir) = sidecar_dir() else {
        return Err("agent-watch sidecar files not found".to_string());
    };
    tokio::task::spawn_blocking(move || ensure_deps_installed(&dir))
        .await
        .map_err(|e| format!("install task panicked: {e}"))??;
    ensure_sidecar_running();
    for _ in 0..30 {
        if is_sidecar_responsive() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if !is_sidecar_responsive() {
        return Err("agent-watch sidecar did not start in time".to_string());
    }

    let client = client();
    let preset = {
        use tauri::Manager;
        let configured = app
            .path()
            .app_data_dir()
            .map(|d| crate::action_kernel::policy::load(&d).agent_approval)
            .unwrap_or_default();
        crate::action_kernel::policy::safe_agent_preset(&configured)
    };
    let body = serde_json::json!({
        "type": adapter_type,
        "workdir": workdir,
        "prompt": prompt,
        // never autonomous: see action_kernel::policy::safe_agent_preset
        "adapterConfig": { "approvalPreset": preset },
    });
    let resp = client
        .post(sidecar_url("/watch"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("failed to reach agent-watch sidecar: {e}"))?;
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("bad response from agent-watch sidecar: {e}"))?;
    let id = json
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            json.get("error")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| "agent-watch sidecar returned no watch id".to_string())
        })?
        .to_string();

    mark_activity();
    crate::agent_lifecycle_runtime::owned(&app,&adapter_type,workdir.as_deref(),&id,crate::agent_lifecycle::Kind::Start,false);
    ACTIVE_WATCHES.lock().unwrap().push((id.clone(), None));
    // This watch says its own finish line, so the background "has finished" announcer (the agent's hook) stays quiet.
    VOICE_WATCHED.lock().unwrap_or_else(|e| e.into_inner()).push((id.clone(), canonical_agent_name(&adapter_type), None));

    let poll_id = id.clone();
    let poll_adapter = adapter_type.clone();
    tauri::async_runtime::spawn(async move {
        poll_watch_until_done(app, poll_id, poll_adapter).await;
    });

    Ok(id)
}

async fn poll_watch_until_done<R: tauri::Runtime>(app: tauri::AppHandle<R>, id: String, adapter_type: String) {
    let client=client();
    let started=Instant::now();
    let mut last_status=String::new();
    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        if !ACTIVE_WATCHES.lock().unwrap().iter().any(|(wid,_)|wid==&id) {break}
        mark_activity();
        if started.elapsed()>MAX_WATCH_DURATION {break}
        // Move the shared receipts on (settle time) without announcing anything: the line below is ours.
        crate::agent_lifecycle_runtime::poll(&app,true);
        let phase=crate::agent_lifecycle_runtime::owned_phase(&adapter_type,&id);
        if matches!(phase,Some(crate::agent_lifecycle::Phase::Complete|crate::agent_lifecycle::Phase::Failed|crate::agent_lifecycle::Phase::Expired|crate::agent_lifecycle::Phase::Cancelled)) {
            let status=match phase {Some(crate::agent_lifecycle::Phase::Complete)=>"done",Some(crate::agent_lifecycle::Phase::Failed)=>"error",Some(crate::agent_lifecycle::Phase::Expired)=>"expired",_=>"stopped"};
            let _=client.post(sidecar_url(&format!("/watch/{id}/observed"))).json(&serde_json::json!({"status":status})).send().await;
            let payload=serde_json::json!({"id":id,"type":adapter_type,"status":status});
            match status {
                "done"=>{let _=app.emit("agent_watch:done",&payload);},
                "error"=>{let _=app.emit("agent_watch:error",&payload);},
                _=>{let _=app.emit("agent_watch:stopped",&payload);},
            }
            // Show what the agent answered, in the sidebar.
            let mut shown=false;
            if status=="done"||status=="error" {
                if let Ok(resp)=client.get(sidecar_url(&format!("/watch/{id}"))).send().await {
                    if let Ok(json)=resp.json::<serde_json::Value>().await {
                        if let Some(text)=answer_for_sidebar(json.get("answer").and_then(|v|v.as_str()).unwrap_or("")) {
                            match crate::commands::show_sidebar_with_content(app.clone(),format!("{}: result",agent_label(&adapter_type)),text).await {
                                Ok(())=>shown=true,
                                Err(e)=>tracing::warn!("agent_watch: could not show the answer: {e}"),
                            }
                        } else {
                            tracing::warn!("agent_watch: the agent printed nothing to show");
                        }
                    }
                }
            }
            // NEXUS promised to say when it is done. Nothing else announces a sidecar task (found 2026-12-07 in an
            // isolated run: the agent finished and nothing was said).
            if let Some(mut line)=spoken_end(&adapter_type,status) {
                if shown { line.push_str(" The answer is in the sidebar."); }
                tracing::info!("agent_watch: telling the owner: {line}");
                crate::proactive_policy::submit(&app,format!("agent_watch_done_{id}"),line,AlertUrgency::High);
            }
            break;
        }
        let Ok(resp)=client.get(sidecar_url(&format!("/watch/{id}"))).send().await else {continue};
        if !resp.status().is_success() {continue}
        let Ok(json)=resp.json::<serde_json::Value>().await else {continue};
        let status=json.get("status").and_then(|v|v.as_str()).unwrap_or("unknown");
        if status!=last_status {
            match status {
                "done"=>{
                    if json.pointer("/detail/reason").and_then(|v|v.as_str())==Some("process_exit") {
                        crate::agent_lifecycle_runtime::owned_exit(&app,&adapter_type,&id,false);
                    } else {crate::agent_lifecycle_runtime::owned(&app,&adapter_type,None,&id,crate::agent_lifecycle::Kind::Stop,false);}
                }
                "error"=>crate::agent_lifecycle_runtime::owned(&app,&adapter_type,None,&id,crate::agent_lifecycle::Kind::Stop,true),
                "stopped"=>{crate::agent_lifecycle_runtime::cancel_owned(&id);break},
                "login_required"|"blocked"=>{
                    crate::agent_lifecycle_runtime::owned(&app,&adapter_type,None,&id,crate::agent_lifecycle::Kind::Wait,false);
                    let _=app.emit("agent_watch:login_required",&json);
                    crate::proactive_policy::submit(&app,format!("agent_watch_wait_{id}"),format!("{adapter_type} needs your input before it can continue, sir."),AlertUrgency::High);
                }
                "working" if !last_status.is_empty()=>crate::agent_lifecycle_runtime::owned(&app,&adapter_type,None,&id,crate::agent_lifecycle::Kind::Start,false),
                _=>{}
            }
            last_status=status.to_string();
        }
        let _=app.emit("agent_watch:progress",&json);
    }
    ACTIVE_WATCHES.lock().unwrap().retain(|(wid,_)|wid!=&id);
    // Keep muting the background announcer for a short grace, then forget the watch.
    let until=crate::agent_hooks::now_ms()+VOICE_WATCH_GRACE_MS;
    let mut g=VOICE_WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    let now=crate::agent_hooks::now_ms();
    for e in g.iter_mut() { if e.0==id {e.2=Some(until);} }
    g.retain(|(_,_,u)| voice_watch_mutes(*u,now));
}

/// Watch any desktop agent, IDE (Antigravity, Cursor, Trae, VS Code), or running terminal task.
/// Holds a KeepAwakeLease until the task finishes, then proactively alerts the user via TTS.
pub async fn start_desktop_or_ide_watch<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    target_name: String,
    workdir: Option<String>,
) -> Result<String, String> {
    let id = format!("ide_watch_{}",crate::network::uuid_v4());

    let lease = crate::keep_awake::acquire_pinned(crate::keep_awake::MAX_WATCH_HOLD);
    ACTIVE_WATCHES.lock().unwrap().push((id.clone(), lease));
    VOICE_WATCHED.lock().unwrap_or_else(|e| e.into_inner()).push((id.clone(), canonical_agent_name(&target_name), None));

    let watch_id = id.clone();
    let poll_app = app.clone();
    let poll_target = target_name.clone();

    tauri::async_runtime::spawn(async move {
        poll_desktop_task_quiescence(poll_app, watch_id, poll_target, workdir).await;
    });

    Ok(id)
}

async fn poll_desktop_task_quiescence<R: tauri::Runtime>(app: tauri::AppHandle<R>, id: String, target_name: String, workdir: Option<String>) {
    let started=Instant::now();
    let since=crate::agent_hooks::now_ms();
    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        if !ACTIVE_WATCHES.lock().unwrap().iter().any(|(wid,_)|wid==&id) {break}
        if started.elapsed()>MAX_WATCH_DURATION {
            crate::proactive_policy::submit(&app,format!("agent_watch_expired_{id}"),format!("I stopped watching {target_name}, sir. I could not confirm that it finished."),AlertUrgency::High);
            break;
        }
        if let Some(phase)=crate::agent_lifecycle_runtime::desktop_result(&target_name,workdir.as_deref(),since) {
            let status=if phase==crate::agent_lifecycle::Phase::Complete {"done"} else {"error"};
            let payload=serde_json::json!({"id":id,"type":target_name,"status":status});
            if status=="done" {let _=app.emit("agent_watch:done",&payload);} else {let _=app.emit("agent_watch:error",&payload);}
            // The owner asked to be told: say it here (the background announcer stays quiet for this agent), once.
            // Only a real hook completion gets here; filesystem silence cannot.
            let label=crate::agent_hooks::Agent::from_name(&canonical_agent_name(&target_name)).map(|a|a.label().to_string()).unwrap_or_else(||target_name.clone());
            crate::proactive_policy::submit(&app,format!("agent_watch_done_{id}"),finish_line(&label,status=="done"),AlertUrgency::High);
            break;
        }
    }
    ACTIVE_WATCHES.lock().unwrap().retain(|(wid,_)|wid!=&id);
}

/// Stop a watch and release its keep-awake lease immediately.
pub async fn stop_watch(id: String) -> Result<(), String> {
    crate::agent_lifecycle_runtime::cancel_owned(&id);
    ACTIVE_WATCHES.lock().unwrap().retain(|(wid,_)|wid!=&id);
    if is_sidecar_responsive() {
        let client = client();
        let _ = client.post(sidecar_url(&format!("/watch/{id}/stop"))).send().await;
    }
    ACTIVE_WATCHES.lock().unwrap().retain(|(wid, _)| wid != &id);
    Ok(())
}

/// Every watch the sidecar knows about (id/type/status/timestamps, no
/// output), for a Settings panel to list. Empty, not an error, when the
/// sidecar isn't running — a UI polling this while idle shouldn't need to
/// distinguish "never started" from "nothing running".
pub async fn list_watches() -> Result<serde_json::Value, String> {
    if !is_sidecar_responsive() {
        return Ok(serde_json::json!({ "watches": [] }));
    }
    let client = client();
    let resp = client
        .get(sidecar_url("/watch"))
        .send()
        .await
        .map_err(|e| format!("failed to reach agent-watch sidecar: {e}"))?;
    let mut json:serde_json::Value=resp.json().await.map_err(|e| format!("bad response: {e}"))?;
    if let Some(watches)=json.get_mut("watches").and_then(|v|v.as_array_mut()) {
        for watch in watches {
            let phase=watch.get("type").and_then(|v|v.as_str()).zip(watch.get("id").and_then(|v|v.as_str()))
                .and_then(|(agent,id)|crate::agent_lifecycle_runtime::owned_phase(agent,id));
            if let Some(phase)=phase {
                watch["status"]=serde_json::json!(match phase {
                    crate::agent_lifecycle::Phase::Complete=>"done",crate::agent_lifecycle::Phase::Failed=>"error",
                    crate::agent_lifecycle::Phase::Cancelled=>"stopped",crate::agent_lifecycle::Phase::Expired=>"expired",
                    crate::agent_lifecycle::Phase::Waiting=>"blocked",crate::agent_lifecycle::Phase::Unknown=>"unknown",_=>"working"});
            }
        }
    }
    Ok(json)
}

// --- Tauri commands --------------------------------------------------

#[tauri::command]
pub fn agent_watch_unavailable_reason() -> Option<String> {
    sidecar_unavailable_reason()
}

#[tauri::command]
pub async fn agent_watch_stop(id: String) -> Result<(), String> {
    stop_watch(id).await
}

#[tauri::command]
pub async fn agent_watch_list_watches() -> Result<serde_json::Value, String> {
    list_watches().await
}

#[cfg(test)]
mod tests {
    #[test]
    fn watch_replies_only_promise_what_will_happen() {
        let ok = watch_reply(&WatchHook::Ready("Claude Code".into()), "Claude Code and Codex");
        assert!(ok.contains("keep the laptop awake") && ok.contains("Claude Code finishes"), "{ok}");
        let hook = watch_reply(&WatchHook::NotInstalled { label: "Codex".into(), name: "codex".into() }, "");
        assert!(hook.contains("hook up codex") && !hook.contains("awake"), "no promise without a hook: {hook}");
        assert!(watch_reply(&WatchHook::NoHook("Cursor".into()), "").contains("no hook"));
        assert!(watch_reply(&WatchHook::Unknown, "Claude Code and Codex").contains("Claude Code and Codex"));
    }

    #[test]
    fn a_finished_voice_watch_keeps_the_background_line_quiet_for_a_while_then_stops() {
        assert!(voice_watch_mutes(None, 1_000), "a running watch mutes");
        assert!(voice_watch_mutes(Some(2_000), 1_999), "still inside the grace after the finish");
        assert!(!voice_watch_mutes(Some(2_000), 2_000), "after the grace the background line may speak again");
    }

    #[test]
    fn the_finish_line_names_the_agent_and_the_outcome() {
        assert_eq!(finish_line("Claude Code", true), "Claude Code has finished, sir.");
        assert_eq!(finish_line("Codex", false), "Codex stopped with an error, sir.");
    }

    use super::*;

    #[test]
    fn the_health_request_carries_the_token_and_a_host_with_the_port() {
        let r = health_request("abc123");
        assert!(r.contains("x-nexus-token: abc123\r\n"), "{r}");
        assert!(r.contains(&format!("Host: 127.0.0.1:{AGENT_WATCH_PORT}\r\n")), "{r}");
        assert!(r.starts_with("GET /health HTTP/1.1\r\n") && r.ends_with("\r\n\r\n"));
    }

    #[test]
    fn the_health_request_is_accepted_by_a_server_that_enforces_both() {
        // A stand-in for server.cjs: 200 only when the token and the Host with port are present.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
            let ok = req.contains("x-nexus-token: secret\r\n") && req.contains(&format!("host: 127.0.0.1:{AGENT_WATCH_PORT}\r\n"));
            let body = if ok { "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true}" } else { "HTTP/1.1 403 Forbidden\r\n\r\n{}" };
            s.write_all(body.as_bytes()).unwrap();
        });
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(health_request("secret").as_bytes()).unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        h.join().unwrap();
        assert!(out.contains("200") && out.contains("\"ok\":true"), "{out}");
    }

    #[test]
    fn a_sidecar_that_ended_is_noticed() {
        let mut cmd = if cfg!(windows) { let mut c = Command::new("cmd"); c.args(["/C", "exit", "0"]); c } else { Command::new("true") };
        let mut child = cmd.spawn().unwrap();
        child.wait().unwrap();
        assert!(child_has_exited(&mut child));
        let mut live = if cfg!(windows) { let mut c = Command::new("cmd"); c.args(["/C", "ping -n 6 127.0.0.1 >nul"]); c } else { let mut c = Command::new("sleep"); c.arg("5"); c };
        let mut live = live.spawn().unwrap();
        assert!(!child_has_exited(&mut live));
        let _ = live.kill();
        let _ = live.wait();
    }

    #[test]
    fn spoken_agent_names_match_whole_words_of_the_sidecar_list_only() {
        assert_eq!(sidecar_adapter_for("Claude Code"), Some("claude"));
        assert_eq!(sidecar_adapter_for("codex"), Some("codex"));
        assert_eq!(sidecar_adapter_for("OpenCode"), Some("opencode"));
        assert_eq!(sidecar_adapter_for("strategy"), None);
        assert_eq!(sidecar_adapter_for("agy"), None);
        assert_eq!(sidecar_adapter_for("antigravity"), None);
        assert_eq!(sidecar_adapter_for("cursor"), None);
        assert_eq!(sidecar_adapter_for("aiders"), None);
    }

    #[test]
    fn every_way_a_task_ends_is_told_except_a_stop_the_user_asked_for() {
        assert_eq!(spoken_end("claude", "done").as_deref(), Some("Claude Code has finished, sir."));
        assert_eq!(spoken_end("claude", "error").as_deref(), Some("Claude Code stopped with an error, sir."));
        assert!(spoken_end("claude", "expired").is_some_and(|l| l.contains("could not confirm")));
        assert_eq!(spoken_end("claude", "stopped"), None);
    }

    #[test]
    fn the_sidebar_gets_the_answer_and_keeps_the_end_of_a_long_one() {
        assert_eq!(answer_for_sidebar("  \n "), None);
        assert_eq!(answer_for_sidebar(" one file ").as_deref(), Some("one file"));
        let long = format!("{}END", "é".repeat(ANSWER_MAX_CHARS + 50));
        let shown = answer_for_sidebar(&long).unwrap();
        assert!(shown.starts_with("(earlier output left out)") && shown.ends_with("END"));
        assert!(shown.chars().count() < ANSWER_MAX_CHARS + 40);
    }

    #[test]
    fn a_watch_never_starts_without_a_project_folder() {
        assert_eq!(usable_workdir(None), None);
        assert_eq!(usable_workdir(Some("   ")), None);
        assert_eq!(usable_workdir(Some(" C:\\code\\app ")), Some("C:\\code\\app"));
    }

    #[test]
    fn sidecar_url_builds_against_the_fixed_local_port() {
        assert_eq!(sidecar_url("/health"), "http://127.0.0.1:39222/health");
    }
}
