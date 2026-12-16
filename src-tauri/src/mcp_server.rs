//! NEXUS as a tool server for coding agents (plan 210, P4): an agent you set up yourself (Claude Code, Codex, ...) can ask
//! NEXUS three small things over the Model Context Protocol. This is the server side; `mcp_client` is the other direction.
//!
//! **What it offers** (and nothing else, by a test):
//! * `get_active_context`: the app, window title and trimmed address of the window you are in. A private window (bank,
//!   password manager, wallet) is refused, with nothing about it in the answer.
//! * `search_memory_redacted`: saved facts matching a short query, with personal data masked, sensitive keys left out, no
//!   conversation history and no profile. What is returned is written to the cloud-send log, because the agent forwards it
//!   to a model.
//! * `send_plain_notice`: a short line NEXUS says, labelled with who sent it. It is never read as a command.
//!
//! **What it never does:** run a command, click, type, open anything, send a message, or change a setting or a schedule.
//! There is deliberately no tool that drives the screen (any program holding the token could use it).
//!
//! **Protection:** off by default and nothing listens while it is off; loopback only; a token of its own (keychain, can be
//! rotated); `Origin` and `Host` are checked (DNS rebinding); a size limit and rate limits. Both protocol eras are served:
//! the stateless 2026-07-28 revision (`server/discover`, version and method in headers and body, checked against each other)
//! and the earlier handshake revisions 2025-03-26 to 2025-11-25 (`initialize`). No sessions, no streams.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub const PORT: u16 = 39223;
const ENDPOINT: &str = "/mcp";
const TOKEN_SERVICE: &str = "mcp_server";
/// Bigger than any call needs (a query or one short line).
pub const MAX_BODY: usize = 16 * 1024;
const MAX_HEAD: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 8;
const REQUESTS_PER_MINUTE: usize = 120;
const NOTICES_PER_HOUR: usize = 6;
const NOTICE_MIN_GAP_MS: u64 = 20_000;
const MAX_NOTICE_CHARS: usize = 300;
const MIN_QUERY_CHARS: usize = 2;
const MAX_QUERY_CHARS: usize = 200;
const MEMORY_BUDGET: usize = 1200;
const MAX_CALLER_CHARS: usize = 30;

const MODERN: &[&str] = &["2026-07-28"];
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";

const E_PARSE: i64 = -32700;
const E_INVALID_REQUEST: i64 = -32600;
const E_METHOD: i64 = -32601;
const E_PARAMS: i64 = -32602;
const E_HEADER_MISMATCH: i64 = -32020;
const E_UNSUPPORTED_VERSION: i64 = -32022;

// ─── The pure protocol ─────────────────────────────────────────────────

pub struct HttpReq {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpReq {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
    }
}

#[derive(Debug, PartialEq)]
pub struct HttpResp {
    pub status: u16,
    pub body: String,
    pub extra: Vec<(&'static str, String)>,
}

fn resp(status: u16, body: Value) -> HttpResp {
    HttpResp { status, body: body.to_string(), extra: vec![] }
}

fn accepted() -> HttpResp {
    HttpResp { status: 202, body: String::new(), extra: vec![] }
}

fn rpc_error(status: u16, id: &Value, code: i64, message: &str, data: Option<Value>) -> HttpResp {
    let mut error = json!({ "code": code, "message": message });
    if let Some(d) = data {
        error["data"] = d;
    }
    resp(status, json!({ "jsonrpc": "2.0", "id": id, "error": error }))
}

pub struct Cfg<'a> {
    pub enabled: bool,
    pub token: &'a str,
    pub port: u16,
}

/// What the tools reach. The app implements it; the tests use a fake.
pub trait Backend {
    fn active_context(&self) -> Result<Value, String>;
    fn search_memory(&self, query: &str) -> Result<String, String>;
    fn notice(&self, caller: &str, text: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct Limits {
    requests: VecDeque<u64>,
    notices: VecDeque<u64>,
}

impl Limits {
    fn take_request(&mut self, now_ms: u64) -> bool {
        while self.requests.front().is_some_and(|t| now_ms.saturating_sub(*t) >= 60_000) {
            self.requests.pop_front();
        }
        if self.requests.len() >= REQUESTS_PER_MINUTE {
            return false;
        }
        self.requests.push_back(now_ms);
        true
    }

    fn take_notice(&mut self, now_ms: u64) -> bool {
        while self.notices.front().is_some_and(|t| now_ms.saturating_sub(*t) >= 3_600_000) {
            self.notices.pop_front();
        }
        if self.notices.len() >= NOTICES_PER_HOUR || self.notices.back().is_some_and(|t| now_ms.saturating_sub(*t) < NOTICE_MIN_GAP_MS) {
            return false;
        }
        self.notices.push_back(now_ms);
        true
    }
}

fn supported_all() -> Vec<&'static str> {
    MODERN.iter().chain(LEGACY.iter()).copied().collect()
}

/// The tools, exactly these three.
pub fn tools() -> Value {
    json!([
        {
            "name": "get_active_context",
            "description": "The app, window title and trimmed address of the window the user is in right now. Refused for private windows (banking, password managers, wallets).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        },
        {
            "name": "search_memory_redacted",
            "description": "Saved facts about the user that match a short query, with personal data masked. No conversation history. What it returns is recorded in the user's cloud-send log.",
            "inputSchema": {
                "type": "object",
                "properties": { "query": { "type": "string", "minLength": MIN_QUERY_CHARS, "maxLength": MAX_QUERY_CHARS } },
                "required": ["query"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        },
        {
            "name": "send_plain_notice",
            "description": "Have NEXUS say one short line to the user, labelled as coming from you. It is only spoken or shown: it is never run as a command. At most 6 per hour.",
            "inputSchema": {
                "type": "object",
                "properties": { "text": { "type": "string", "minLength": 1, "maxLength": MAX_NOTICE_CHARS } },
                "required": ["text"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        }
    ])
}

/// A name another program gave itself, made safe to say aloud and to show: letters, digits, space, `-` and `_`, 30 at most.
pub fn caller_label(raw: Option<&str>) -> String {
    let clean: String = raw
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .take(MAX_CALLER_CHARS)
        .collect();
    let clean = clean.trim().to_string();
    if clean.is_empty() {
        "a connected program".to_string()
    } else {
        clean
    }
}

/// The text of a notice: control characters removed, whitespace collapsed. Pure.
pub fn clean_notice(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What is said aloud for a notice. Pure.
pub fn notice_line(caller: &str, text: &str) -> String {
    format!("A message from {caller}: {text}")
}

fn decode_name(value: &str) -> Option<String> {
    use base64::Engine;
    match value.strip_prefix("=?base64?").and_then(|v| v.strip_suffix("?=")) {
        Some(b64) => base64::engine::general_purpose::STANDARD.decode(b64).ok().and_then(|b| String::from_utf8(b).ok()),
        None => Some(value.to_string()),
    }
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn bearer_ok(header: Option<&str>, token: &str) -> bool {
    match header {
        Some(h) if !token.is_empty() => h.strip_prefix("Bearer ").is_some_and(|t| constant_time_eq(t.trim(), token)),
        _ => false,
    }
}

fn origin_ok(origin: &str, port: u16) -> bool {
    origin == format!("http://127.0.0.1:{port}") || origin == format!("http://localhost:{port}")
}

fn host_ok(host: &str, port: u16) -> bool {
    let h = host.to_ascii_lowercase();
    h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}")
}

/// One request, start to finish. Pure over the clock and the backend.
pub fn handle(req: &HttpReq, cfg: &Cfg, limits: &mut Limits, now_ms: u64, backend: &dyn Backend) -> HttpResp {
    let no_id = Value::Null;
    // off: nothing to find, nothing to learn
    if !cfg.enabled {
        return resp(404, json!({ "error": "not found" }));
    }
    // DNS rebinding: a web page can reach this port, but it cannot choose a loopback Host and Origin
    if let Some(origin) = req.header("Origin") {
        if !origin_ok(origin, cfg.port) {
            return rpc_error(403, &no_id, E_INVALID_REQUEST, "Origin not allowed", None);
        }
    }
    match req.header("Host") {
        Some(host) if host_ok(host, cfg.port) => {}
        _ => return rpc_error(403, &no_id, E_INVALID_REQUEST, "Host not allowed", None),
    }
    if req.path != ENDPOINT {
        return resp(404, json!({ "error": "not found" }));
    }
    if req.method != "POST" {
        // no stream to open, no session to end
        let mut r = resp(405, json!({ "error": "method not allowed" }));
        r.extra.push(("Allow", "POST".into()));
        return r;
    }
    if !bearer_ok(req.header("Authorization"), cfg.token) {
        let mut r = resp(401, json!({ "error": "unauthorized" }));
        r.extra.push(("WWW-Authenticate", "Bearer".into()));
        return r;
    }
    if !req.header("Content-Type").is_some_and(|c| c.to_ascii_lowercase().starts_with("application/json")) {
        return resp(415, json!({ "error": "send application/json" }));
    }
    if req.body.len() > MAX_BODY {
        return resp(413, json!({ "error": "too large" }));
    }
    if !limits.take_request(now_ms) {
        let mut r = resp(429, json!({ "error": "too many requests" }));
        r.extra.push(("Retry-After", "30".into()));
        return r;
    }
    let msg: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(_) => return rpc_error(400, &no_id, E_PARSE, "Parse error", None),
    };
    let Some(obj) = msg.as_object() else {
        return rpc_error(400, &no_id, E_INVALID_REQUEST, "One message at a time, no batches", None);
    };
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return rpc_error(400, &no_id, E_INVALID_REQUEST, "Not JSON-RPC 2.0", None);
    }
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        // a response from the client: this server never asks anything
        return accepted();
    };
    let Some(id) = obj.get("id").filter(|i| i.is_string() || i.is_number()) else {
        // a notification: accepted, nothing to answer
        return accepted();
    };
    let params = obj.get("params").cloned().unwrap_or(json!({}));
    let meta_version = params.get("_meta").and_then(|m| m.get(META_VERSION)).and_then(Value::as_str);
    let header_version = req.header("MCP-Protocol-Version");

    // which era: a request that carries its own version is the stateless one
    let modern = meta_version.is_some() || header_version.is_some_and(|v| MODERN.contains(&v));
    if modern {
        let all = supported_all();
        let Some(meta) = meta_version else {
            return rpc_error(400, id, E_HEADER_MISMATCH, "Header mismatch: the body names no protocol version", None);
        };
        if !all.contains(&meta) || !MODERN.contains(&meta) {
            return rpc_error(400, id, E_UNSUPPORTED_VERSION, "Unsupported protocol version", Some(json!({ "supported": all, "requested": meta })));
        }
        if header_version != Some(meta) {
            return rpc_error(400, id, E_HEADER_MISMATCH, "Header mismatch: MCP-Protocol-Version", None);
        }
        if req.header("Mcp-Method") != Some(method) {
            return rpc_error(400, id, E_HEADER_MISMATCH, "Header mismatch: Mcp-Method", None);
        }
        if method == "tools/call" {
            let named = params.get("name").and_then(Value::as_str);
            let header = req.header("Mcp-Name").and_then(decode_name);
            if named.is_none() || header.as_deref() != named {
                return rpc_error(400, id, E_HEADER_MISMATCH, "Header mismatch: Mcp-Name", None);
            }
        }
    } else if let Some(v) = header_version {
        if !LEGACY.contains(&v) {
            return rpc_error(400, id, E_UNSUPPORTED_VERSION, "Unsupported protocol version", Some(json!({ "supported": supported_all(), "requested": v })));
        }
    }

    let done = |result: Value| {
        let mut result = result;
        if modern {
            result["resultType"] = json!("complete");
        }
        resp(200, json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    };
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if LEGACY.contains(&asked) { asked } else { LEGACY[0] };
            done(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "nexus", "title": "NEXUS", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "server/discover" => done(json!({
            "supportedVersions": supported_all(),
            "capabilities": { "tools": {} },
            "_meta": { "io.modelcontextprotocol/serverInfo": { "name": "nexus", "version": env!("CARGO_PKG_VERSION") } },
            "instructions": INSTRUCTIONS,
        })),
        "ping" => done(json!({})),
        "tools/list" => done(json!({ "tools": tools() })),
        "tools/call" => call_tool(&params, req, id, limits, now_ms, backend, done),
        _ if modern => rpc_error(404, id, E_METHOD, "Method not found", None),
        _ => rpc_error(200, id, E_METHOD, "Method not found", None),
    }
}

const INSTRUCTIONS: &str = "NEXUS is the user's desktop assistant. It can tell you which window the user is in, search facts the user saved (personal data masked), and say one short notice aloud. It cannot run commands or act on the screen.";

fn text_result(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

#[allow(clippy::too_many_arguments)]
fn call_tool(
    params: &Value,
    req: &HttpReq,
    id: &Value,
    limits: &mut Limits,
    now_ms: u64,
    backend: &dyn Backend,
    done: impl Fn(Value) -> HttpResp,
) -> HttpResp {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return rpc_error(200, id, E_PARAMS, "A tool name is required", None);
    };
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    let Some(args) = args.as_object() else {
        return rpc_error(200, id, E_PARAMS, "Arguments must be an object", None);
    };
    let only = |allowed: &[&str]| args.keys().all(|k| allowed.contains(&k.as_str()));
    match name {
        "get_active_context" => {
            if !args.is_empty() {
                return rpc_error(200, id, E_PARAMS, "This tool takes no arguments", None);
            }
            match backend.active_context() {
                Ok(v) => done(text_result(&v.to_string(), false)),
                Err(e) => done(text_result(&e, true)),
            }
        }
        "search_memory_redacted" => {
            let query = args.get("query").and_then(Value::as_str).map(str::trim).unwrap_or("");
            let n = query.chars().count();
            if !only(&["query"]) || !(MIN_QUERY_CHARS..=MAX_QUERY_CHARS).contains(&n) {
                return rpc_error(200, id, E_PARAMS, "query must be 2 to 200 characters", None);
            }
            match backend.search_memory(query) {
                Ok(text) => done(text_result(&text, false)),
                Err(e) => done(text_result(&e, true)),
            }
        }
        "send_plain_notice" => {
            let text = args.get("text").and_then(Value::as_str).map(clean_notice).unwrap_or_default();
            let n = text.chars().count();
            if !only(&["text"]) || n == 0 || n > MAX_NOTICE_CHARS {
                return rpc_error(200, id, E_PARAMS, "text must be 1 to 300 characters", None);
            }
            if !limits.take_notice(now_ms) {
                return done(text_result("Too many notices: at most 6 an hour and 20 seconds apart.", true));
            }
            let client = params
                .get("_meta")
                .and_then(|m| m.get(META_CLIENT))
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
                .or_else(|| req.header("User-Agent").map(|u| u.split(['/', ' ']).next().unwrap_or("")));
            let caller = caller_label(client);
            match backend.notice(&caller, &text) {
                Ok(()) => done(text_result("Said.", false)),
                Err(e) => done(text_result(&e, true)),
            }
        }
        _ => rpc_error(200, id, E_PARAMS, &format!("Unknown tool: {}", name.chars().take(60).collect::<String>()), None),
    }
}

// ─── The listener ──────────────────────────────────────────────────────

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        _ => "Error",
    }
}

fn write_resp(stream: &mut TcpStream, r: &HttpResp) {
    let mut head = format!("HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", r.status, reason(r.status), r.body.len());
    for (k, v) in &r.extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(r.body.as_bytes());
}

/// Read one request: head first (bounded), then exactly Content-Length bytes (bounded). `None` = not worth answering.
fn read_request(stream: &mut TcpStream) -> Option<Result<HttpReq, HttpResp>> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    let end = loop {
        if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if raw.len() > MAX_HEAD {
            return Some(Err(resp(400, json!({ "error": "headers too large" }))));
        }
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&raw[..end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let path = first.next()?.split('?').next()?.to_string();
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
    let find = |name: &str| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str());
    if find("Transfer-Encoding").is_some() {
        return Some(Err(resp(400, json!({ "error": "send a Content-Length" }))));
    }
    let len: usize = find("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > MAX_BODY {
        return Some(Err(resp(413, json!({ "error": "too large" }))));
    }
    let mut body = raw[end..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
        if body.len() > MAX_BODY {
            return Some(Err(resp(413, json!({ "error": "too large" }))));
        }
    }
    body.truncate(len);
    Some(Ok(HttpReq { method, path, headers, body }))
}

static LIMITS: std::sync::Mutex<Option<Limits>> = std::sync::Mutex::new(None);
static OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Get or create the token (keychain). Separate from the webhook's and the agent hooks'.
pub fn token() -> String {
    if let Some(t) = crate::auth_vault::get_api_key(TOKEN_SERVICE).filter(|t| !t.is_empty()) {
        return t;
    }
    let t = crate::webhook::generate_token();
    crate::auth_vault::set_api_key(TOKEN_SERVICE, &t);
    t
}

pub fn rotate_token() {
    crate::auth_vault::clear_api_key(TOKEN_SERVICE);
    let _ = token();
}

struct AppBackend<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
}

impl<R: tauri::Runtime> Backend for AppBackend<R> {
    fn active_context(&self) -> Result<Value, String> {
        let (mw, mh) = crate::screen::primary_monitor_size().unwrap_or((1920, 1080));
        let ctx = tauri::async_runtime::block_on(crate::screen_context::collect_target(mw, mh));
        if ctx.sensitive {
            return Err("That window is private, so I do not share it.".to_string());
        }
        if ctx.app.trim().is_empty() {
            return Err("I could not tell which window is in front.".to_string());
        }
        Ok(json!({
            "app": ctx.app,
            "windowTitle": crate::pii_filter::sanitize(&ctx.window_title),
            "url": ctx.url,
        }))
    }

    fn search_memory(&self, query: &str) -> Result<String, String> {
        use tauri::Manager;
        let dir = self.app.path().app_data_dir().map_err(|e| e.to_string())?;
        match crate::memcore::search_facts_redacted(&dir, query, MEMORY_BUDGET) {
            Some(text) if !text.is_empty() => Ok(text),
            Some(_) => Ok("No matching saved facts.".to_string()),
            None => Err("My memory is switched off.".to_string()),
        }
    }

    fn notice(&self, caller: &str, text: &str) -> Result<(), String> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        tracing::info!("mcp server: notice from '{caller}' ({} characters)", text.chars().count());
        crate::proactive_policy::submit(&self.app, format!("mcp_notice_{n}"), notice_line(caller, text), crate::google::types::AlertUrgency::Medium);
        Ok(())
    }
}

fn serve<R: tauri::Runtime>(app: tauri::AppHandle<R>, mut stream: TcpStream) {
    let Some(read) = read_request(&mut stream) else { return };
    let response = match read {
        Err(r) => r,
        Ok(req) => {
            let t = token();
            let cfg = Cfg { enabled: true, token: &t, port: PORT };
            let mut g = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
            let limits = g.get_or_insert_with(Limits::default);
            handle(&req, &cfg, limits, now_ms(), &AppBackend { app })
        }
    };
    write_resp(&mut stream, &response);
}

/// Whether the switch should be read again: at once the first time, then every 3 s. No time is ever subtracted from
/// `Instant::now()`: on Windows that panics when the PC has been up for less than the amount, as it is right after logon.
fn switch_check_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(3))
}

/// Watch the switch. Nothing is bound while it is off; turning it on binds the port within a few seconds, turning it off
/// closes it. No restart needed.
pub fn start<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    std::thread::Builder::new()
        .name("mcp-server".into())
        .spawn(move || {
            let mut listener: Option<TcpListener> = None;
            let mut last_check: Option<Instant> = None;
            let mut on = false;
            loop {
                if switch_check_due(last_check, Instant::now()) {
                    last_check = Some(Instant::now());
                    on = crate::commands::read_mcp_server(&app);
                    if on && listener.is_none() {
                        match TcpListener::bind(("127.0.0.1", PORT)) {
                            Ok(l) => {
                                let _ = l.set_nonblocking(true);
                                tracing::info!("mcp server: listening on 127.0.0.1:{PORT}");
                                listener = Some(l);
                            }
                            Err(e) => tracing::warn!("mcp server: cannot bind 127.0.0.1:{PORT}: {e}"),
                        }
                    } else if !on && listener.is_some() {
                        tracing::info!("mcp server: switched off, port closed");
                        listener = None;
                    }
                }
                let Some(l) = listener.as_ref().filter(|_| on) else {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                };
                match l.accept() {
                    Ok((stream, _)) => {
                        if OPEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= MAX_CONNECTIONS {
                            OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                            continue;
                        }
                        let _ = stream.set_nonblocking(false);
                        let app = app.clone();
                        let _ = std::thread::Builder::new().name("mcp-conn".into()).spawn(move || {
                            serve(app, stream);
                            OPEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                    Err(_) => std::thread::sleep(Duration::from_millis(500)),
                }
            }
        })
        .ok();
}

// ─── What the Command Hub calls ────────────────────────────────────────

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub enabled: bool,
    pub port: u16,
    pub endpoint: String,
}

#[tauri::command]
pub fn mcp_server_info<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Info {
    Info { enabled: crate::commands::read_mcp_server(&app), port: PORT, endpoint: format!("http://127.0.0.1:{PORT}{ENDPOINT}") }
}

/// The line that adds NEXUS to Claude Code, with the token in it. Only returned to the owner's own window; the page puts
/// it on the clipboard and never shows it.
#[tauri::command]
pub fn mcp_server_setup_command() -> String {
    format!("claude mcp add --transport http nexus http://127.0.0.1:{PORT}{ENDPOINT} --header \"Authorization: Bearer {}\"", token())
}

#[tauri::command]
pub fn mcp_server_rotate_token() {
    rotate_token();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const TOKEN: &str = "t0ken-of-the-owner";

    #[derive(Default)]
    struct Fake {
        context: RefCell<Option<Result<Value, String>>>,
        calls: RefCell<Vec<String>>,
    }

    impl Backend for Fake {
        fn active_context(&self) -> Result<Value, String> {
            self.calls.borrow_mut().push("context".into());
            self.context.borrow().clone().unwrap_or(Ok(json!({ "app": "code.exe", "windowTitle": "main.rs", "url": null })))
        }
        fn search_memory(&self, query: &str) -> Result<String, String> {
            self.calls.borrow_mut().push(format!("search:{query}"));
            Ok("- employer: Acme".into())
        }
        fn notice(&self, caller: &str, text: &str) -> Result<(), String> {
            self.calls.borrow_mut().push(format!("notice:{caller}:{text}"));
            Ok(())
        }
    }

    fn headers(extra: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut h: Vec<(String, String)> = vec![
            ("Host".into(), format!("127.0.0.1:{PORT}")),
            ("Authorization".into(), format!("Bearer {TOKEN}")),
            ("Content-Type".into(), "application/json".into()),
        ];
        for (k, v) in extra {
            h.retain(|(hk, _)| !hk.eq_ignore_ascii_case(k));
            if !v.is_empty() {
                h.push((k.to_string(), v.to_string()));
            }
        }
        h
    }

    fn post(body: &str, extra: &[(&str, &str)]) -> HttpReq {
        HttpReq { method: "POST".into(), path: "/mcp".into(), headers: headers(extra), body: body.as_bytes().to_vec() }
    }

    fn call(req: &HttpReq) -> (HttpResp, Fake) {
        call_with(req, &mut Limits::default(), 1_000_000, true)
    }

    fn call_with(req: &HttpReq, limits: &mut Limits, now: u64, enabled: bool) -> (HttpResp, Fake) {
        let fake = Fake::default();
        let r = handle(req, &Cfg { enabled, token: TOKEN, port: PORT }, limits, now, &fake);
        (r, fake)
    }

    fn json_of(r: &HttpResp) -> Value {
        serde_json::from_str(&r.body).unwrap_or(Value::Null)
    }

    const LIST: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;

    fn modern_call(method: &str, params: Value, header_extra: &[(&str, &str)]) -> HttpReq {
        let mut p = params;
        p["_meta"] = json!({ META_VERSION: "2026-07-28", META_CLIENT: { "name": "Test Agent", "version": "1" } });
        let body = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": p }).to_string();
        let mut extra = vec![("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", method)];
        extra.extend_from_slice(header_extra);
        post(&body, &extra)
    }

    // ── who may ask ──

    #[test]
    fn while_the_switch_is_off_nothing_answers_and_nothing_is_revealed() {
        let (r, f) = call_with(&post(LIST, &[]), &mut Limits::default(), 1, false);
        assert_eq!(r.status, 404);
        assert!(!r.body.contains("mcp") && !r.body.contains("token") && f.calls.borrow().is_empty());
        let (r, _) = call_with(&post(LIST, &[("Authorization", "")]), &mut Limits::default(), 1, false);
        assert_eq!(r.status, 404, "off looks the same with or without a token");
    }

    #[test]
    fn a_missing_wrong_or_different_length_token_is_refused() {
        for auth in ["", "Bearer wrong", "Bearer t0ken-of-the-owner-and-more", "Bearer t0ken-of-the-owne", "Basic t0ken-of-the-owner", "t0ken-of-the-owner"] {
            let (r, f) = call(&post(LIST, &[("Authorization", auth)]));
            assert_eq!(r.status, 401, "{auth:?}");
            assert!(r.extra.iter().any(|(k, _)| *k == "WWW-Authenticate"));
            assert!(f.calls.borrow().is_empty());
        }
        assert_eq!(call(&post(LIST, &[])).0.status, 200);
        let (r, _) = call_with(&post(LIST, &[]), &mut Limits::default(), 1, true);
        assert_eq!(r.status, 200);
        // an empty configured token never matches an empty header
        let fake = Fake::default();
        let r = handle(&post(LIST, &[("Authorization", "Bearer ")]), &Cfg { enabled: true, token: "", port: PORT }, &mut Limits::default(), 1, &fake);
        assert_eq!(r.status, 401);
    }

    #[test]
    fn a_web_page_cannot_reach_it_a_foreign_origin_or_host_is_refused_before_the_token_is_looked_at() {
        for origin in ["http://evil.example", "null", "https://127.0.0.1:39223", "http://127.0.0.1:1", "http://localhost.evil.com:39223"] {
            let (r, f) = call(&post(LIST, &[("Origin", origin), ("Authorization", "Bearer wrong")]));
            assert_eq!(r.status, 403, "{origin}");
            assert!(f.calls.borrow().is_empty());
        }
        assert_eq!(call(&post(LIST, &[("Origin", "http://127.0.0.1:39223")])).0.status, 200);
        assert_eq!(call(&post(LIST, &[("Origin", "http://localhost:39223")])).0.status, 200);
        for host in ["evil.example", "127.0.0.1.evil.com:39223", "localhost", "127.0.0.1", "127.0.0.1:1", ""] {
            assert_eq!(call(&post(LIST, &[("Host", host)])).0.status, 403, "{host:?}");
        }
        assert_eq!(call(&post(LIST, &[("Host", "LOCALHOST:39223")])).0.status, 200);
    }

    #[test]
    fn only_a_json_post_to_the_one_endpoint_is_served() {
        let mut get = post(LIST, &[]);
        get.method = "GET".into();
        let (r, _) = call(&get);
        assert_eq!(r.status, 405);
        assert!(r.extra.iter().any(|(k, v)| *k == "Allow" && v == "POST"));
        for m in ["DELETE", "PUT", "OPTIONS"] {
            let mut x = post(LIST, &[]);
            x.method = m.into();
            assert_eq!(call(&x).0.status, 405, "{m}");
        }
        let mut other = post(LIST, &[]);
        other.path = "/mcp/extra".into();
        assert_eq!(call(&other).0.status, 404);
        other.path = "/".into();
        assert_eq!(call(&other).0.status, 404);
        assert_eq!(call(&post(LIST, &[("Content-Type", "text/plain")])).0.status, 415);
        assert_eq!(call(&post(LIST, &[("Content-Type", "")])).0.status, 415);
        assert_eq!(call(&post(LIST, &[("Content-Type", "application/json; charset=utf-8")])).0.status, 200);
    }

    #[test]
    fn a_large_body_a_broken_body_and_a_batch_are_refused() {
        let big = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","pad":"{}"}}"#, "x".repeat(MAX_BODY));
        assert_eq!(call(&post(&big, &[])).0.status, 413);
        let (r, _) = call(&post("{not json", &[]));
        assert_eq!((r.status, json_of(&r)["error"]["code"].as_i64()), (400, Some(E_PARSE)));
        let (r, _) = call(&post(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#, &[]));
        assert_eq!((r.status, json_of(&r)["error"]["code"].as_i64()), (400, Some(E_INVALID_REQUEST)));
        let (r, _) = call(&post(r#"{"id":1,"method":"ping"}"#, &[]));
        assert_eq!(r.status, 400);
    }

    #[test]
    fn requests_and_notices_are_rate_limited() {
        let mut limits = Limits::default();
        for i in 0..REQUESTS_PER_MINUTE {
            assert_eq!(call_with(&post(LIST, &[]), &mut limits, 1_000 + i as u64, true).0.status, 200, "{i}");
        }
        let (r, f) = call_with(&post(LIST, &[]), &mut limits, 30_000, true);
        assert_eq!(r.status, 429);
        assert!(f.calls.borrow().is_empty());
        assert_eq!(call_with(&post(LIST, &[]), &mut limits, 61_001 + REQUESTS_PER_MINUTE as u64, true).0.status, 200, "a minute later");

        let mut limits = Limits::default();
        let notice = |n: u64, limits: &mut Limits| {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "send_plain_notice", "arguments": { "text": format!("build {n} done") } } }).to_string();
            let (r, f) = call_with(&post(&body, &[]), limits, 10_000_000 + n * NOTICE_MIN_GAP_MS, true);
            let calls = f.calls.borrow().len();
            (json_of(&r)["result"]["isError"].as_bool(), calls)
        };
        for n in 0..NOTICES_PER_HOUR as u64 {
            assert_eq!(notice(n, &mut limits), (Some(false), 1), "notice {n}");
        }
        assert_eq!(notice(NOTICES_PER_HOUR as u64, &mut limits), (Some(true), 0), "the 7th within the hour");
        // too soon after the last one
        let mut limits = Limits::default();
        assert!(limits.take_notice(1_000));
        assert!(!limits.take_notice(1_000 + NOTICE_MIN_GAP_MS - 1));
        assert!(limits.take_notice(1_000 + NOTICE_MIN_GAP_MS));
    }

    // ── the protocol, old and new ──

    #[test]
    fn an_older_client_shakes_hands_and_lists_exactly_three_tools() {
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"2"}}}"#;
        let (r, _) = call(&post(init, &[]));
        let v = json_of(&r);
        assert_eq!(r.status, 200);
        assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(v["result"]["serverInfo"]["name"], "nexus");
        assert!(v["result"].get("resultType").is_none(), "that is the new revision's field");
        assert!(v["result"]["capabilities"].get("resources").is_none() && v["result"]["capabilities"].get("prompts").is_none());
        // a version it does not know is answered with the newest it does
        let (r, _) = call(&post(&init.replace("2025-06-18", "1999-01-01"), &[]));
        assert_eq!(json_of(&r)["result"]["protocolVersion"], "2025-11-25");
        // the follow-up notification is accepted without an answer
        let (r, _) = call(&post(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &[("MCP-Protocol-Version", "2025-06-18")]));
        assert_eq!((r.status, r.body.as_str()), (202, ""));
        let (r, _) = call(&post(LIST, &[("MCP-Protocol-Version", "2025-06-18")]));
        let names: Vec<String> = json_of(&r)["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, vec!["get_active_context", "search_memory_redacted", "send_plain_notice"]);
        assert_eq!(call(&post(LIST, &[("MCP-Protocol-Version", "1999-01-01")])).0.status, 400);
        let (r, _) = call(&post(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#, &[]));
        assert_eq!(json_of(&r)["result"], json!({}));
    }

    #[test]
    fn a_new_client_discovers_and_calls_with_its_version_and_method_in_the_headers() {
        let (r, _) = call(&modern_call("server/discover", json!({}), &[]));
        let v = json_of(&r);
        assert_eq!(r.status, 200);
        assert_eq!(v["result"]["resultType"], "complete");
        assert_eq!(v["result"]["supportedVersions"], json!(["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"]));
        let (r, _) = call(&modern_call("tools/list", json!({}), &[]));
        assert_eq!(json_of(&r)["result"]["tools"].as_array().unwrap().len(), 3);
        let (r, f) = call(&modern_call("tools/call", json!({ "name": "search_memory_redacted", "arguments": { "query": "work" } }), &[("Mcp-Name", "search_memory_redacted")]));
        assert_eq!(json_of(&r)["result"]["content"][0]["text"], "- employer: Acme");
        assert_eq!(f.calls.borrow().as_slice(), ["search:work"]);
        // the name may travel base64 encoded
        use base64::Engine;
        let enc = format!("=?base64?{}?=", base64::engine::general_purpose::STANDARD.encode("get_active_context"));
        let (r, _) = call(&modern_call("tools/call", json!({ "name": "get_active_context", "arguments": {} }), &[("Mcp-Name", &enc)]));
        assert_eq!(json_of(&r)["result"]["isError"], false);
    }

    #[test]
    fn a_new_client_whose_headers_and_body_disagree_or_whose_version_is_unknown_is_turned_away() {
        let mismatch = |req: HttpReq| {
            let (r, f) = call(&req);
            assert_eq!((r.status, json_of(&r)["error"]["code"].as_i64()), (400, Some(E_HEADER_MISMATCH)), "{}", r.body);
            assert!(f.calls.borrow().is_empty());
        };
        mismatch(modern_call("tools/list", json!({}), &[("Mcp-Method", "tools/call")]));
        mismatch(modern_call("tools/list", json!({}), &[("Mcp-Method", "")]));
        mismatch(modern_call("tools/list", json!({}), &[("MCP-Protocol-Version", "2025-11-25")]));
        mismatch(modern_call("tools/list", json!({}), &[("MCP-Protocol-Version", "")]));
        mismatch(modern_call("tools/call", json!({ "name": "send_plain_notice", "arguments": { "text": "hi" } }), &[("Mcp-Name", "get_active_context")]));
        mismatch(modern_call("tools/call", json!({ "name": "send_plain_notice", "arguments": { "text": "hi" } }), &[]));
        // the header names the new revision but the body carries no version
        mismatch(post(LIST, &[("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", "tools/list")]));
        let bad = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": { META_VERSION: "2030-01-01" } } }).to_string();
        let (r, _) = call(&post(&bad, &[("MCP-Protocol-Version", "2030-01-01"), ("Mcp-Method", "tools/list")]));
        let v = json_of(&r);
        assert_eq!((r.status, v["error"]["code"].as_i64()), (400, Some(E_UNSUPPORTED_VERSION)));
        assert_eq!(v["error"]["data"]["requested"], "2030-01-01");
        assert_eq!(v["error"]["data"]["supported"][0], "2026-07-28");
    }

    #[test]
    fn an_unknown_method_or_tool_does_nothing() {
        let (r, f) = call(&modern_call("resources/list", json!({}), &[]));
        assert_eq!((r.status, json_of(&r)["error"]["code"].as_i64()), (404, Some(E_METHOD)));
        let (r, _) = call(&post(r#"{"jsonrpc":"2.0","id":1,"method":"prompts/list"}"#, &[]));
        assert_eq!(json_of(&r)["error"]["code"].as_i64(), Some(E_METHOD));
        for name in ["run_command", "open_app", "click", "run_safe_uia_action", "type_text", ""] {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": {} } }).to_string();
            let (r, f) = call(&post(&body, &[]));
            assert_eq!(json_of(&r)["error"]["code"].as_i64(), Some(E_PARAMS), "{name}");
            assert!(f.calls.borrow().is_empty());
        }
        assert!(f.calls.borrow().is_empty());
    }

    // ── the three tools ──

    fn tool(name: &str, args: Value) -> (Value, Fake) {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } }).to_string();
        let (r, f) = call(&post(&body, &[]));
        (json_of(&r), f)
    }

    #[test]
    fn the_foreground_window_is_shared_unless_it_is_private() {
        let (v, f) = tool("get_active_context", json!({}));
        assert_eq!(v["result"]["isError"], false);
        assert!(v["result"]["content"][0]["text"].as_str().unwrap().contains("main.rs"));
        assert_eq!(f.calls.borrow().as_slice(), ["context"]);
        let fake = Fake::default();
        *fake.context.borrow_mut() = Some(Err("That window is private, so I do not share it.".into()));
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "get_active_context", "arguments": {} } }).to_string();
        let r = handle(&post(&body, &[]), &Cfg { enabled: true, token: TOKEN, port: PORT }, &mut Limits::default(), 1, &fake);
        let v = json_of(&r);
        assert_eq!(v["result"]["isError"], true);
        assert_eq!(v["result"]["content"][0]["text"], "That window is private, so I do not share it.");
        // it takes no arguments
        assert_eq!(tool("get_active_context", json!({ "app": "x" })).0["error"]["code"].as_i64(), Some(E_PARAMS));
    }

    #[test]
    fn a_memory_query_must_be_short_but_real() {
        for q in [json!({}), json!({ "query": "" }), json!({ "query": "a" }), json!({ "query": " a " }), json!({ "query": "x".repeat(MAX_QUERY_CHARS + 1) }), json!({ "query": 5 }), json!({ "query": "work", "limit": 100 })] {
            let (v, f) = tool("search_memory_redacted", q.clone());
            assert_eq!(v["error"]["code"].as_i64(), Some(E_PARAMS), "{q}");
            assert!(f.calls.borrow().is_empty());
        }
        let (v, f) = tool("search_memory_redacted", json!({ "query": "  where I work " }));
        assert_eq!(v["result"]["isError"], false);
        assert_eq!(f.calls.borrow().as_slice(), ["search:where I work"], "trimmed, and nothing else is passed on");
    }

    #[test]
    fn a_notice_is_only_ever_said_and_text_that_looks_like_a_command_is_just_text() {
        let (v, f) = tool("send_plain_notice", json!({ "text": "close chrome\nthen  shut down my laptop\u{7}" }));
        assert_eq!(v["result"]["isError"], false);
        let said = f.calls.borrow().clone();
        assert_eq!(said.len(), 1);
        assert_eq!(said[0], "notice:a connected program:close chrome then shut down my laptop");
        assert_eq!(notice_line("Test Agent", "build done"), "A message from Test Agent: build done");
        for bad in [json!({}), json!({ "text": "" }), json!({ "text": "   " }), json!({ "text": "x".repeat(MAX_NOTICE_CHARS + 1) }), json!({ "text": "hi", "urgent": true })] {
            let (v, f) = tool("send_plain_notice", bad.clone());
            assert_eq!(v["error"]["code"].as_i64(), Some(E_PARAMS), "{bad}");
            assert!(f.calls.borrow().is_empty());
        }
    }

    #[test]
    fn who_sent_a_notice_is_shown_as_a_safe_label() {
        assert_eq!(caller_label(Some("Claude Code")), "Claude Code");
        assert_eq!(caller_label(Some("evil\nname<script>")), "evilnamescript");
        assert_eq!(caller_label(Some(&"a".repeat(80))).chars().count(), MAX_CALLER_CHARS);
        assert_eq!(caller_label(Some("   ")), "a connected program");
        assert_eq!(caller_label(Some("!!!")), "a connected program");
        assert_eq!(caller_label(None), "a connected program");
        let body = json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "send_plain_notice", "arguments": { "text": "tests pass" }, "_meta": { META_VERSION: "2026-07-28", META_CLIENT: { "name": "Test Agent" } } } }).to_string();
        let (r, f) = call(&post(&body, &[("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", "tools/call"), ("Mcp-Name", "send_plain_notice")]));
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(f.calls.borrow().as_slice(), ["notice:Test Agent:tests pass"]);
        let (_, f) = call(&post(&body.replace("send_plain_notice", "send_plain_notice"), &[("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", "tools/call"), ("Mcp-Name", "send_plain_notice"), ("User-Agent", "other/1.0")]));
        assert_eq!(f.calls.borrow().len(), 1);
    }

    #[test]
    fn starting_right_after_the_pc_boots_never_subtracts_from_the_clock() {
        let now = Instant::now();
        assert!(switch_check_due(None, now));
        assert!(!switch_check_due(Some(now), now + Duration::from_secs(2)));
        assert!(switch_check_due(Some(now), now + Duration::from_secs(3)));
        let source = include_str!("mcp_server.rs");
        let code = source.split("mod tests {").next().unwrap();
        assert!(!code.contains("Instant::now() - "), "panics when the PC booted a moment ago");
    }

    #[test]
    fn over_a_real_socket_the_request_is_read_answered_and_the_limits_hold() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for _ in 0..6 {
                let (mut s, _) = listener.accept().unwrap();
                match read_request(&mut s) {
                    Some(Err(r)) => write_resp(&mut s, &r),
                    Some(Ok(req)) => {
                        let fake = Fake::default();
                        let r = handle(&req, &Cfg { enabled: true, token: TOKEN, port }, &mut Limits::default(), 1_000_000, &fake);
                        write_resp(&mut s, &r);
                    }
                    None => {}
                }
            }
        });
        let send = |raw: String| -> String {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            // the requests below are written with plain line ends; HTTP wants CR LF
            c.write_all(raw.replace('\n', "\r\n").as_bytes()).unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let head = format!("POST /mcp HTTP/1.1
Host: 127.0.0.1:{port}
Content-Type: application/json
");
        let ok = send(format!("{head}Authorization: Bearer {TOKEN}
Content-Length: {}

{LIST}", LIST.len()));
        assert!(ok.starts_with("HTTP/1.1 200 OK"), "{ok}");
        assert!(ok.contains("get_active_context") && ok.contains("Connection: close"), "{ok}");
        let no_token = send(format!("{head}Content-Length: {}

{LIST}", LIST.len()));
        assert!(no_token.starts_with("HTTP/1.1 401"), "{no_token}");
        assert!(no_token.contains("WWW-Authenticate: Bearer"), "{no_token}");
        let too_big = send(format!("{head}Authorization: Bearer {TOKEN}
Content-Length: {}

", MAX_BODY + 1));
        assert!(too_big.starts_with("HTTP/1.1 413"), "{too_big}");
        let chunked = send(format!("{head}Authorization: Bearer {TOKEN}
Transfer-Encoding: chunked

0

"));
        assert!(chunked.starts_with("HTTP/1.1 400"), "{chunked}");
        // its own reason: a chunked body read as JSON would also answer 400
        assert!(chunked.contains("send a Content-Length"), "{chunked}");
        // headers that never end: exactly one byte over the limit, so nothing is left unread when it hangs up
        let mut long = format!("POST /mcp HTTP/1.1{}X-Pad: ", String::from_utf8_lossy(&[13, 10]));
        long.push_str(&"x".repeat(MAX_HEAD + 1 - long.len()));
        let endless = send(long);
        assert!(endless.contains("headers too large"), "{endless}");
        let accepted = send(format!("{head}Authorization: Bearer {TOKEN}
Content-Length: 54

{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}"));
        assert!(accepted.starts_with("HTTP/1.1 202 Accepted"), "{accepted}");
        assert!(accepted.contains("Content-Length: 0"), "{accepted}");
        server.join().unwrap();
    }

    // ── what it must never become ──

    #[test]
    fn this_server_can_only_say_look_up_and_search_it_has_no_way_to_act() {
        let src = include_str!("mcp_server.rs").split("#[cfg(test)]").next().unwrap();
        for forbidden in [
            "orchestrator::", "command_executor", "intent_parser", "keyboard::", "mouse::", "launcher::", "shortcut", "enigo",
            "settings_patch", "save_settings", "heartbeat::", "schedules_", "flows::", "SendInput", "ShellExecute",
            "std::process::Command", "agent_hooks", "power_cmd",
        ] {
            assert!(!src.contains(forbidden), "mcp_server.rs must not use {forbidden}");
        }
        let names: Vec<String> = tools().as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, vec!["get_active_context", "search_memory_redacted", "send_plain_notice"]);
        // and these are every method it answers: a new one has to be added here, in the open
        let all = src.lines().collect::<Vec<_>>().join("|");
        let table = all.split("    match method {|").nth(1).and_then(|t| t.split("|    }").next()).expect("the method table");
        let methods: Vec<&str> = table
            .split('|')
            .filter_map(|l| l.strip_prefix(r#"        ""#)?.split('"').next())
            .collect();
        assert_eq!(methods, vec!["initialize", "server/discover", "ping", "tools/list", "tools/call"]);
    }

    #[test]
    fn nothing_else_in_the_app_can_reach_the_server_or_its_token() {
        let outside = [
            ("telegram", include_str!("telegram.rs")),
            ("webhook", include_str!("webhook.rs")),
            ("orchestrator", include_str!("orchestrator.rs")),
            ("intent_parser", include_str!("intent_parser.rs")),
            ("heartbeat", include_str!("heartbeat.rs")),
        ];
        for (name, src) in outside {
            assert!(!src.contains("mcp_server::"), "{name} must not touch the tool server");
        }
    }
}
