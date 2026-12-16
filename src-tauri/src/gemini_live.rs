//! Gemini Live conversation mode (docs/features/212, Part B; plan 195 phase C6, brought forward by the owner).
//!
//! Speech in, speech out over ONE websocket to Google's Live API. It is optional (`voiceMode = "live"`, default
//! "classic"), never active in privacy mode (`localSttOnly`) or without a Gemini key, and never the only path:
//! any failure hangs up, says one line through the normal voice and leaves the classic pipeline in charge.
//!
//! Layout:
//!  * pure protocol: message builders, server-message parser, error mapping, hang-up rules, `[LIVE]` stats;
//!  * `run_session`: the socket task (setup, send/receive, reconnect with the resumption handle, retry cap) over an
//!    injectable [`Connector`], so tests drive it with channels and no network;
//!  * the call controller (`open_or_toggle`, `run_call`): mic tap in, `live_player` out, orb states, tools;
//!  * the tool bridge: `run_nexus_command` hands the words to `orchestrator::process_transcript`, so every parser,
//!    gate and confirmation applies, and the result text goes back to Gemini instead of being spoken twice.
//!
//! The API key travels only in the websocket URL; it is never logged and error text is scrubbed of it.

use base64::Engine;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

// ─── Constants (the owner must confirm the model id in AI Studio: Live models are previews and change) ───

/// API version of the websocket path. Google also serves a `v1alpha` variant; keep it in one place.
pub const API_VERSION: &str = "v1beta";
/// Google's recommended Live model as of 2026-12-03 (AI Studio docs, live-api page); `liveModel` overrides it.
pub const DEFAULT_MODEL: &str = "gemini-4-live";
pub const DEFAULT_VOICE: &str = "Charon";
pub const MIC_MIME: &str = "audio/pcm;rate=16000";
/// No speech in either direction for this long hangs the call up.
pub const IDLE_HANGUP_MS: u64 = 60_000;
/// Longest wait for `setupComplete` after the setup message.
pub const SETUP_TIMEOUT_MS: u64 = 10_000;
/// A connection that lived this long counts as healthy: the retry counter starts again.
pub const STABLE_MS: u64 = 10_000;
pub const MAX_TRIES: u32 = 3;
/// Longest wait for NEXUS to answer a `run_nexus_command` before Gemini is told it is still working.
pub const TOOL_WAIT: Duration = Duration::from_secs(40);
pub const FALLBACK_LINE: &str = "Live mode isn't available right now, sir; using the normal voice.";

pub const SYSTEM_INSTRUCTION: &str = "You are NEXUS, a calm, dry-witted butler-style assistant living on the user's \
Windows desktop. Address the user as \"sir\". Speak in short, natural spoken sentences: no markdown, no lists, no \
emoji. When the user wants anything done on the computer (open or close apps, files, messages, settings, media, \
reminders, searches, anything with an effect) call run_nexus_command with their request in their own words, then \
tell them the result in one short sentence. Never claim something was done unless the tool says so. If the tool says \
NEXUS is asking the user to confirm on screen, tell the user to confirm there. For any question about what is on \
the screen, call look_at_screen first, then describe what you see briefly. Answer simple questions yourself. When \
the user says goodbye, say a very short goodbye.";

pub fn endpoint(key: &str) -> String {
    format!(
        "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.{API_VERSION}.GenerativeService.BidiGenerateContent?key={key}"
    )
}

/// Remove the key from any text that is about to be logged or shown.
pub fn redact(text: &str, key: &str) -> String {
    if key.is_empty() {
        return text.to_string();
    }
    text.replace(key, "***")
}

// ─── Settings (pure) ───────────────────────────────────────────────────

/// `voiceMode` from settings.json: anything but "live" is classic.
pub fn voice_mode_from_json(json: &Value) -> &'static str {
    match json.get("voiceMode").or_else(|| json.get("voice_mode")).and_then(|v| v.as_str()) {
        Some("live") => "live",
        _ => "classic",
    }
}

pub fn string_setting(json: &Value, camel: &str, snake: &str, default: &str) -> String {
    json.get(camel)
        .or_else(|| json.get(snake))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string()
}

/// Why Live may not run right now, or `None` when it may. Pure.
pub fn unavailable_reason(mode: &str, local_only: bool, has_key: bool, latched: bool, in_meeting: bool) -> Option<&'static str> {
    if mode != "live" {
        return Some("voiceMode is classic");
    }
    if local_only {
        return Some("privacy mode (localSttOnly) is on");
    }
    if !has_key {
        return Some("no Gemini key");
    }
    if latched {
        return Some("Live failed earlier this session");
    }
    if in_meeting {
        return Some("meeting mode mutes speech");
    }
    None
}

// ─── Wire messages ─────────────────────────────────────────────────────

pub fn tool_declarations() -> Value {
    json!([{ "functionDeclarations": [
        {
            "name": "run_nexus_command",
            "description": "Run a request through NEXUS, the desktop command centre: open or close apps, media, files, \
messages, reminders, settings, web searches, anything with an effect. Pass the user's request as they said it. Returns \
the result text, or says NEXUS is asking the user to confirm on screen.",
            "behavior": "NON_BLOCKING",
            "parameters": { "type": "OBJECT", "properties": {
                "text": { "type": "STRING", "description": "The user's request, in their own words." }
            }, "required": ["text"] }
        },
        {
            "name": "look_at_screen",
            "description": "Take a screenshot of the window the user is looking at and add it to the conversation, \
so you can answer questions about what is on screen.",
            "parameters": { "type": "OBJECT", "properties": {
                "question": { "type": "STRING", "description": "What the user wants to know about the screen." }
            } }
        }
    ]}])
}

pub fn build_setup(model: &str, voice: &str, system: &str, resume: Option<&str>) -> String {
    let model = if model.starts_with("models/") { model.to_string() } else { format!("models/{model}") };
    let mut resumption = json!({});
    if let Some(h) = resume.filter(|h| !h.is_empty()) {
        resumption["handle"] = json!(h);
    }
    json!({ "setup": {
        "model": model,
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": voice } } }
        },
        "systemInstruction": { "parts": [{ "text": system }] },
        "tools": tool_declarations(),
        "inputAudioTranscription": {},
        "outputAudioTranscription": {},
        "contextWindowCompression": { "slidingWindow": {} },
        "sessionResumption": resumption,
        "realtimeInputConfig": { "automaticActivityDetection": { "disabled": false } }
    }})
    .to_string()
}

pub fn pcm_to_bytes(pcm: &[i16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pcm.len() * 2);
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn bytes_to_pcm(bytes: &[u8]) -> Vec<i16> {
    bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}

pub fn build_audio(pcm: &[i16]) -> String {
    let data = base64::engine::general_purpose::STANDARD.encode(pcm_to_bytes(pcm));
    json!({ "realtimeInput": { "audio": { "data": data, "mimeType": MIC_MIME } } }).to_string()
}

/// A screenshot and a note as one complete user turn. Measured against `gemini-4-live` 2026-12-04: a lone
/// `realtimeInput.video` frame (any size) ends an empty turn and the question after it is never answered, so a still
/// image must go in as `clientContent`.
pub fn build_image_turn(b64_jpeg: &str, note: &str) -> String {
    json!({ "clientContent": {
        "turns": [{ "role": "user", "parts": [
            { "inlineData": { "mimeType": "image/jpeg", "data": b64_jpeg } },
            { "text": note }
        ]}],
        "turnComplete": true
    }})
    .to_string()
}

/// What goes with the screenshot: the user's question when Gemini passed one. Pure.
pub fn screenshot_note(question: Option<&str>) -> String {
    match question.map(str::trim).filter(|q| !q.is_empty()) {
        Some(q) => format!("Here is the screenshot of my screen. {q}"),
        None => "Here is the screenshot of my screen. Answer my question about it.".to_string(),
    }
}

/// `scheduling` is only meaningful for NON_BLOCKING functions ("WHEN_IDLE" speaks the answer after the current output).
pub fn build_tool_response(id: &str, name: &str, result: &str, scheduling: Option<&str>) -> String {
    let mut response = json!({ "result": result });
    if let Some(s) = scheduling {
        response["scheduling"] = json!(s);
    }
    json!({ "toolResponse": { "functionResponses": [{ "id": id, "name": name, "response": response }] } }).to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    Key,
    Quota,
    Network,
    Dropped,
}

impl EndReason {
    pub fn as_str(self) -> &'static str {
        match self {
            EndReason::Key => "key",
            EndReason::Quota => "quota",
            EndReason::Network => "network",
            EndReason::Dropped => "dropped",
        }
    }
    /// A retry cannot fix these.
    pub fn is_fatal(self) -> bool {
        matches!(self, EndReason::Key | EndReason::Quota)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    SetupComplete,
    Audio { pcm: Vec<i16>, rate: u32 },
    InputText(String),
    OutputText(String),
    Interrupted,
    TurnComplete,
    ToolCall(Vec<FunctionCall>),
    ToolCancel(Vec<String>),
    GoAway,
    Resumption(String),
    /// The session gave up (retries used up, or a fatal reason).
    Failed(EndReason),
    /// The caller closed the session.
    Closed,
}

/// `audio/pcm;rate=24000` -> 24000. Anything unparsable is the documented output rate.
pub fn rate_from_mime(mime: &str) -> u32 {
    mime.split(';')
        .filter_map(|p| p.trim().strip_prefix("rate="))
        .find_map(|r| r.trim().parse::<u32>().ok())
        .filter(|r| (8_000..=96_000).contains(r))
        .unwrap_or(24_000)
}

/// One server message -> zero or more events (audio first, then text, then turn flow).
pub fn parse_server_message(text: &str) -> Vec<LiveEvent> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let mut out = Vec::new();
    if v.get("setupComplete").is_some() {
        out.push(LiveEvent::SetupComplete);
    }
    if let Some(sc) = v.get("serverContent") {
        if let Some(parts) = sc.pointer("/modelTurn/parts").and_then(|p| p.as_array()) {
            for part in parts {
                let Some(inline) = part.get("inlineData") else { continue };
                let mime = inline.get("mimeType").and_then(|m| m.as_str()).unwrap_or("");
                if !mime.starts_with("audio/pcm") {
                    continue;
                }
                let Some(data) = inline.get("data").and_then(|d| d.as_str()) else { continue };
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else { continue };
                let pcm = bytes_to_pcm(&bytes);
                if !pcm.is_empty() {
                    out.push(LiveEvent::Audio { pcm, rate: rate_from_mime(mime) });
                }
            }
        }
        if let Some(t) = sc.pointer("/inputTranscription/text").and_then(|t| t.as_str()) {
            out.push(LiveEvent::InputText(t.to_string()));
        }
        if let Some(t) = sc.pointer("/outputTranscription/text").and_then(|t| t.as_str()) {
            out.push(LiveEvent::OutputText(t.to_string()));
        }
        if sc.get("interrupted").and_then(|i| i.as_bool()) == Some(true) {
            out.push(LiveEvent::Interrupted);
        }
        if sc.get("turnComplete").and_then(|i| i.as_bool()) == Some(true) {
            out.push(LiveEvent::TurnComplete);
        }
    }
    if let Some(calls) = v.pointer("/toolCall/functionCalls").and_then(|c| c.as_array()) {
        let calls: Vec<FunctionCall> = calls
            .iter()
            .filter_map(|c| {
                Some(FunctionCall {
                    id: c.get("id")?.as_str()?.to_string(),
                    name: c.get("name")?.as_str()?.to_string(),
                    args: c.get("args").cloned().unwrap_or(Value::Null),
                })
            })
            .collect();
        if !calls.is_empty() {
            out.push(LiveEvent::ToolCall(calls));
        }
    }
    if let Some(ids) = v.pointer("/toolCallCancellation/ids").and_then(|c| c.as_array()) {
        let ids: Vec<String> = ids.iter().filter_map(|i| i.as_str().map(str::to_string)).collect();
        if !ids.is_empty() {
            out.push(LiveEvent::ToolCancel(ids));
        }
    }
    if v.get("goAway").is_some() {
        out.push(LiveEvent::GoAway);
    }
    if let Some(u) = v.get("sessionResumptionUpdate") {
        let resumable = u.get("resumable").and_then(|r| r.as_bool()).unwrap_or(true);
        if let Some(h) = u.get("newHandle").and_then(|h| h.as_str()).filter(|h| !h.is_empty() && resumable) {
            out.push(LiveEvent::Resumption(h.to_string()));
        }
    }
    out
}

// ─── Error mapping ─────────────────────────────────────────────────────

/// Close code + reason text -> why the session ended.
pub fn classify_close(code: Option<u16>, reason: &str) -> EndReason {
    let r = reason.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| r.contains(n));
    if has(&["api key", "api_key", "permission", "unauthenticated", "forbidden", "401", "403"]) {
        EndReason::Key
    } else if has(&["quota", "exhausted", "429", "rate limit", "rate_limit"]) {
        EndReason::Quota
    } else if has(&["unavailable", "network", "dns", "timed out", "timeout", "unreachable"]) || code == Some(1015) {
        EndReason::Network
    } else {
        EndReason::Dropped
    }
}

/// An HTTP status seen while opening the socket, or a connection error text.
pub fn classify_connect(status: Option<u16>, text: &str) -> EndReason {
    match status {
        Some(400) | Some(401) | Some(403) => EndReason::Key,
        Some(429) => EndReason::Quota,
        Some(_) => EndReason::Network,
        None => match classify_close(None, text) {
            EndReason::Dropped => EndReason::Network,
            other => other,
        },
    }
}

// ─── Hang-up rules (pure) ──────────────────────────────────────────────

/// The user asked to end the conversation (checked on the input transcription of the turn so far).
pub fn is_goodbye(text: &str) -> bool {
    let norm: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect();
    let words: Vec<&str> = norm.split_whitespace().collect();
    let joined = words.join(" ");
    const PHRASES: &[&str] = &[
        "goodbye",
        "good bye",
        "bye bye",
        "stop conversation",
        "stop the conversation",
        "end conversation",
        "end the conversation",
        "end the call",
        "hang up",
    ];
    // Only a closing phrase hangs up: it must end the turn, followed by nothing or by filler words only ("goodbye
    // NEXUS", "stop conversation now"). "How do I say goodbye in French" or "hang up the laundry reminder" must not
    // end the call.
    const TRAILING_OK: &[&str] = &["nexus", "now", "please", "sir", "then", "thanks", "thank", "you", "for", "today", "mate"];
    let padded = format!(" {joined} ");
    PHRASES.iter().any(|p| {
        let needle = format!(" {p} ");
        padded.match_indices(&needle).any(|(i, _)| {
            let rest = &padded[i + needle.len()..];
            let tail: Vec<&str> = rest.split_whitespace().collect();
            tail.len() <= 3 && tail.iter().all(|w| TRAILING_OK.contains(w))
        })
    })
}

/// 60 s with nothing said in either direction, nothing playing and no tool running.
pub fn idle_expired(now_ms: u64, last_activity_ms: u64, busy: bool) -> bool {
    !busy && now_ms.saturating_sub(last_activity_ms) >= IDLE_HANGUP_MS
}

pub fn median(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_unstable();
    Some(v[v.len() / 2])
}

/// Per-call numbers for the single `[LIVE]` log line. No transcripts, no keys.
#[derive(Debug, Default, Clone)]
pub struct CallStats {
    pub setup_ms: Option<u64>,
    pub turns: u32,
    pub first_audio_ms: Vec<u64>,
    pub cut_ins: u32,
    pub tool_calls: u32,
    pub end_reason: &'static str,
}

impl CallStats {
    pub fn line(&self) -> String {
        format!(
            "[LIVE] setup_ms={} turns={} first_audio_ms_median={} cut_ins={} tool_calls={} end={}",
            self.setup_ms.map_or("-".into(), |v| v.to_string()),
            self.turns,
            median(&self.first_audio_ms).map_or("-".into(), |v| v.to_string()),
            self.cut_ins,
            self.tool_calls,
            self.end_reason
        )
    }
}

// ─── The socket session ────────────────────────────────────────────────

/// What the caller can ask the session to send.
#[derive(Debug)]
pub enum Outgoing {
    Audio(Vec<i16>),
    /// A base64 JPEG and a note, sent as one clientContent user turn (see `build_image_turn`).
    Image { b64: String, note: String },
    /// An already built message (tool responses).
    Raw(String),
    Close,
}

#[derive(Debug)]
pub enum Inbound {
    Text(String),
    Closed(Option<u16>, String),
}

/// One open socket as two channels: tests plug in a fake, `connect_real` plugs in tokio-tungstenite.
pub struct Transport {
    pub tx: UnboundedSender<String>,
    pub rx: UnboundedReceiver<Inbound>,
}

pub type Connector =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Transport, EndReason>> + Send>> + Send + Sync>;

#[derive(Clone)]
pub struct SessionParams {
    pub model: String,
    pub voice: String,
    pub system: String,
    pub max_tries: u32,
    pub backoff_ms: u64,
    pub setup_timeout_ms: u64,
    pub stable_ms: u64,
}

impl SessionParams {
    pub fn new(model: String, voice: String, system: String) -> Self {
        Self {
            model,
            voice,
            system,
            max_tries: MAX_TRIES,
            backoff_ms: 400,
            setup_timeout_ms: SETUP_TIMEOUT_MS,
            stable_ms: STABLE_MS,
        }
    }
}

/// Connects, sets up, pumps messages, reconnects with the last resumption handle on goAway or a dropped socket, and
/// ends with `Failed(reason)` (fatal reason, or `max_tries` failed attempts in a row) or `Closed`.
pub async fn run_session(
    connect: Connector,
    p: SessionParams,
    mut out_rx: UnboundedReceiver<Outgoing>,
    evt_tx: UnboundedSender<LiveEvent>,
) {
    let mut handle: Option<String> = None;
    // A new call has seen nothing yet: its first look always uploads.
    LIVE_FRAMES.lock().reset();
    let mut failures = 0u32;
    let mut last = EndReason::Dropped;
    loop {
        if failures >= p.max_tries {
            let _ = evt_tx.send(LiveEvent::Failed(last));
            return;
        }
        if failures > 0 {
            tokio::time::sleep(Duration::from_millis(p.backoff_ms * failures as u64)).await;
        }
        let mut tr = match connect().await {
            Ok(t) => t,
            Err(r) => {
                last = r;
                if r.is_fatal() {
                    let _ = evt_tx.send(LiveEvent::Failed(r));
                    return;
                }
                failures += 1;
                continue;
            }
        };
        if tr.tx.send(build_setup(&p.model, &p.voice, &p.system, handle.as_deref())).is_err() {
            last = EndReason::Dropped;
            failures += 1;
            continue;
        }
        // wait for setupComplete
        let setup = tokio::time::timeout(Duration::from_millis(p.setup_timeout_ms), async {
            loop {
                match tr.rx.recv().await {
                    Some(Inbound::Text(t)) => {
                        if parse_server_message(&t).contains(&LiveEvent::SetupComplete) {
                            return Ok(());
                        }
                    }
                    Some(Inbound::Closed(code, reason)) => return Err(classify_close(code, &reason)),
                    None => return Err(EndReason::Dropped),
                }
            }
        })
        .await
        .unwrap_or(Err(EndReason::Network));
        if let Err(r) = setup {
            last = r;
            if r.is_fatal() {
                let _ = evt_tx.send(LiveEvent::Failed(r));
                return;
            }
            failures += 1;
            continue;
        }
        let _ = evt_tx.send(LiveEvent::SetupComplete);
        // audio queued while reconnecting is stale
        while out_rx.try_recv().is_ok() {}
        let lived = Instant::now();
        let mut graceful = false;
        let ended: Option<EndReason> = loop {
            tokio::select! {
                m = out_rx.recv() => match m {
                    None | Some(Outgoing::Close) => {
                        let _ = evt_tx.send(LiveEvent::Closed);
                        return;
                    }
                    Some(Outgoing::Audio(pcm)) => { let _ = tr.tx.send(build_audio(&pcm)); }
                    Some(Outgoing::Image { b64, note }) => { let _ = tr.tx.send(build_image_turn(&b64, &note)); }
                    Some(Outgoing::Raw(s)) => { let _ = tr.tx.send(s); }
                },
                i = tr.rx.recv() => match i {
                    None => break Some(EndReason::Dropped),
                    Some(Inbound::Closed(code, reason)) => break Some(classify_close(code, &reason)),
                    Some(Inbound::Text(t)) => {
                        let mut go_away = false;
                        for ev in parse_server_message(&t) {
                            match &ev {
                                LiveEvent::Resumption(h) => handle = Some(h.clone()),
                                LiveEvent::GoAway => go_away = true,
                                _ => {}
                            }
                            let _ = evt_tx.send(ev);
                        }
                        if go_away {
                            graceful = true;
                            break None;
                        }
                    }
                },
            }
        };
        if let Some(r) = ended {
            last = r;
            if r.is_fatal() {
                let _ = evt_tx.send(LiveEvent::Failed(r));
                return;
            }
        }
        if lived.elapsed() >= Duration::from_millis(p.stable_ms) {
            failures = 0;
        }
        if !graceful {
            failures += 1;
        }
    }
}

/// The real socket. Frames are JSON text or binary; the key never appears in the errors returned.
pub fn real_connector(key: String) -> Connector {
    Arc::new(move || {
        let key = key.clone();
        Box::pin(async move {
            use futures_util::{SinkExt, StreamExt};
            use tokio_tungstenite::tungstenite::{self, Message};
            let url = endpoint(&key);
            let conn = match tokio::time::timeout(Duration::from_secs(8), tokio_tungstenite::connect_async(url)).await {
                Ok(Ok((ws, _))) => ws,
                Ok(Err(e)) => {
                    let (status, text) = match &e {
                        tungstenite::Error::Http(resp) => (Some(resp.status().as_u16()), String::new()),
                        other => (None, redact(&other.to_string(), &key)),
                    };
                    let r = classify_connect(status, &text);
                    tracing::warn!("gemini_live: connect failed ({}, status {:?})", r.as_str(), status);
                    return Err(r);
                }
                Err(_) => return Err(EndReason::Network),
            };
            let (mut sink, mut stream) = conn.split();
            let (tx, mut wrx) = unbounded_channel::<String>();
            let (itx, rx) = unbounded_channel::<Inbound>();
            tokio::spawn(async move {
                while let Some(s) = wrx.recv().await {
                    if sink.send(Message::text(s)).await.is_err() {
                        break;
                    }
                }
                let _ = sink.close().await;
            });
            tokio::spawn(async move {
                loop {
                    match stream.next().await {
                        Some(Ok(Message::Text(t))) => {
                            let _ = itx.send(Inbound::Text(t.to_string()));
                        }
                        Some(Ok(Message::Binary(b))) => {
                            if let Ok(s) = String::from_utf8(b.to_vec()) {
                                let _ = itx.send(Inbound::Text(s));
                            }
                        }
                        Some(Ok(Message::Close(frame))) => {
                            let (code, reason) = frame
                                .map(|f| (Some(u16::from(f.code)), f.reason.to_string()))
                                .unwrap_or((None, String::new()));
                            let _ = itx.send(Inbound::Closed(code, reason));
                            return;
                        }
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => {
                            let _ = itx.send(Inbound::Closed(None, String::new()));
                            return;
                        }
                    }
                }
            });
            Ok(Transport { tx, rx })
        })
    })
}

// ─── Mic tap ───────────────────────────────────────────────────────────

static TAP_ON: AtomicBool = AtomicBool::new(false);
static TAP: Mutex<Option<UnboundedSender<Vec<i16>>>> = Mutex::new(None);

/// One relaxed atomic read: the microphone loop calls this for every 80 ms chunk.
#[inline]
pub fn tap_active() -> bool {
    TAP_ON.load(Ordering::Relaxed)
}

fn set_tap(tx: Option<UnboundedSender<Vec<i16>>>) {
    TAP_ON.store(tx.is_some(), Ordering::SeqCst);
    *TAP.lock() = tx;
}

/// Post-AEC 16 kHz mono chunk -> the call. False when there is no call (the caller then runs the normal path).
pub fn tap_chunk(samples: &[f32]) -> bool {
    if !tap_active() {
        return false;
    }
    let pcm = crate::stt_stream::to_i16(samples);
    match TAP.lock().as_ref() {
        Some(tx) => tx.send(pcm).is_ok(),
        None => false,
    }
}

pub fn rms_i16(pcm: &[i16]) -> f32 {
    if pcm.is_empty() {
        return 0.0;
    }
    let sum: f64 = pcm.iter().map(|s| (*s as f64 / 32768.0).powi(2)).sum();
    (sum / pcm.len() as f64).sqrt() as f32
}

// ─── Tool bridge: Live -> process_transcript, result text back ─────────

#[derive(Debug, Clone, PartialEq)]
pub enum BridgeMsg {
    Result(String),
    /// A confirmation or a clarification question is on screen.
    Confirm(String),
    Error(String),
    Done,
}

struct Bridge {
    tx: UnboundedSender<BridgeMsg>,
    live_id: Option<String>,
}

static BRIDGE: Mutex<Option<Bridge>> = Mutex::new(None);

/// True while a `run_nexus_command` is in flight: Rust-side speech paths stay quiet and the frontend skips speak().
pub fn bridge_active() -> bool {
    BRIDGE.lock().is_some()
}

/// The orchestrator installed a request: while the bridge is armed it belongs to Live.
pub fn bridge_note_request(id: &str) {
    if let Some(b) = BRIDGE.lock().as_mut() {
        b.live_id = Some(id.to_string());
    }
}

/// Called with every orchestrator event payload before it is emitted: events of the live request get
/// `"source":"live"` (the frontend then speaks nothing) and are forwarded to the waiting tool.
pub fn bridge_observe(payload: &mut Value) {
    let guard = BRIDGE.lock();
    let Some(b) = guard.as_ref() else { return };
    let Some(live) = b.live_id.as_deref() else { return };
    if payload.get("request_id").and_then(|v| v.as_str()) != Some(live) {
        return;
    }
    let text = |k: &str| payload.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let msg = match payload.get("type").and_then(|v| v.as_str()) {
        Some("result") => Some(BridgeMsg::Result(text("text"))),
        Some("confirm") => Some(BridgeMsg::Confirm(text("prompt"))),
        Some("clarify") => Some(BridgeMsg::Confirm(text("prompt"))),
        Some("error") => Some(BridgeMsg::Error(text("message"))),
        Some("done") => Some(BridgeMsg::Done),
        _ => None,
    };
    if let Some(o) = payload.as_object_mut() {
        o.insert("source".into(), json!("live"));
    }
    if let Some(m) = msg {
        let _ = b.tx.send(m);
    }
}

struct BridgeGuard;
impl Drop for BridgeGuard {
    fn drop(&mut self) {
        *BRIDGE.lock() = None;
    }
}

/// What Gemini is told for a bridge message. Confirmations never read as success.
pub fn tool_answer(msg: &BridgeMsg) -> String {
    match msg {
        BridgeMsg::Result(t) if t.trim().is_empty() => "Done.".into(),
        BridgeMsg::Result(t) => t.clone(),
        BridgeMsg::Confirm(_) => "NEXUS is asking the user to confirm on screen".into(),
        BridgeMsg::Error(m) => format!("NEXUS could not do that: {m}"),
        BridgeMsg::Done => "Done.".into(),
    }
}

/// Run the words through the normal pipeline (every parser, gate and confirmation) and report back.
pub async fn run_nexus_command<R: Runtime>(app: AppHandle<R>, text: String) -> String {
    if text.trim().is_empty() {
        return "No request text was given.".into();
    }
    let (tx, mut rx) = unbounded_channel::<BridgeMsg>();
    {
        let mut g = BRIDGE.lock();
        if g.is_some() {
            return "NEXUS is still busy with the previous request.".into();
        }
        *g = Some(Bridge { tx, live_id: None });
    }
    let _guard = BridgeGuard;
    let processed = crate::orchestrator::process_transcript(app.clone(), text, None, None).await;
    let live_id = BRIDGE.lock().as_ref().and_then(|b| b.live_id.clone());
    let answer = match processed {
        Err(e) => BridgeMsg::Error(e),
        Ok(_) => match tokio::time::timeout(TOOL_WAIT, rx.recv()).await {
            Ok(Some(m)) => m,
            _ => BridgeMsg::Result("NEXUS is still working on it; no result yet.".into()),
        },
    };
    // a finished (not a waiting-for-confirmation) request must not stay "busy"
    if !matches!(answer, BridgeMsg::Confirm(_)) {
        if let Some(id) = live_id {
            let _ = crate::orchestrator::orchestrator_done(app, id).await;
        }
    }
    tool_answer(&answer)
}

// ─── Call controller ───────────────────────────────────────────────────

struct CallHandle {
    hangup: UnboundedSender<&'static str>,
}

static CALL: Mutex<Option<CallHandle>> = Mutex::new(None);
/// B7: a failed Live attempt keeps the normal pipeline until the user changes the setting.
static LATCHED: AtomicBool = AtomicBool::new(false);
static CALL_GEN: AtomicU64 = AtomicU64::new(0);

pub fn call_active() -> bool {
    CALL.lock().is_some()
}

pub fn hang_up(reason: &'static str) {
    if let Some(c) = CALL.lock().as_ref() {
        let _ = c.hangup.send(reason);
    }
}

/// Settings were saved: the user toggled or changed something, so Live may be tried again.
pub fn reset_fallback() {
    LATCHED.store(false, Ordering::SeqCst);
}

pub fn fallback_latched() -> bool {
    LATCHED.load(Ordering::SeqCst)
}

/// Wake fire or call key. With a call open it hangs up; with `voiceMode = live` (and Live allowed) it opens one.
/// Returns true when Live handled the press, false when the classic pipeline should.
pub fn open_or_toggle<R: Runtime>(app: &AppHandle<R>, source: &str) -> bool {
    if call_active() {
        hang_up("hotkey");
        return true;
    }
    let mode = crate::commands::read_voice_mode(app);
    if mode != "live" {
        return false;
    }
    let in_meeting = app
        .try_state::<Arc<crate::meeting_detect::MeetingState>>()
        .map(|m| m.should_suppress_tts())
        .unwrap_or(false);
    let key = crate::commands::read_api_key(app, "gemini");
    let local_only = crate::commands::read_local_stt_only(app);
    if let Some(why) = unavailable_reason(&mode, local_only, !key.is_empty(), fallback_latched(), in_meeting) {
        tracing::info!("[LIVE] not opening ({why}); classic pipeline");
        return false;
    }
    let model = crate::commands::read_live_model(app);
    let voice = crate::commands::read_live_voice(app);
    let (hang_tx, hang_rx) = unbounded_channel::<&'static str>();
    let (mic_tx, mic_rx) = unbounded_channel::<Vec<i16>>();
    {
        let mut g = CALL.lock();
        if g.is_some() {
            return true;
        }
        *g = Some(CallHandle { hangup: hang_tx });
    }
    tracing::info!("[LIVE] opening call (source={source})");
    crate::orchestrator::request_barge_in("live-open");
    crate::wakeword_oww::abort_stt_capture();
    let _ = app.emit("tts:stop", ());
    crate::window_manager::show_orb_interactive(app);
    set_state(app, crate::orchestrator::OrchestratorState::Listening);
    set_tap(Some(mic_tx));
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        run_call(app2, key, model, voice, mic_rx, hang_rx).await;
    });
    true
}

fn set_state<R: Runtime>(app: &AppHandle<R>, state: crate::orchestrator::OrchestratorState) {
    crate::orchestrator::emit(
        app,
        &crate::orchestrator::OrchestratorEvent::State { state, request_id: String::new() },
    );
}

fn mono_ms(since: &Instant) -> u64 {
    since.elapsed().as_millis() as u64
}

async fn run_call<R: Runtime>(
    app: AppHandle<R>,
    key: String,
    model: String,
    voice: String,
    mut mic_rx: UnboundedReceiver<Vec<i16>>,
    mut hang_rx: UnboundedReceiver<&'static str>,
) {
    use crate::live_player::{CutIn, LivePlayer};
    use crate::orchestrator::OrchestratorState as St;
    let gen = CALL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let t0 = Instant::now();
    let mut stats = CallStats::default();
    let (out_tx, out_rx) = unbounded_channel::<Outgoing>();
    let (evt_tx, mut evt_rx) = unbounded_channel::<LiveEvent>();
    let params = SessionParams::new(model, voice, SYSTEM_INSTRUCTION.to_string());
    let session = tauri::async_runtime::spawn(run_session(real_connector(key), params, out_rx, evt_tx));
    let player = LivePlayer::start(&app);
    if player.is_none() {
        hang_up("no_audio");
    }
    let mut cut = CutIn::default();
    let mut tools: std::collections::HashMap<String, tauri::async_runtime::JoinHandle<()>> = Default::default();
    let (tool_done_tx, mut tool_done_rx) = unbounded_channel::<String>();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    let mut last_activity = 0u64;
    let mut user_text = String::new();
    let mut last_input_ms: Option<u64> = None;
    let mut turn_first_audio_done = false;
    let mut dropping_turn = false;
    let mut pending_goodbye = false;
    let mut turn_complete_seen = false;
    let mut shown = St::Listening;
    let mut setup_seen = false;
    let mut last_privacy_check = Instant::now();
    let mut fatal: Option<EndReason> = None;
    let reason: &'static str = loop {
        tokio::select! {
            r = hang_rx.recv() => break r.unwrap_or("hangup"),
            chunk = mic_rx.recv() => {
                let Some(pcm) = chunk else { break "mic_closed" };
                if setup_seen {
                    let playing = player.as_ref().is_some_and(|p| p.is_playing());
                    if cut.feed(rms_i16(&pcm), 80, playing) {
                        if let Some(p) = &player { p.stop(); }
                        dropping_turn = true;
                        stats.cut_ins += 1;
                        tracing::info!(
                            "[LIVE] local cut-in (rms>={} for {} ms)",
                            crate::live_player::CUTIN_RMS, crate::live_player::CUTIN_MS
                        );
                    }
                    let _ = out_tx.send(Outgoing::Audio(pcm));
                }
            }
            ev = evt_rx.recv() => {
                let Some(ev) = ev else { break "session_ended" };
                match ev {
                    LiveEvent::SetupComplete => {
                        if !setup_seen {
                            setup_seen = true;
                            stats.setup_ms = Some(mono_ms(&t0));
                            last_activity = mono_ms(&t0);
                        }
                    }
                    LiveEvent::InputText(t) => {
                        last_activity = mono_ms(&t0);
                        last_input_ms = Some(last_activity);
                        turn_first_audio_done = false;
                        user_text.push_str(&t);
                        let _ = app.emit("stt:partial", json!({ "text": user_text.trim() }));
                        if is_goodbye(&user_text) { pending_goodbye = true; }
                        if shown != St::Listening { shown = St::Listening; set_state(&app, shown); }
                    }
                    LiveEvent::OutputText(_) => { last_activity = mono_ms(&t0); }
                    LiveEvent::Audio { pcm, rate } => {
                        last_activity = mono_ms(&t0);
                        if dropping_turn { continue; }
                        if !turn_first_audio_done {
                            turn_first_audio_done = true;
                            user_text.clear();
                            if let Some(at) = last_input_ms.take() {
                                stats.first_audio_ms.push(mono_ms(&t0).saturating_sub(at));
                            }
                        }
                        turn_complete_seen = false;
                        if let Some(p) = &player { p.push(pcm, rate); }
                        if shown != St::Speaking { shown = St::Speaking; set_state(&app, shown); }
                    }
                    LiveEvent::Interrupted => {
                        if let Some(p) = &player { p.stop(); }
                        dropping_turn = false;
                        user_text.clear();
                        turn_complete_seen = false;
                    }
                    LiveEvent::TurnComplete => {
                        stats.turns += 1;
                        dropping_turn = false;
                        turn_complete_seen = true;
                        turn_first_audio_done = false;
                    }
                    LiveEvent::ToolCall(calls) => {
                        for c in calls {
                            stats.tool_calls += 1;
                            last_activity = mono_ms(&t0);
                            if shown != St::Thinking { shown = St::Thinking; set_state(&app, shown); }
                            let id = c.id.clone();
                            let h = tauri::async_runtime::spawn(handle_tool(
                                app.clone(), c, out_tx.clone(), tool_done_tx.clone(),
                            ));
                            tools.insert(id, h);
                        }
                    }
                    LiveEvent::ToolCancel(ids) => {
                        for id in ids {
                            if let Some(h) = tools.remove(&id) { h.abort(); }
                        }
                    }
                    LiveEvent::Failed(r) => { fatal = Some(r); break r.as_str(); }
                    LiveEvent::Closed => break "closed",
                    LiveEvent::GoAway | LiveEvent::Resumption(_) => {}
                }
            }
            id = tool_done_rx.recv() => {
                if let Some(id) = id { tools.remove(&id); last_activity = mono_ms(&t0); }
            }
            _ = tick.tick() => {
                let playing = player.as_ref().is_some_and(|p| p.is_playing());
                if playing { last_activity = mono_ms(&t0); }
                if shown == St::Speaking && !playing && turn_complete_seen && !pending_goodbye {
                    shown = St::Listening;
                    set_state(&app, shown);
                }
                if pending_goodbye && turn_complete_seen && !playing { break "goodbye"; }
                if setup_seen && idle_expired(mono_ms(&t0), last_activity, playing || !tools.is_empty()) {
                    break "idle";
                }
                if last_privacy_check.elapsed() >= Duration::from_secs(10) {
                    last_privacy_check = Instant::now();
                    if crate::commands::read_local_stt_only(&app) { break "privacy"; }
                }
            }
        }
    };
    // ── hang up ──
    stats.end_reason = reason;
    set_tap(None);
    let _ = out_tx.send(Outgoing::Close);
    for (_, h) in tools.drain() {
        h.abort();
    }
    if let Some(p) = &player {
        p.shutdown();
    }
    drop(out_tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), session).await;
    *CALL.lock() = None;
    set_state(&app, crate::orchestrator::OrchestratorState::Idle);
    let _ = app.emit("orb:cancel", ());
    tracing::info!("{} (call {gen})", stats.line());
    if let Some(r) = fatal {
        fall_back(&app, r);
    }
}

/// B7: one short line through the normal voice, then the classic pipeline until the setting changes.
fn fall_back<R: Runtime>(app: &AppHandle<R>, reason: EndReason) {
    if crate::commands::read_local_stt_only(app) {
        return; // privacy mode: say nothing, send nothing
    }
    LATCHED.store(true, Ordering::SeqCst);
    tracing::warn!("[LIVE] falling back to the normal pipeline ({})", reason.as_str());
    static N: AtomicU64 = AtomicU64::new(1);
    let id = format!("live_fallback_{}", N.fetch_add(1, Ordering::SeqCst));
    crate::orchestrator::install_new_request_with_id(id.clone(), crate::orchestrator::Subsystem::LocalCommand);
    crate::orchestrator::speak_line(app, FALLBACK_LINE.to_string(), &id);
    crate::orchestrator::clear_active_request(&id);
}

async fn handle_tool<R: Runtime>(
    app: AppHandle<R>,
    call: FunctionCall,
    out: UnboundedSender<Outgoing>,
    done: UnboundedSender<String>,
) {
    let (result, scheduling) = match call.name.as_str() {
        "run_nexus_command" => {
            let text = call.args.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
            (run_nexus_command(app.clone(), text).await, Some("WHEN_IDLE"))
        }
        "look_at_screen" => {
            // The tool answer goes first, then the image as its own turn (the order that answered correctly live;
            // the image before the answer, or as a realtime frame, gave no answer or a made-up one).
            let question = call.args.get("question").and_then(|q| q.as_str()).map(str::to_string);
            match capture_screen_jpeg(&app).await {
                Some(Shot::Unchanged) => (
                    "The screen has not changed since the last screenshot you received; answer from that one.".to_string(),
                    None,
                ),
                Some(Shot::Image(b64)) => {
                    let _ = out.send(Outgoing::Raw(build_tool_response(&call.id, &call.name, "The screenshot follows as the next message.", None)));
                    let _ = out.send(Outgoing::Image { b64, note: screenshot_note(question.as_deref()) });
                    let _ = done.send(call.id);
                    return;
                }
                None => ("The screenshot failed.".to_string(), None),
            }
        }
        other => (format!("Unknown tool {other}."), None),
    };
    let _ = out.send(Outgoing::Raw(build_tool_response(&call.id, &call.name, &result, scheduling)));
    let _ = done.send(call.id);
}

/// A look at the screen for the Live call: a new picture, or "nothing changed since the last one" (feature 250 P6).
enum Shot {
    Image(String),
    Unchanged,
}

/// What this Live call last uploaded (reset when a call opens): an unchanged screen is not uploaded again.
static LIVE_FRAMES: once_cell::sync::Lazy<parking_lot::Mutex<crate::screen_change::FrameGate>> =
    once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(crate::screen_change::FrameGate::default()));

/// Capture the foreground region (Part A helpers: one probe, one shot, 1280 px q80 JPEG). None when it failed.
async fn capture_screen_jpeg<R: Runtime>(app: &AppHandle<R>) -> Option<Shot> {
    #[cfg(target_os = "windows")]
    {
        let (sw, sh) = crate::screen::primary_monitor_size().unwrap_or((1920, 1080));
        let ctx = crate::screen_context::collect_target(sw, sh).await;
        let r = ctx.region;
        let excluded = crate::stage::set_capture_excluded(app, true);
        if excluded {
            tokio::time::sleep(Duration::from_millis(crate::screen_quick::EXCLUDE_SETTLE_MS)).await;
        }
        let img = tokio::task::spawn_blocking(move || crate::vision::capture_region_rgba(r.x, r.y, r.w, r.h))
            .await
            .ok()
            .flatten();
        if excluded {
            crate::stage::set_capture_excluded(app, false);
        }
        let img = img?;
        let region = (r.x, r.y, r.w, r.h);
        let sig = crate::screen_change::signature(img.as_raw(), img.width(), img.height(), true);
        let now = std::time::Instant::now();
        if let Some(sig) = &sig {
            if !LIVE_FRAMES.lock().should_send(sig, region, now) {
                tracing::info!("[LIVE] look_at_screen: screen unchanged since the last upload, not sent again");
                return Some(Shot::Unchanged);
            }
        }
        let b64 = tokio::task::spawn_blocking(move || {
            crate::screen_quick::encode_jpeg_base64(&img, crate::screen_quick::QUICK_LONG_SIDE, crate::screen_quick::QUICK_JPEG_QUALITY)
        })
        .await
        .ok()
        .flatten()?;
        if let Some(sig) = sig {
            LIVE_FRAMES.lock().sent(sig, region, now);
        }
        Some(Shot::Image(b64))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(pcm: &[i16]) -> String {
        base64::engine::general_purpose::STANDARD.encode(pcm_to_bytes(pcm))
    }

    #[test]
    fn setup_message_has_everything_the_plan_asks_for() {
        let v: Value = serde_json::from_str(&build_setup("m-1", "Charon", "be brief", Some("h1"))).unwrap();
        let s = &v["setup"];
        assert_eq!(s["model"], "models/m-1");
        assert_eq!(s["generationConfig"]["responseModalities"][0], "AUDIO");
        assert_eq!(s["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"], "Charon");
        assert_eq!(s["systemInstruction"]["parts"][0]["text"], "be brief");
        assert!(s["inputAudioTranscription"].is_object() && s["outputAudioTranscription"].is_object());
        assert!(s["contextWindowCompression"]["slidingWindow"].is_object());
        assert_eq!(s["sessionResumption"]["handle"], "h1");
        assert_eq!(s["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], false);
        let decls = &s["tools"][0]["functionDeclarations"];
        assert_eq!(decls[0]["name"], "run_nexus_command");
        assert_eq!(decls[0]["behavior"], "NON_BLOCKING");
        assert_eq!(decls[1]["name"], "look_at_screen");
        assert!(decls[1].get("behavior").is_none());
        // no handle on the first connect, and a model that already has the prefix keeps it
        let v: Value = serde_json::from_str(&build_setup("models/x", "V", "s", None)).unwrap();
        assert_eq!(v["setup"]["model"], "models/x");
        assert!(v["setup"]["sessionResumption"].get("handle").is_none());
    }

    #[test]
    fn audio_image_and_tool_messages() {
        let v: Value = serde_json::from_str(&build_audio(&[1, -2, 300])).unwrap();
        assert_eq!(v["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(v["realtimeInput"]["audio"]["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(bytes_to_pcm(&bytes), vec![1, -2, 300]);
        let v: Value = serde_json::from_str(&build_image_turn("QUJD", "what is this?")).unwrap();
        let parts = &v["clientContent"]["turns"][0]["parts"];
        assert_eq!(v["clientContent"]["turns"][0]["role"], "user");
        assert_eq!(parts[0]["inlineData"]["mimeType"], "image/jpeg");
        assert_eq!(parts[0]["inlineData"]["data"], "QUJD");
        assert_eq!(parts[1]["text"], "what is this?");
        assert_eq!(v["clientContent"]["turnComplete"], true);
        assert!(screenshot_note(Some("What app is open?")).ends_with("What app is open?"));
        assert!(screenshot_note(Some("  ")).contains("Answer my question"));
        let v: Value = serde_json::from_str(&build_tool_response("c1", "run_nexus_command", "ok", Some("WHEN_IDLE"))).unwrap();
        let r = &v["toolResponse"]["functionResponses"][0];
        assert_eq!((r["id"].as_str(), r["name"].as_str()), (Some("c1"), Some("run_nexus_command")));
        assert_eq!(r["response"]["result"], "ok");
        assert_eq!(r["response"]["scheduling"], "WHEN_IDLE");
        let v: Value = serde_json::from_str(&build_tool_response("c2", "look_at_screen", "Screenshot sent", None)).unwrap();
        assert!(v["toolResponse"]["functionResponses"][0]["response"].get("scheduling").is_none());
    }

    #[test]
    fn the_key_is_in_the_url_only_and_is_scrubbed_from_text() {
        assert!(endpoint("KEY").ends_with("?key=KEY"));
        assert!(endpoint("KEY").contains("v1beta.GenerativeService.BidiGenerateContent"));
        assert!(!redact("failed for wss://x?key=SECRET now", "SECRET").contains("SECRET"));
        assert!(!build_setup("m", "v", "s", None).contains("key"));
    }

    #[test]
    fn rate_comes_from_the_mime_type() {
        assert_eq!(rate_from_mime("audio/pcm;rate=24000"), 24_000);
        assert_eq!(rate_from_mime("audio/pcm; rate=16000"), 16_000);
        assert_eq!(rate_from_mime("audio/pcm"), 24_000);
        assert_eq!(rate_from_mime("audio/pcm;rate=abc"), 24_000);
        assert_eq!(rate_from_mime("audio/pcm;rate=5"), 24_000);
    }

    #[test]
    fn every_server_event_kind_parses() {
        let audio = json!({"serverContent":{"modelTurn":{"parts":[
            {"inlineData":{"mimeType":"audio/pcm;rate=24000","data": b64(&[5, -5, 7])}},
            {"text":"ignored"},
            {"inlineData":{"mimeType":"image/png","data":"AAAA"}}
        ]}}});
        assert_eq!(
            parse_server_message(&audio.to_string()),
            vec![LiveEvent::Audio { pcm: vec![5, -5, 7], rate: 24_000 }]
        );
        assert_eq!(parse_server_message(r#"{"setupComplete":{}}"#), vec![LiveEvent::SetupComplete]);
        assert_eq!(
            parse_server_message(r#"{"serverContent":{"inputTranscription":{"text":"open chrome"}}}"#),
            vec![LiveEvent::InputText("open chrome".into())]
        );
        assert_eq!(
            parse_server_message(r#"{"serverContent":{"outputTranscription":{"text":"Done, sir."}}}"#),
            vec![LiveEvent::OutputText("Done, sir.".into())]
        );
        assert_eq!(parse_server_message(r#"{"serverContent":{"interrupted":true}}"#), vec![LiveEvent::Interrupted]);
        assert_eq!(
            parse_server_message(r#"{"serverContent":{"turnComplete":true,"interrupted":false}}"#),
            vec![LiveEvent::TurnComplete]
        );
        let call = r#"{"toolCall":{"functionCalls":[{"id":"a","name":"run_nexus_command","args":{"text":"hi"}},{"name":"no_id"}]}}"#;
        assert_eq!(
            parse_server_message(call),
            vec![LiveEvent::ToolCall(vec![FunctionCall { id: "a".into(), name: "run_nexus_command".into(), args: json!({"text":"hi"}) }])]
        );
        assert_eq!(
            parse_server_message(r#"{"toolCallCancellation":{"ids":["a","b"]}}"#),
            vec![LiveEvent::ToolCancel(vec!["a".into(), "b".into()])]
        );
        assert_eq!(parse_server_message(r#"{"goAway":{"timeLeft":"50s"}}"#), vec![LiveEvent::GoAway]);
        assert_eq!(
            parse_server_message(r#"{"sessionResumptionUpdate":{"newHandle":"H","resumable":true}}"#),
            vec![LiveEvent::Resumption("H".into())]
        );
        assert!(parse_server_message(r#"{"sessionResumptionUpdate":{"newHandle":"H","resumable":false}}"#).is_empty());
        assert!(parse_server_message("not json").is_empty());
        assert!(parse_server_message(r#"{"usageMetadata":{}}"#).is_empty());
    }

    #[test]
    fn error_reasons_map_from_close_codes_and_text() {
        assert_eq!(classify_close(Some(1008), "API key not valid. Please pass a valid API key."), EndReason::Key);
        assert_eq!(classify_close(Some(1008), "Permission denied"), EndReason::Key);
        assert_eq!(classify_close(Some(1011), "RESOURCE_EXHAUSTED: quota exceeded"), EndReason::Quota);
        assert_eq!(classify_close(Some(1011), "The service is currently unavailable"), EndReason::Network);
        assert_eq!(classify_close(Some(1006), ""), EndReason::Dropped);
        assert_eq!(classify_close(None, "something odd"), EndReason::Dropped);
        assert_eq!(classify_connect(Some(403), ""), EndReason::Key);
        assert_eq!(classify_connect(Some(429), ""), EndReason::Quota);
        assert_eq!(classify_connect(Some(503), ""), EndReason::Network);
        assert_eq!(classify_connect(None, "dns error"), EndReason::Network);
        assert_eq!(classify_connect(None, "weird"), EndReason::Network);
        assert_eq!(
            [EndReason::Key, EndReason::Quota, EndReason::Network, EndReason::Dropped].map(EndReason::as_str),
            ["key", "quota", "network", "dropped"]
        );
        assert!(EndReason::Key.is_fatal() && EndReason::Quota.is_fatal());
        assert!(!EndReason::Network.is_fatal() && !EndReason::Dropped.is_fatal());
    }

    #[test]
    fn goodbye_and_idle_rules() {
        assert!(is_goodbye("Goodbye"));
        assert!(is_goodbye("ok that's all, goodbye nexus"));
        assert!(is_goodbye("please stop conversation now"));
        assert!(is_goodbye("Hang up."));
        assert!(!is_goodbye("what is the goodbyes song called"));
        assert!(!is_goodbye("open chrome"));
        assert!(!is_goodbye("how do I say goodbye in French"));
        assert!(!is_goodbye("hang up the laundry reminder"));
        assert!(is_goodbye("thanks, bye bye"));
        assert!(!is_goodbye(""));
        assert!(!idle_expired(59_999, 0, false));
        assert!(idle_expired(60_000, 0, false));
        assert!(!idle_expired(500_000, 0, true), "audio playing or a tool running is activity");
        assert!(!idle_expired(10, 100, false));
    }

    #[test]
    fn stats_line_has_no_text_and_uses_the_median() {
        let s = CallStats { setup_ms: Some(420), turns: 3, first_audio_ms: vec![900, 400, 700], cut_ins: 1, tool_calls: 2, end_reason: "goodbye" };
        assert_eq!(
            s.line(),
            "[LIVE] setup_ms=420 turns=3 first_audio_ms_median=700 cut_ins=1 tool_calls=2 end=goodbye"
        );
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn settings_defaults_and_eligibility() {
        assert_eq!(voice_mode_from_json(&json!({})), "classic");
        assert_eq!(voice_mode_from_json(&json!({"voiceMode":"live"})), "live");
        assert_eq!(voice_mode_from_json(&json!({"voiceMode":"banana"})), "classic");
        assert_eq!(string_setting(&json!({}), "liveModel", "live_model", DEFAULT_MODEL), DEFAULT_MODEL);
        assert_eq!(string_setting(&json!({"liveVoice":" Puck "}), "liveVoice", "live_voice", DEFAULT_VOICE), "Puck");
        assert_eq!(string_setting(&json!({"liveVoice":"  "}), "liveVoice", "live_voice", DEFAULT_VOICE), DEFAULT_VOICE);
        assert_eq!(unavailable_reason("live", false, true, false, false), None);
        assert!(unavailable_reason("classic", false, true, false, false).is_some());
        assert!(unavailable_reason("live", true, true, false, false).unwrap().contains("privacy"));
        assert!(unavailable_reason("live", false, false, false, false).unwrap().contains("key"));
        assert!(unavailable_reason("live", false, true, true, false).is_some());
        assert!(unavailable_reason("live", false, true, false, true).is_some());
        let src = include_str!("commands.rs");
        assert!(src.contains("voice_mode_from_json"), "the reader lives in commands.rs");
    }

    #[test]
    fn the_tap_is_off_without_a_call() {
        set_tap(None);
        assert!(!tap_active());
        assert!(!tap_chunk(&[0.1; 1280]));
        let (tx, mut rx) = unbounded_channel();
        set_tap(Some(tx));
        assert!(tap_active());
        assert!(tap_chunk(&[0.5; 4]));
        assert_eq!(rx.try_recv().unwrap(), vec![16383; 4]);
        set_tap(None);
        assert!(!tap_chunk(&[0.5; 4]));
    }

    #[test]
    fn bridge_marks_and_forwards_only_the_live_request() {
        // not armed: nothing changes
        let mut p = json!({"type":"result","request_id":"r1","text":"x"});
        bridge_observe(&mut p);
        assert!(p.get("source").is_none());
        let (tx, mut rx) = unbounded_channel();
        *BRIDGE.lock() = Some(Bridge { tx, live_id: None });
        assert!(bridge_active());
        bridge_observe(&mut p);
        assert!(p.get("source").is_none(), "no request installed yet");
        bridge_note_request("r1");
        bridge_observe(&mut p);
        assert_eq!(p["source"], "live");
        assert_eq!(rx.try_recv().unwrap(), BridgeMsg::Result("x".into()));
        let mut other = json!({"type":"result","request_id":"r2","text":"y"});
        bridge_observe(&mut other);
        assert!(other.get("source").is_none() && rx.try_recv().is_err());
        let mut c = json!({"type":"confirm","request_id":"r1","prompt":"Delete it?"});
        bridge_observe(&mut c);
        assert_eq!(c["source"], "live");
        assert_eq!(rx.try_recv().unwrap(), BridgeMsg::Confirm("Delete it?".into()));
        drop(BridgeGuard);
        assert!(!bridge_active());
    }

    #[test]
    fn tool_answers_never_report_a_confirmation_as_done() {
        assert_eq!(tool_answer(&BridgeMsg::Result("Opened Chrome.".into())), "Opened Chrome.");
        assert_eq!(tool_answer(&BridgeMsg::Result("  ".into())), "Done.");
        assert_eq!(tool_answer(&BridgeMsg::Confirm("Send it?".into())), "NEXUS is asking the user to confirm on screen");
        assert!(tool_answer(&BridgeMsg::Error("boom".into())).contains("could not"));
    }

    // ── the session over a fake socket ──

    struct Fake {
        /// what the client sent
        sent: UnboundedReceiver<String>,
        /// what the "server" says
        say: UnboundedSender<Inbound>,
    }

    fn fake() -> (Transport, Fake) {
        let (tx, sent) = unbounded_channel();
        let (say, rx) = unbounded_channel();
        (Transport { tx, rx }, Fake { sent, say })
    }

    /// A connector that hands out the prepared transports in order, then fails with `then`.
    fn scripted(list: Vec<Result<Transport, EndReason>>, calls: Arc<std::sync::atomic::AtomicU32>) -> Connector {
        let list = Arc::new(Mutex::new(list.into_iter().collect::<std::collections::VecDeque<_>>()));
        Arc::new(move || {
            calls.fetch_add(1, Ordering::SeqCst);
            let next = list.lock().pop_front().unwrap_or(Err(EndReason::Network));
            Box::pin(async move { next })
        })
    }

    fn fast_params() -> SessionParams {
        SessionParams { model: "m".into(), voice: "v".into(), system: "s".into(), max_tries: 3, backoff_ms: 1, setup_timeout_ms: 300, stable_ms: 60_000 }
    }

    #[tokio::test]
    async fn setup_then_events_then_tool_answer_flow_over_a_fake_socket() {
        let (t, mut f) = fake();
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let (out_tx, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        let h = tokio::spawn(run_session(scripted(vec![Ok(t)], calls.clone()), fast_params(), out_rx, evt_tx));
        let setup = f.sent.recv().await.unwrap();
        assert!(setup.contains("\"setup\""));
        f.say.send(Inbound::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::SetupComplete);
        out_tx.send(Outgoing::Audio(vec![1, 2])).unwrap();
        assert!(f.sent.recv().await.unwrap().contains("realtimeInput"));
        out_tx.send(Outgoing::Raw(build_tool_response("c", "n", "r", None))).unwrap();
        assert!(f.sent.recv().await.unwrap().contains("toolResponse"));
        f.say.send(Inbound::Text(r#"{"serverContent":{"turnComplete":true}}"#.into())).unwrap();
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::TurnComplete);
        out_tx.send(Outgoing::Close).unwrap();
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::Closed);
        h.await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn go_away_reconnects_with_the_last_resumption_handle() {
        let (t1, mut f1) = fake();
        let (t2, mut f2) = fake();
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let (out_tx, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        let h = tokio::spawn(run_session(scripted(vec![Ok(t1), Ok(t2)], calls.clone()), fast_params(), out_rx, evt_tx));
        assert!(!f1.sent.recv().await.unwrap().contains("\"handle\""));
        f1.say.send(Inbound::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
        f1.say.send(Inbound::Text(r#"{"sessionResumptionUpdate":{"newHandle":"H7","resumable":true}}"#.into())).unwrap();
        f1.say.send(Inbound::Text(r#"{"goAway":{}}"#.into())).unwrap();
        let second_setup = f2.sent.recv().await.unwrap();
        assert!(second_setup.contains("\"handle\":\"H7\""), "{second_setup}");
        f2.say.send(Inbound::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
        let mut seen = vec![];
        while seen.iter().filter(|e| **e == LiveEvent::SetupComplete).count() < 2 {
            seen.push(evt_rx.recv().await.unwrap());
        }
        assert!(seen.contains(&LiveEvent::GoAway) && seen.contains(&LiveEvent::Resumption("H7".into())));
        out_tx.send(Outgoing::Close).unwrap();
        h.await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn retries_are_capped_at_three_and_the_reason_is_reported() {
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let (_out_tx, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        run_session(scripted(vec![], calls.clone()), fast_params(), out_rx, evt_tx).await;
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::Failed(EndReason::Network));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_socket_that_keeps_dropping_ends_as_dropped_after_three_tries() {
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut ts = vec![];
        let mut fakes = vec![];
        for _ in 0..3 {
            let (t, f) = fake();
            f.say.send(Inbound::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
            f.say.send(Inbound::Closed(Some(1006), String::new())).unwrap();
            ts.push(Ok(t));
            fakes.push(f);
        }
        let (_out_tx, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        run_session(scripted(ts, calls.clone()), fast_params(), out_rx, evt_tx).await;
        let mut last = None;
        while let Ok(e) = evt_rx.try_recv() {
            last = Some(e);
        }
        assert_eq!(last, Some(LiveEvent::Failed(EndReason::Dropped)));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_key_error_is_fatal_at_once() {
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let (t, f) = fake();
        f.say.send(Inbound::Closed(Some(1008), "API key not valid".into())).unwrap();
        let (_out_tx, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        run_session(scripted(vec![Ok(t)], calls.clone()), fast_params(), out_rx, evt_tx).await;
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::Failed(EndReason::Key));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "no retry for a bad key");
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let (_o, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        run_session(scripted(vec![Err(EndReason::Quota)], calls.clone()), fast_params(), out_rx, evt_tx).await;
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::Failed(EndReason::Quota));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_local_websocket_server_round_trip() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
            let first = ws.next().await.unwrap().unwrap();
            assert!(first.to_text().unwrap().contains("setup"));
            // the real service sends JSON in binary frames
            ws.send(Message::binary(br#"{"setupComplete":{}}"#.to_vec())).await.unwrap();
            let audio = ws.next().await.unwrap().unwrap();
            assert!(audio.to_text().unwrap().contains("audio/pcm;rate=16000"));
            ws.send(Message::text(r#"{"serverContent":{"turnComplete":true}}"#)).await.unwrap();
        });
        let url = format!("ws://{addr}");
        let connector: Connector = Arc::new(move || {
            let url = url.clone();
            Box::pin(async move {
                use futures_util::{SinkExt, StreamExt};
                let (ws, _) = tokio_tungstenite::connect_async(url).await.map_err(|_| EndReason::Network)?;
                let (mut sink, mut stream) = ws.split();
                let (tx, mut wrx) = unbounded_channel::<String>();
                let (itx, rx) = unbounded_channel::<Inbound>();
                tokio::spawn(async move {
                    while let Some(s) = wrx.recv().await {
                        let _ = sink.send(Message::text(s)).await;
                    }
                });
                tokio::spawn(async move {
                    while let Some(Ok(m)) = stream.next().await {
                        match m {
                            Message::Text(t) => { let _ = itx.send(Inbound::Text(t.to_string())); }
                            Message::Binary(b) => { let _ = itx.send(Inbound::Text(String::from_utf8_lossy(&b).to_string())); }
                            _ => {}
                        }
                    }
                });
                Ok(Transport { tx, rx })
            })
        });
        let (out_tx, out_rx) = unbounded_channel();
        let (evt_tx, mut evt_rx) = unbounded_channel();
        tokio::spawn(run_session(connector, fast_params(), out_rx, evt_tx));
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::SetupComplete);
        out_tx.send(Outgoing::Audio(vec![0; 8])).unwrap();
        assert_eq!(evt_rx.recv().await.unwrap(), LiveEvent::TurnComplete);
    }
}

/// Real-API smoke test (ignored): `NEXUS_REAL_KEYRING=1 cargo test --lib gemini_live_smoke -- --ignored --nocapture --test-threads=1`.
/// Never prints the key; errors are redacted.
#[cfg(test)]
mod smoke_live {
    use super::*;

    fn real_key() -> String {
        let from_settings = std::env::var("APPDATA")
            .ok()
            .map(|d| std::path::PathBuf::from(d).join("com.nexus.assistant").join("settings.json"))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.get("geminiApiKey").and_then(|k| k.as_str()).map(str::to_string));
        crate::auth_vault::get_api_key("gemini").or(from_settings).unwrap_or_default()
    }

    async fn probe(key: &str, model: &str, voice: &str) -> String {
        probe_with(key, model, voice, None).await
    }

    /// `image`: a base64 JPEG sent as realtime video before the question (the look_at_screen path).
    async fn probe_with(key: &str, model: &str, voice: &str, image: Option<&str>) -> String {
        let t0 = Instant::now();
        let connect = real_connector(key.to_string());
        let mut tr = match connect().await {
            Ok(t) => t,
            Err(r) => return format!("{model}/{voice}: CONNECT FAILED reason={} after {}ms", r.as_str(), t0.elapsed().as_millis()),
        };
        let connect_ms = t0.elapsed().as_millis();
        let _ = tr.tx.send(build_setup(model, voice, "You are a brief assistant. Answer in one short sentence.", None));
        let t_setup = Instant::now();
        let mut setup_ms: Option<u128> = None;
        let mut first_audio: Option<u128> = None;
        let mut audio_chunks = 0u32;
        let mut audio_samples = 0usize;
        let mut transcript = String::new();
        let mut closed: Option<String> = None;
        let mut sent_text = false;
        let mut sent_silence = false;
        let mut empty_turns = 0u32;
        let mut t_sent = Instant::now();
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            let wait = tokio::time::timeout(Duration::from_millis(500), tr.rx.recv()).await;
            match wait {
                Ok(Some(Inbound::Text(t))) => {
                    for ev in parse_server_message(&t) {
                        match ev {
                            LiveEvent::SetupComplete => {
                                setup_ms = Some(t_setup.elapsed().as_millis());
                                let q = if image.is_some() { "In one short sentence, what is on my screen?" } else { "Say hello to me in five words." };
                                match image {
                                    // SQ_LIVE_IMG=client: image + question as one clientContent turn
                                    Some(img) if std::env::var("SQ_LIVE_IMG").as_deref() == Ok("client") => {
                                        let _ = tr.tx.send(json!({"clientContent": {"turns": [{"role": "user", "parts": [
                                            {"inlineData": {"mimeType": "image/jpeg", "data": img}}, {"text": q}
                                        ]}], "turnComplete": true}}).to_string());
                                    }
                                    Some(img) => {
                                        let _ = tr.tx.send(json!({"realtimeInput": {"video": {"data": img, "mimeType": "image/jpeg"}}}).to_string());
                                        let _ = tr.tx.send(json!({"realtimeInput": {"text": q}}).to_string());
                                    }
                                    None => {
                                        let _ = tr.tx.send(json!({"realtimeInput": {"text": q}}).to_string());
                                    }
                                }
                                sent_text = true;
                                t_sent = Instant::now();
                            }
                            LiveEvent::Audio { pcm, .. } => {
                                if first_audio.is_none() {
                                    first_audio = Some(t_sent.elapsed().as_millis());
                                }
                                audio_chunks += 1;
                                audio_samples += pcm.len();
                            }
                            LiveEvent::OutputText(s) => transcript.push_str(&s),
                            LiveEvent::TurnComplete => {
                                // an image alone can end an empty turn: keep waiting for the spoken answer
                                if audio_chunks > 0 || image.is_none() {
                                    closed = Some("turnComplete".into());
                                } else {
                                    empty_turns += 1;
                                }
                            }
                            LiveEvent::Failed(r) => closed = Some(format!("failed:{}", r.as_str())),
                            _ => {}
                        }
                    }
                    if closed.is_some() {
                        break;
                    }
                }
                Ok(Some(Inbound::Closed(code, reason))) => {
                    closed = Some(format!("socket closed code={code:?} reason={:?}", redact(&reason, key)));
                    break;
                }
                Ok(None) => {
                    closed = Some("channel ended".into());
                    break;
                }
                Err(_) => {
                    // no traffic for 500 ms; if text produced nothing in 6 s, fall back to 1 s of silence audio
                    if sent_text && !sent_silence && first_audio.is_none() && t_sent.elapsed() > Duration::from_secs(6) {
                        for _ in 0..12 {
                            let _ = tr.tx.send(build_audio(&vec![0i16; 1280]));
                        }
                        let _ = tr.tx.send(json!({"realtimeInput": {"audioStreamEnd": true}}).to_string());
                        sent_silence = true;
                        t_sent = Instant::now();
                    }
                }
            }
        }
        let _ = tr.tx.send(String::new());
        let head: String = transcript.chars().take(60).collect();
        format!(
            "{model}/{voice}: connect {connect_ms}ms | setupComplete {} | empty_turns {empty_turns} | audio_chunks {audio_chunks} ({} ms of audio) | first_audio {} | via {} | end {} | transcript_head {head:?}",
            setup_ms.map_or("NONE".into(), |v| format!("{v}ms")),
            audio_samples * 1000 / 24000,
            first_audio.map_or("NONE".into(), |v| format!("{v}ms")),
            if sent_silence { "silence-audio" } else { "text" },
            closed.unwrap_or_else(|| "timeout(25s)".into()),
        )
    }

    #[tokio::test]
    #[ignore = "live: uses the owner's Gemini key and the network"]
    async fn gemini_live_smoke_models_and_voice() {
        let key = real_key();
        if key.is_empty() {
            println!("SKIP: no Gemini key reachable (set NEXUS_REAL_KEYRING=1)");
            return;
        }
        for model in [DEFAULT_MODEL, "gemini-3.8-live", "gemini-2.5-flash-native-audio-preview-12-2025"] {
            println!("LIVE {}", probe(&key, model, DEFAULT_VOICE).await);
        }
    }

    #[tokio::test]
    #[ignore = "live: uses the owner's Gemini key, the screen and the network"]
    async fn gemini_live_smoke_screen() {
        let key = real_key();
        if key.is_empty() {
            println!("SKIP: no Gemini key reachable (set NEXUS_REAL_KEYRING=1)");
            return;
        }
        let (mw, mh) = crate::screen::primary_monitor_size().expect("monitor size");
        for run in 1..=std::env::var("SQ_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(3) {
            let img = crate::vision::capture_region_rgba(0, 0, mw, mh).expect("capture");
            let side = std::env::var("SQ_LIVE_SIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(crate::screen_quick::QUICK_LONG_SIDE);
            let b64 = crate::screen_quick::encode_jpeg_base64(&img, side, crate::screen_quick::QUICK_JPEG_QUALITY).expect("encode");
            println!("LIVESCREEN {run} {}", probe_with(&key, DEFAULT_MODEL, DEFAULT_VOICE, Some(&b64)).await);
        }
    }

    /// The real look_at_screen tool flow against Google. SQ_FLOW = A (realtime video, then the tool answer; the
    /// shipped flow), B (tool answer, then image + note as one clientContent turn), C (image as a clientContent turn
    /// with turnComplete false, then the tool answer).
    #[tokio::test]
    #[ignore = "live: uses the owner's Gemini key, the screen and the network"]
    async fn gemini_live_smoke_screen_tool() {
        let key = real_key();
        if key.is_empty() {
            println!("SKIP: no Gemini key reachable (set NEXUS_REAL_KEYRING=1)");
            return;
        }
        let flow = std::env::var("SQ_FLOW").unwrap_or_else(|_| "A".into());
        let (mw, mh) = crate::screen::primary_monitor_size().expect("monitor size");
        let img = crate::vision::capture_region_rgba(0, 0, mw, mh).expect("capture");
        let b64 = crate::screen_quick::encode_jpeg_base64(&img, crate::screen_quick::QUICK_LONG_SIDE, crate::screen_quick::QUICK_JPEG_QUALITY).expect("encode");
        let mut tr = real_connector(key.clone())().await.expect("connect");
        let _ = tr.tx.send(build_setup(DEFAULT_MODEL, DEFAULT_VOICE, SYSTEM_INSTRUCTION, None));
        let mut t_ask = Instant::now();
        let mut tool_at: Option<u128> = None;
        let mut first_audio: Option<u128> = None;
        let mut turns_with_audio = 0u32;
        let mut audio_this_turn = false;
        let mut transcript = String::new();
        let mut end = "timeout(25s)".to_string();
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(500), tr.rx.recv()).await else { continue };
            let Inbound::Text(t) = msg else {
                end = "socket closed".into();
                break;
            };
            for ev in parse_server_message(&t) {
                match ev {
                    LiveEvent::SetupComplete => {
                        let _ = tr.tx.send(json!({"realtimeInput": {"text": "What is on my screen right now? Look at it."}}).to_string());
                        t_ask = Instant::now();
                    }
                    LiveEvent::ToolCall(calls) => {
                        for c in calls {
                            tool_at = Some(t_ask.elapsed().as_millis());
                            if c.name != "look_at_screen" {
                                let _ = tr.tx.send(build_tool_response(&c.id, &c.name, "Not available in this test.", None));
                                continue;
                            }
                            let image_turn = |complete: bool, note: &str| json!({"clientContent": {"turns": [{"role": "user", "parts": [
                                {"inlineData": {"mimeType": "image/jpeg", "data": b64}}, {"text": note}
                            ]}], "turnComplete": complete}}).to_string();
                            match flow.as_str() {
                                "B" => {
                                    // exactly the shipped messages (handle_tool -> look_at_screen)
                                    let q = c.args.get("question").and_then(|q| q.as_str()).map(str::to_string);
                                    let _ = tr.tx.send(build_tool_response(&c.id, &c.name, "The screenshot follows as the next message.", None));
                                    let _ = tr.tx.send(build_image_turn(&b64, &screenshot_note(q.as_deref())));
                                }
                                "C" => {
                                    let _ = tr.tx.send(image_turn(false, "Screenshot of my screen."));
                                    let _ = tr.tx.send(build_tool_response(&c.id, &c.name, "The screenshot is in the conversation now. Answer from it.", None));
                                }
                                _ => {
                                    let _ = tr.tx.send(json!({"realtimeInput": {"video": {"data": b64, "mimeType": "image/jpeg"}}}).to_string());
                                    let _ = tr.tx.send(build_tool_response(&c.id, &c.name, "Screenshot sent", None));
                                }
                            }
                        }
                    }
                    LiveEvent::Audio { .. } => {
                        if first_audio.is_none() {
                            first_audio = Some(t_ask.elapsed().as_millis());
                        }
                        audio_this_turn = true;
                    }
                    LiveEvent::OutputText(s) => transcript.push_str(&s),
                    LiveEvent::TurnComplete => {
                        if audio_this_turn {
                            turns_with_audio += 1;
                            audio_this_turn = false;
                        }
                    }
                    _ => {}
                }
            }
            // stop once a spoken turn mentions the screen, or after two spoken turns
            if turns_with_audio >= 2 || (turns_with_audio >= 1 && tool_at.is_some() && transcript.len() > 40 && !audio_this_turn) {
                end = format!("{turns_with_audio} spoken turn(s)");
                break;
            }
        }
        let _ = tr.tx.send(String::new());
        let head: String = transcript.chars().take(140).collect();
        println!(
            "FLOW {flow}: tool_call {} | first_audio {} | spoken_turns {turns_with_audio} | end {end} | said {head:?}",
            tool_at.map_or("NONE".into(), |v| format!("{v}ms")),
            first_audio.map_or("NONE".into(), |v| format!("{v}ms")),
        );
    }
}
