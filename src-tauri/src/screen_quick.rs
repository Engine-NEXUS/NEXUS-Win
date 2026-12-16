//! Fast screen analysis (docs/features/212, Part A): "analyse my screen" answers out loud in about a second.
//!
//! One capture, one small JPEG, one STREAMED Gemini call that writes 2-3 spoken sentences; the clause splitter
//! hands each clause to the answer-stream speaker the moment it is complete. The visual tour (boxes, sidebar) is
//! built afterwards from the SAME frame and shown silently (see `orchestrator::run_screen_quick`).
//!
//! This module holds the pure parts (prompt, request body, routing, timings, the prefetch slot) and the streaming
//! call. Windows capture and events live in the orchestrator.

use crate::clause_stream::{gemini_delta, ClauseSplitter, SseBuffer};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest side of the JPEG sent to the model (text stays legible; the tour used 768 px wide).
pub const QUICK_LONG_SIDE: u32 = 1280;
pub const QUICK_JPEG_QUALITY: u8 = 80;
/// A spoken answer of 2-3 sentences; thinking is off so every token is speech.
pub const QUICK_MAX_OUTPUT_TOKENS: u32 = 256;
pub const QUICK_TEMPERATURE: f32 = 0.3;
/// Longest wait for the first text from one model before the next model of the ladder is tried.
pub const FIRST_TEXT_TIMEOUT: Duration = Duration::from_secs(6);
/// Longest silence between two body chunks once text is flowing.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(8);
/// A speculative frame older than this is never used.
pub const PREFETCH_TTL: Duration = Duration::from_secs(10);
/// One-frame wait after the stage is excluded from capture (was a fixed 80 ms).
pub const EXCLUDE_SETTLE_MS: u64 = 20;
pub const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

// ─── Routing ───────────────────────────────────────────────────────────

/// Which screen path a prompt takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenRoute {
    /// Spoken answer first, silent visual tour after.
    Quick,
    /// The old narrated tour (the user asked to be walked through it).
    Tour,
    /// Neither: the OCR / spatial chain.
    Legacy,
}

/// Does the user explicitly ask to be walked through the screen item by item? Pure.
pub fn wants_walkthrough(prompt: &str) -> bool {
    let p = prompt.to_lowercase();
    const PHRASES: &[&str] = &[
        "walk me through",
        "walk through",
        "walkthrough",
        "show me each",
        "show me every",
        "step by step",
        "one by one",
        "point out",
        "point to each",
        "go through each",
        "go through it",
        "guide me through",
    ];
    if PHRASES.iter().any(|x| p.contains(x)) {
        return true;
    }
    p.split(|c: char| !c.is_alphabetic()).any(|w| w == "tour" || w == "tours")
}

/// Pure routing decision. `tour_on` = `screenTour`, `quick_on` = `screenQuick` (default on).
pub fn route(prompt: &str, tour_on: bool, quick_on: bool, narrated: bool) -> ScreenRoute {
    // asking to be walked through a screen is itself a request for the tour
    let walk = wants_walkthrough(prompt);
    if !tour_on || !(narrated || walk) {
        return ScreenRoute::Legacy;
    }
    if quick_on && !walk {
        ScreenRoute::Quick
    } else {
        ScreenRoute::Tour
    }
}

// ─── Prompt and request ────────────────────────────────────────────────

/// The short spoken-answer prompt: the user's own words plus what the OS already knows about the target.
pub fn build_prompt(question: &str, context_block: &str) -> String {
    let q: String = question.trim().chars().take(300).collect();
    format!(
        "You are NEXUS, a voice assistant looking at the user's screen. Answer the user's request about the \
screen in 2 to 3 short spoken sentences, in plain words.\n\
- Start with the answer itself. Never start with \"Based on the image\" or \"I can see\".\n\
- No markdown, lists, bullet points, headings or coordinates: this is read aloud.\n\
- Say what the main content is and the one or two facts that matter most to the request.\n\
- Describe only what is visible or stated in the context. If something is unreadable, say so.\n\
- Do not infer who a person is from their face; use visible captions or the context only.\n\n\
{context_block}\n\n\
The user asked: \"{q}\""
    )
}

/// Models for the spoken answer, fastest first. Measured live 2026-12-04 on a free key with a 1280 px screenshot,
/// first token: `gemini-flash-lite-latest` 1.7-3.0 s (median ~2.2), `gemini-3.1-flash-lite` 1.8-4.3 s (~2.3),
/// `gemini-3.5-flash` 18 s+ on images, `gemini-3.5-flash-lite` 5-15 s. The second entry is the backup the race in
/// `stream_ladder` starts after `HEDGE_AFTER` (a separate free-tier quota). `gemini-2.5-flash-lite` answers 404
/// ("no longer available to new users"). Not the tour ladder: the tour wants JSON quality, this wants speed.
pub const QUICK_MODELS: &[&str] =
    &["gemini-flash-lite-latest", "gemini-3.1-flash-lite", "gemini-3.5-flash", "gemini-3.5-flash-lite"];

/// The ladder for the spoken answer: a `screenQuickModel` setting first if set, then [`QUICK_MODELS`]. Pure.
pub fn quick_model_ladder(preferred: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(p) = preferred.map(str::trim).filter(|p| !p.is_empty()) {
        out.push(p.to_string());
    }
    for m in QUICK_MODELS {
        if !out.iter().any(|x| x == m) {
            out.push((*m).to_string());
        }
    }
    out
}

/// `screenQuickModel` from settings.json, if set. Pure.
pub fn quick_model_setting(settings_json: Option<&str>) -> Option<String> {
    settings_json
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        .and_then(|v| v.get("screenQuickModel").and_then(|m| m.as_str()).map(|s| s.trim().to_string()))
        .filter(|m| !m.is_empty())
}

/// How thinking is turned down. Models disagree: the lite models reject `thinkingBudget: 0` with a bare HTTP 400
/// ("invalid argument") but accept `thinkingLevel`; `gemini-3.5-flash` accepts the budget. Tried in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thinking {
    Minimal,
    BudgetZero,
    Default,
}

pub const THINKING_ORDER: [Thinking; 3] = [Thinking::Minimal, Thinking::BudgetZero, Thinking::Default];

/// JSON body of the streamed call. The image goes first, then the text. Pure.
pub fn request_body(prompt: &str, b64_jpeg: &str, thinking: Thinking) -> serde_json::Value {
    let mut cfg = serde_json::json!({
        "maxOutputTokens": QUICK_MAX_OUTPUT_TOKENS,
        "temperature": QUICK_TEMPERATURE,
    });
    match thinking {
        Thinking::Minimal => cfg["thinkingConfig"] = serde_json::json!({ "thinkingLevel": "minimal" }),
        Thinking::BudgetZero => cfg["thinkingConfig"] = serde_json::json!({ "thinkingBudget": 0 }),
        Thinking::Default => {}
    }
    serde_json::json!({
        "contents": [{
            "role": "user",
            "parts": [
                { "inline_data": { "mime_type": "image/jpeg", "data": b64_jpeg } },
                { "text": prompt },
            ],
        }],
        "generationConfig": cfg,
    })
}

/// Gemini answers a bad or expired key with HTTP 400 `API_KEY_INVALID`, not 401. Pure.
pub fn is_key_error(body: &str) -> bool {
    let b = body.to_ascii_lowercase();
    b.contains("api_key_invalid") || b.contains("api key not valid") || b.contains("api key expired")
}

pub fn stream_url(base: &str, model: &str) -> String {
    format!("{base}/models/{model}:streamGenerateContent?alt=sse")
}

/// Scale `(w, h)` so the long side is at most `long_side` (never up). Pure.
pub fn scaled_size(w: u32, h: u32, long_side: u32) -> (u32, u32) {
    let long = w.max(h).max(1);
    if long <= long_side {
        return (w.max(1), h.max(1));
    }
    let s = long_side as f32 / long as f32;
    (((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1))
}

/// Downscale to `long_side`, JPEG at `quality`, base64. None on an encoder failure.
pub fn encode_jpeg_base64(img: &image::RgbaImage, long_side: u32, quality: u8) -> Option<String> {
    let (tw, th) = scaled_size(img.width(), img.height(), long_side);
    let small = if (tw, th) == img.dimensions() {
        img.clone()
    } else {
        image::imageops::resize(img, tw, th, image::imageops::FilterType::Triangle)
    };
    // JPEG has no alpha channel
    let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality).encode_image(&rgb).ok()?;
    use base64::Engine;
    Some(base64::engine::general_purpose::STANDARD.encode(&jpeg))
}

// ─── [SCREEN] timings (A0) ─────────────────────────────────────────────

/// Milliseconds since the screen analysis began, per step. One `[SCREEN]` line per run.
#[derive(Debug, Clone)]
pub struct ScreenTimings {
    start: Instant,
    /// How long after the end of speech the analysis began (from the `[LAT]` clock), if known.
    pub pre_ms: Option<u64>,
    pub probe: Option<u64>,
    pub capture: Option<u64>,
    pub encode: Option<u64>,
    pub request: Option<u64>,
    pub first_token: Option<u64>,
    pub first_clause: Option<u64>,
    pub first_audio: Option<u64>,
    pub tour_ready: Option<u64>,
    pub frame: &'static str,
    pub model: String,
    pub outcome: &'static str,
    live: bool,
    printed: bool,
}

pub type SharedTimings = Arc<Mutex<ScreenTimings>>;

static LATEST: Mutex<Option<SharedTimings>> = Mutex::new(None);

impl ScreenTimings {
    pub fn new(start: Instant, pre_ms: Option<u64>) -> Self {
        Self {
            start,
            pre_ms,
            probe: None,
            capture: None,
            encode: None,
            request: None,
            first_token: None,
            first_clause: None,
            first_audio: None,
            tour_ready: None,
            frame: "fresh",
            model: String::new(),
            outcome: "ok",
            live: true,
            printed: false,
        }
    }

    pub fn since_start(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.start).as_millis() as u64
    }

    pub fn now_ms(&self) -> u64 {
        self.since_start(Instant::now())
    }

    /// `[SCREEN] probe 90ms | capture 140ms | ...` Steps that never happened are left out. Pure.
    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        for (label, v) in [
            ("probe", self.probe),
            ("capture", self.capture),
            ("encode", self.encode),
            ("request", self.request),
            ("first_token", self.first_token),
            ("first_clause", self.first_clause),
            ("first_audio", self.first_audio),
            ("tour_ready", self.tour_ready),
        ] {
            if let Some(ms) = v {
                parts.push(format!("{label} {ms}ms"));
            }
        }
        parts.push(format!("frame {}", self.frame));
        if !self.model.is_empty() {
            parts.push(format!("model {}", self.model));
        }
        if let Some(p) = self.pre_ms {
            parts.push(format!("after_speech {p}ms"));
        }
        parts.push(self.outcome.to_string());
        format!("[SCREEN] {}", parts.join(" | "))
    }
}

/// Register a run so the first-audio hook can find it.
pub fn register(t: &SharedTimings) {
    if let Ok(mut g) = LATEST.lock() {
        *g = Some(t.clone());
    }
}

/// Print the `[SCREEN]` line once (a leading `[SCREEN]` tag is printed like `[LAT]`).
pub fn report(t: &SharedTimings) {
    if let Ok(mut g) = t.lock() {
        if !g.printed {
            g.printed = true;
            println!("{}", g.line());
        }
    }
}

/// The run fell back to the old path: later audio is not its first audio.
pub fn mark_fallback(t: &SharedTimings) {
    if let Ok(mut g) = t.lock() {
        g.live = false;
        g.outcome = "fallback";
    }
}

/// Called by `latency::first_audio` when audio is queued for playback.
pub fn note_first_audio() {
    let t = LATEST.try_lock().ok().and_then(|g| g.clone());
    if let Some(t) = t {
        if let Ok(mut g) = t.try_lock() {
            if g.live && g.first_clause.is_some() && g.first_audio.is_none() {
                g.first_audio = Some(g.now_ms());
            }
        }
    }
}

// ─── Prefetch slot (A4) ────────────────────────────────────────────────

/// A full-monitor frame taken when the wake word fired. Memory only; never written to disk.
pub struct Prefetched {
    pub frame: Arc<image::RgbaImage>,
    pub at: Instant,
    /// Foreground window handle when the frame was taken.
    pub foreground: isize,
}

static PREFETCH: Mutex<Option<Prefetched>> = Mutex::new(None);

pub fn store_prefetch(frame: image::RgbaImage, foreground: isize) {
    if let Ok(mut g) = PREFETCH.lock() {
        *g = Some(Prefetched { frame: Arc::new(frame), at: Instant::now(), foreground });
    }
}

#[cfg(test)]
pub fn clear_prefetch() {
    if let Ok(mut g) = PREFETCH.lock() {
        *g = None;
    }
}

/// Is a fresh frame already waiting (so another wake need not capture)?
pub fn prefetch_fresh(max_age: Duration) -> bool {
    PREFETCH.lock().ok().map(|g| g.as_ref().map(|p| p.at.elapsed() < max_age).unwrap_or(false)).unwrap_or(false)
}

/// Pure freshness rule: young enough and the same foreground window.
pub fn prefetch_usable(age: Duration, ttl: Duration, frame_fg: isize, now_fg: isize) -> bool {
    age < ttl && frame_fg != 0 && frame_fg == now_fg
}

/// Take the slot (it is single use) if it is fresh, from the same window and large enough to hold `region`.
pub fn take_prefetch(now_fg: isize, region: (i32, i32, i32, i32)) -> Option<Arc<image::RgbaImage>> {
    let p = PREFETCH.lock().ok()?.take()?;
    let (x, y, w, h) = region;
    let fits = x >= 0 && y >= 0 && w > 0 && h > 0 && (x + w) as u32 <= p.frame.width() && (y + h) as u32 <= p.frame.height();
    (fits && prefetch_usable(p.at.elapsed(), PREFETCH_TTL, p.foreground, now_fg)).then_some(p.frame)
}

/// The foreground window handle (0 when unknown).
pub fn foreground_id() -> isize {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: GetForegroundWindow takes no arguments.
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

/// Wake fired: grab a speculative frame in the background. Off with `screenPrefetch` = false, in privacy mode
/// (`localSttOnly`), during a meeting, or when no Gemini key could use it.
pub fn prefetch_on_wake<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    #[cfg(target_os = "windows")]
    {
        use tauri::Manager;
        if !crate::commands::read_screen_prefetch(app)
            || crate::commands::read_local_stt_only(app)
            || crate::commands::read_api_key(app, "gemini").is_empty()
            || prefetch_fresh(Duration::from_secs(3))
        {
            return;
        }
        if app
            .try_state::<Arc<crate::meeting_detect::MeetingState>>()
            .map(|m| m.should_suppress_tts())
            .unwrap_or(false)
        {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let fg = foreground_id();
            let Some((sw, sh)) = crate::screen::primary_monitor_size() else { return };
            let excluded = crate::stage::set_capture_excluded(&app, true);
            if excluded {
                tokio::time::sleep(Duration::from_millis(EXCLUDE_SETTLE_MS)).await;
            }
            let img = tokio::task::spawn_blocking(move || crate::vision::capture_region_rgba(0, 0, sw, sh)).await.ok().flatten();
            if excluded {
                crate::stage::set_capture_excluded(&app, false);
            }
            if let Some(img) = img {
                store_prefetch(img, fg);
            }
        });
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
    }
}

// ─── The streamed call ─────────────────────────────────────────────────

/// What a streamed run produced so far.
#[derive(Default)]
pub struct QuickRun {
    /// Every text piece, joined.
    pub raw: String,
    /// Clauses handed to speech.
    pub clauses: Vec<String>,
    pub request_sent: Option<Instant>,
    pub first_token: Option<Instant>,
    pub model: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFail {
    Quota,
    Rejected,
    Busy,
    Offline,
    Miss,
}

#[derive(Debug, PartialEq, Eq)]
pub enum QuickEnd {
    /// The stream finished and text was spoken.
    Done,
    /// Cancelled, or the speaker went away.
    Stopped,
    /// Failed. `spoke` says whether any clause had already been sent (then there is no fallback).
    Failed { why: QuickFail, spoke: bool },
}

enum Step {
    Done,
    Stopped,
    /// Failed before any text: try the next model.
    Retry,
    /// Failed after text: keep what was said.
    Broke,
}

/// Send the SSE body's text to the splitter and the clauses to `tx`. `first` is a chunk already read from `resp`
/// (the race in `stream_ladder` reads one to pick the winner). Split from the request so tests can drive it.
async fn consume(
    mut resp: reqwest::Response,
    first: Vec<u8>,
    stop: &AtomicBool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    run: &mut QuickRun,
) -> Step {
    let mut sse = SseBuffer::default();
    let mut splitter = ClauseSplitter::new();
    let mut carry: Vec<u8> = Vec::new();
    let first_deadline = Instant::now() + FIRST_TEXT_TIMEOUT;
    let mut pending = Some(first).filter(|f| !f.is_empty());
    loop {
        let bytes = if let Some(b) = pending.take() {
            b
        } else {
            let wait = if run.raw.is_empty() { first_deadline.saturating_duration_since(Instant::now()) } else { IDLE_TIMEOUT };
            let started = Instant::now();
            let chunk = {
                let mut fut = Box::pin(resp.chunk());
                loop {
                    tokio::select! {
                        r = &mut fut => break Some(r),
                        _ = tokio::time::sleep(Duration::from_millis(80)) => {
                            if stop.load(Ordering::SeqCst) { return Step::Stopped; }
                            if started.elapsed() >= wait { break None; }
                        }
                    }
                }
            };
            match chunk {
                None | Some(Err(_)) => return if run.clauses.is_empty() && run.raw.is_empty() { Step::Retry } else { Step::Broke },
                Some(Ok(None)) => break,
                Some(Ok(Some(b))) => b.to_vec(),
            }
        };
        carry.extend_from_slice(&bytes);
        let valid = match std::str::from_utf8(&carry) {
            Ok(s) => s.len(),
            Err(e) => e.valid_up_to(),
        };
        let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
        carry.drain(..valid);
        for payload in sse.push(&text) {
            let Some(piece) = gemini_delta(&payload) else { continue };
            if run.first_token.is_none() {
                run.first_token = Some(Instant::now());
            }
            run.raw.push_str(&piece);
            for clause in splitter.push(&piece) {
                run.clauses.push(clause.clone());
                if tx.send(clause).is_err() {
                    return Step::Stopped;
                }
            }
        }
        if stop.load(Ordering::SeqCst) {
            return Step::Stopped;
        }
    }
    if let Some(last) = splitter.finish() {
        run.clauses.push(last.clone());
        if tx.send(last).is_err() {
            return Step::Stopped;
        }
    }
    if run.clauses.is_empty() {
        Step::Retry
    } else {
        Step::Done
    }
}

/// If the model being waited on has sent nothing after this long, the next model is asked the same question and
/// the first to answer is used. Measured 2026-12-04 on a free key: first token 1.7-4.3 s for the same request on
/// the same model, so a single model's slow turn is common; the backup costs one extra request only on those turns.
pub const HEDGE_AFTER: Duration = Duration::from_millis(2500);
/// No new model is started after this long since the first request: the caller then answers from local OCR.
pub const LADDER_BUDGET: Duration = Duration::from_secs(9);

/// Why one model gave no stream. Kept apart from `LadderCounts` so two requests can run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenFail {
    Net,
    Auth,
    Quota,
    Busy,
    NotFound,
    Other,
}

/// Open one model's stream and read its first chunk (so the race can tell who answered first). Steps down
/// THINKING_ORDER on a bare HTTP 400 (the lite models refuse `thinkingBudget: 0` without saying why).
#[allow(clippy::too_many_arguments)]
async fn open_stream(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    model: String,
    prompt: &str,
    b64: &str,
    usage_dir: &std::path::Path,
) -> Result<(reqwest::Response, Vec<u8>), OpenFail> {
    use crate::vision::{apply_rate_limit, classify_429};
    let mut thinking_at = 0usize;
    loop {
        let body = request_body(prompt, b64, THINKING_ORDER[thinking_at]);
        let sent = tokio::time::timeout(
            FIRST_TEXT_TIMEOUT,
            client.post(stream_url(base, &model)).header("x-goog-api-key", key).json(&body).send(),
        )
        .await;
        let mut r = match sent {
            Err(_) | Ok(Err(_)) => return Err(OpenFail::Net),
            Ok(Ok(r)) => r,
        };
        let status = r.status().as_u16();
        if (200..300).contains(&status) {
            return match tokio::time::timeout(FIRST_TEXT_TIMEOUT, r.chunk()).await {
                Ok(Ok(Some(b))) => Ok((r, b.to_vec())),
                // headers came, but the body ended or stalled before any data
                Ok(Ok(None)) => Err(OpenFail::Other),
                Ok(Err(_)) | Err(_) => Err(OpenFail::Net),
            };
        }
        let text = r.text().await.unwrap_or_default();
        let fail = match status {
            // A bad key is also a 400 on this API: no point trying other thinking settings.
            400 if is_key_error(&text) => OpenFail::Auth,
            400 if thinking_at + 1 < THINKING_ORDER.len() => {
                thinking_at += 1;
                continue;
            }
            429 => {
                apply_rate_limit(usage_dir, "gemini", classify_429(&text));
                OpenFail::Quota
            }
            401 | 403 => OpenFail::Auth,
            404 => OpenFail::NotFound,
            500..=599 => OpenFail::Busy,
            _ => OpenFail::Other,
        };
        tracing::warn!("screen_quick: {model} HTTP {status}");
        return Err(fail);
    }
}

/// Resolves once `stop` is set (polled every 80 ms).
async fn stopped(stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

type Opened = Result<(reqwest::Response, Vec<u8>), OpenFail>;

/// Walk the model ladder with the streamed call. Each model gets `HEDGE_AFTER` to start answering before the next
/// model is asked too; the first stream to send data wins and the other request is dropped. A model is only
/// abandoned before any text arrived, and no new model starts after `LADDER_BUDGET`. Counts one use on the quota
/// ledger when a model answered. `base` is the API root (tests pass a local server).
#[allow(clippy::too_many_arguments)]
pub async fn stream_ladder(
    client: &reqwest::Client,
    base: &str,
    key: &str,
    models: &[String],
    prompt: &str,
    b64: &str,
    usage_dir: &std::path::Path,
    stop: &AtomicBool,
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    run: &mut QuickRun,
) -> QuickEnd {
    use crate::vision::{ladder_outcome, JsonStep, LadderCounts};
    let mut counts = LadderCounts::default();
    let tally = |f: OpenFail, counts: &mut LadderCounts| match f {
        OpenFail::Net => counts.n_net += 1,
        OpenFail::Auth => counts.n_auth += 1,
        OpenFail::Quota => counts.n_429 += 1,
        OpenFail::Busy => counts.n_5xx += 1,
        OpenFail::NotFound => {}
        OpenFail::Other => counts.n_other += 1,
    };
    let open = |m: String| open_stream(client, base, key, m, prompt, b64, usage_dir);
    let started = Instant::now();
    run.request_sent = Some(started);
    let mut next = 0usize;
    while next < models.len() {
        if stop.load(Ordering::SeqCst) {
            return QuickEnd::Stopped;
        }
        if started.elapsed() >= LADDER_BUDGET {
            tracing::warn!("screen_quick: no answer within {:?}, giving up", LADDER_BUDGET);
            counts.n_5xx += 1; // too slow is "busy": the caller answers from OCR, not another Gemini call
            break;
        }
        let a_model = models[next].clone();
        next += 1;
        let mut a = Box::pin(open(a_model.clone()));
        // Wait for model A alone, up to HEDGE_AFTER.
        let early: Option<Opened> = tokio::select! {
            r = &mut a => Some(r),
            _ = tokio::time::sleep(HEDGE_AFTER) => None,
            _ = stopped(stop) => return QuickEnd::Stopped,
        };
        let (winner, opened): (String, Opened) = match early {
            Some(r) => (a_model, r),
            None if next < models.len() => {
                // A is slow: ask B too and take whichever sends data first.
                let b_model = models[next].clone();
                next += 1;
                tracing::info!("screen_quick: {a_model} slow after {:?}, also asking {b_model}", HEDGE_AFTER);
                let mut b = Box::pin(open(b_model.clone()));
                let first: (bool, Opened) = tokio::select! {
                    r = &mut a => (true, r),
                    r = &mut b => (false, r),
                    _ = stopped(stop) => return QuickEnd::Stopped,
                };
                match first {
                    (is_a, Ok(s)) => (if is_a { a_model } else { b_model }, Ok(s)),
                    // the first to finish failed: wait for the other one
                    (true, Err(f)) => {
                        tally(f, &mut counts);
                        let r = tokio::select! { r = &mut b => r, _ = stopped(stop) => return QuickEnd::Stopped };
                        (b_model, r)
                    }
                    (false, Err(f)) => {
                        tally(f, &mut counts);
                        let r = tokio::select! { r = &mut a => r, _ = stopped(stop) => return QuickEnd::Stopped };
                        (a_model, r)
                    }
                }
            }
            None => {
                let r = tokio::select! { r = &mut a => r, _ = stopped(stop) => return QuickEnd::Stopped };
                (a_model, r)
            }
        };
        let (resp, first) = match opened {
            Ok(s) => s,
            Err(f) => {
                tally(f, &mut counts);
                tracing::warn!("screen_quick: {winner} gave no stream, trying the next model");
                continue;
            }
        };
        run.model = winner.clone();
        match consume(resp, first, stop, tx, run).await {
            Step::Done => {
                crate::vision::record_use(usage_dir, "gemini");
                return QuickEnd::Done;
            }
            Step::Stopped => {
                if !run.raw.is_empty() {
                    crate::vision::record_use(usage_dir, "gemini");
                }
                return QuickEnd::Stopped;
            }
            Step::Broke => {
                crate::vision::record_use(usage_dir, "gemini");
                return QuickEnd::Done; // keep what was said
            }
            Step::Retry => {
                counts.n_other += 1;
                tracing::warn!("screen_quick: {winner} gave no text, trying the next model");
            }
        }
    }
    let why = match ladder_outcome::<()>(counts) {
        JsonStep::Quota => QuickFail::Quota,
        JsonStep::Rejected => QuickFail::Rejected,
        JsonStep::Busy => QuickFail::Busy,
        JsonStep::Offline => QuickFail::Offline,
        _ => QuickFail::Miss,
    };
    QuickEnd::Failed { why, spoke: !run.clauses.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_analyse_goes_fast_and_walk_me_through_keeps_the_tour() {
        for p in ["analyse my screen", "analyze my screen", "what's on my screen", "explain this page", "describe what I see"] {
            let narrated = crate::screen_tour::wants_narrated_tour(p);
            assert_eq!(route(p, true, true, narrated), ScreenRoute::Quick, "{p}");
        }
        for p in [
            "walk me through my screen",
            "analyse my screen and show me each part",
            "give me a tour of my screen",
            "explain my screen step by step",
        ] {
            let narrated = crate::screen_tour::wants_narrated_tour(p);
            assert_eq!(route(p, true, true, narrated), ScreenRoute::Tour, "{p}");
        }
        // "detour"/"contour" are not a tour request
        assert!(!wants_walkthrough("analyse the contour map on my screen"));
    }

    #[test]
    fn the_switches_and_non_visual_prompts_pick_the_old_paths() {
        assert_eq!(route("analyse my screen", true, false, true), ScreenRoute::Tour);
        assert_eq!(route("analyse my screen", false, true, true), ScreenRoute::Legacy);
        assert_eq!(route("read my screen", true, true, false), ScreenRoute::Legacy);
    }

    #[test]
    fn the_body_has_the_image_the_token_cap_and_thinking_off() {
        let b = request_body("hello", "QUJD", Thinking::Minimal);
        let parts = &b["contents"][0]["parts"];
        assert_eq!(parts[0]["inline_data"]["mime_type"], "image/jpeg");
        assert_eq!(parts[0]["inline_data"]["data"], "QUJD");
        assert_eq!(parts[1]["text"], "hello");
        assert_eq!(b["generationConfig"]["maxOutputTokens"], 256);
        assert_eq!(b["generationConfig"]["thinkingConfig"]["thinkingLevel"], "minimal");
        assert_eq!(request_body("h", "x", Thinking::BudgetZero)["generationConfig"]["thinkingConfig"]["thinkingBudget"], 0);
        assert!(request_body("h", "x", Thinking::Default)["generationConfig"].get("thinkingConfig").is_none());
        // fastest measured model first; a chosen model goes in front without duplicates
        assert_eq!(quick_model_ladder(None)[0], "gemini-flash-lite-latest");
        assert_eq!(
            quick_model_ladder(Some("gemini-3.5-flash")),
            vec!["gemini-3.5-flash", "gemini-flash-lite-latest", "gemini-3.1-flash-lite", "gemini-3.5-flash-lite"]
        );
        assert!(is_key_error(r#"{"details":[{"reason":"API_KEY_INVALID"}]}"#) && !is_key_error("Request contains an invalid argument."));
        assert!(stream_url(GEMINI_BASE, "m").ends_with("/models/m:streamGenerateContent?alt=sse"));
    }

    #[test]
    fn the_prompt_carries_the_question_and_the_target() {
        let p = build_prompt("what's on my screen", "- App: chrome.exe\n- Window / tab title: Rust docs");
        assert!(p.contains("\"what's on my screen\"") && p.contains("chrome.exe") && p.contains("Rust docs"));
    }

    #[test]
    fn sse_chunks_become_text_and_clauses() {
        let mut sse = SseBuffer::default();
        let mut sp = ClauseSplitter::new();
        let chunk = |t: &str| format!("data: {}\r\n\r\n", serde_json::json!({"candidates":[{"content":{"parts":[{"text":t}]}}]}));
        let mut clauses = Vec::new();
        let mut raw = String::new();
        for c in [chunk("This is a code editor "), chunk("showing a Rust file. "), chunk("It has one error.")] {
            for payload in sse.push(&c) {
                let piece = gemini_delta(&payload).unwrap();
                raw.push_str(&piece);
                clauses.extend(sp.push(&piece));
            }
        }
        clauses.extend(sp.finish());
        assert_eq!(raw, "This is a code editor showing a Rust file. It has one error.");
        assert_eq!(clauses, vec!["This is a code editor showing a Rust file.", "It has one error."]);
        // a thought part is not spoken
        assert_eq!(gemini_delta(r#"{"candidates":[{"content":{"parts":[{"text":"hmm","thought":true}]}}]}"#), None);
    }

    #[test]
    fn jpeg_size_is_capped_on_the_long_side() {
        assert_eq!(scaled_size(2560, 1440, 1280), (1280, 720));
        assert_eq!(scaled_size(800, 600, 1280), (800, 600));
        let img = image::RgbaImage::from_pixel(2000, 1000, image::Rgba([10, 20, 30, 255]));
        assert!(encode_jpeg_base64(&img, QUICK_LONG_SIDE, QUICK_JPEG_QUALITY).unwrap().len() > 100);
    }

    #[test]
    fn the_prefetch_slot_expires_and_needs_the_same_window() {
        let ttl = Duration::from_secs(10);
        assert!(prefetch_usable(Duration::from_secs(9), ttl, 5, 5));
        assert!(!prefetch_usable(Duration::from_secs(10), ttl, 5, 5));
        assert!(!prefetch_usable(Duration::from_secs(1), ttl, 5, 6));
        assert!(!prefetch_usable(Duration::from_secs(1), ttl, 0, 0));
    }

    #[test]
    fn the_slot_is_single_use_and_checks_the_region() {
        clear_prefetch();
        store_prefetch(image::RgbaImage::new(100, 80), 7);
        assert!(take_prefetch(7, (0, 0, 101, 80)).is_none()); // taken (and refused): the slot is empty now
        store_prefetch(image::RgbaImage::new(100, 80), 7);
        assert!(take_prefetch(8, (0, 0, 50, 50)).is_none()); // another window
        store_prefetch(image::RgbaImage::new(100, 80), 7);
        assert!(take_prefetch(7, (10, 10, 50, 50)).is_some());
        assert!(take_prefetch(7, (10, 10, 50, 50)).is_none());
        // an old frame is refused
        store_prefetch(image::RgbaImage::new(10, 10), 7);
        if let Ok(mut g) = PREFETCH.lock() {
            g.as_mut().unwrap().at = Instant::now() - Duration::from_secs(11);
        }
        assert!(take_prefetch(7, (0, 0, 10, 10)).is_none());
    }

    #[test]
    fn the_screen_line_lists_only_the_steps_that_happened() {
        let mut t = ScreenTimings::new(Instant::now(), Some(310));
        t.probe = Some(90);
        t.first_clause = Some(1200);
        t.frame = "prefetch";
        let l = t.line();
        assert!(l.starts_with("[SCREEN] probe 90ms"), "{l}");
        assert!(l.contains("first_clause 1200ms") && l.contains("frame prefetch") && l.contains("after_speech 310ms"));
        assert!(!l.contains("capture"));
    }

    // ── mock server ────────────────────────────────────────────────────

    /// Answers each request with the next canned (status, body pieces); records the raw requests.
    async fn mock(replies: Vec<(&'static str, Vec<Vec<u8>>)>) -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            for (status, pieces) in replies {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut data = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    data.extend_from_slice(&buf[..n]);
                    let s = String::from_utf8_lossy(&data).to_string();
                    if n == 0 {
                        break;
                    }
                    if let Some(i) = s.find("\r\n\r\n") {
                        let cl = s[..i].to_lowercase().split("content-length:").nth(1).and_then(|v| v.lines().next()?.trim().parse::<usize>().ok()).unwrap_or(0);
                        if data.len() >= i + 4 + cl {
                            break;
                        }
                    }
                }
                log.lock().unwrap().push(String::from_utf8_lossy(&data).to_string());
                let head = format!("HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
                let _ = sock.write_all(head.as_bytes()).await;
                for p in pieces {
                    let _ = sock.write_all(format!("{:x}\r\n", p.len()).as_bytes()).await;
                    let _ = sock.write_all(&p).await;
                    let _ = sock.write_all(b"\r\n").await;
                    let _ = sock.flush().await;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                let _ = sock.write_all(b"0\r\n\r\n").await;
            }
        });
        (format!("http://{addr}"), seen)
    }

    fn sse(t: &str) -> Vec<u8> {
        format!("data: {}\n\n", serde_json::json!({"candidates":[{"content":{"parts":[{"text":t}]}}]})).into_bytes()
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("nexus_sq_{name}_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    async fn run_ladder(base: &str, models: &[&str], dir: &std::path::Path, stop: &AtomicBool) -> (QuickEnd, QuickRun, Vec<String>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut run = QuickRun::default();
        let models: Vec<String> = models.iter().map(|s| s.to_string()).collect();
        let end = stream_ladder(&reqwest::Client::new(), base, "KEY", &models, "p", "QUJD", dir, stop, &tx, &mut run).await;
        drop(tx);
        let mut got = Vec::new();
        while let Some(c) = rx.recv().await {
            got.push(c);
        }
        (end, run, got)
    }

    #[tokio::test]
    async fn a_streamed_screen_answer_speaks_clauses_and_sends_the_right_request() {
        let (base, seen) = mock(vec![("200 OK", vec![sse("It is a code editor "), sse("with a Rust file open. "), sse("One error shows.")])]).await;
        let dir = tmp("ok");
        let (end, run, got) = run_ladder(&base, &["m1"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Done);
        assert_eq!(got, vec!["It is a code editor with a Rust file open.", "One error shows."]);
        assert!(run.first_token.is_some() && run.request_sent.is_some() && run.model == "m1");
        let req = seen.lock().unwrap()[0].clone();
        assert!(req.starts_with("POST /models/m1:streamGenerateContent?alt=sse"), "{req}");
        assert!(req.to_lowercase().contains("x-goog-api-key: key"));
        assert!(req.contains("\"thinkingLevel\":\"minimal\"") && req.contains("image/jpeg"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_next_model_is_tried_only_before_any_text() {
        let (base, seen) = mock(vec![("503 Service Unavailable", vec![b"busy".to_vec()]), ("200 OK", vec![sse("Fine. "), sse("Done here.")])]).await;
        let dir = tmp("ladder");
        let (end, run, got) = run_ladder(&base, &["a", "b"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Done);
        assert_eq!(run.model, "b");
        assert_eq!(got.len(), 2);
        assert_eq!(seen.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_refused_thinking_config_steps_down_to_the_next_setting() {
        // the real lite models answer a setting they don't take with a bare 400 that never says "thinking"
        let bare = br#"{"error":{"code":400,"message":"Request contains an invalid argument.","status":"INVALID_ARGUMENT"}}"#;
        let (base, seen) = mock(vec![
            ("400 Bad Request", vec![bare.to_vec()]),
            ("400 Bad Request", vec![bare.to_vec()]),
            ("200 OK", vec![sse("Works now.")]),
        ])
        .await;
        let dir = tmp("think");
        let (end, run, _) = run_ladder(&base, &["m"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Done);
        assert_eq!(run.model, "m");
        let reqs = seen.lock().unwrap().clone();
        assert_eq!(reqs.len(), 3);
        assert!(reqs[0].contains("thinkingLevel"));
        assert!(reqs[1].contains("\"thinkingBudget\":0"));
        assert!(!reqs[2].contains("thinkingConfig"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_bad_key_400_is_not_retried_with_other_thinking_settings() {
        let bad = br#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]}}"#;
        let (base, seen) = mock(vec![("400 Bad Request", vec![bad.to_vec()])]).await;
        let dir = tmp("badkey");
        let (end, _, _) = run_ladder(&base, &["m"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Failed { why: QuickFail::Rejected, spoke: false });
        assert_eq!(seen.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn every_model_failing_before_text_reports_the_cause() {
        let (base, _) = mock(vec![("403 Forbidden", vec![b"no".to_vec()])]).await;
        let dir = tmp("auth");
        let (end, _, got) = run_ladder(&base, &["m"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Failed { why: QuickFail::Rejected, spoke: false });
        assert!(got.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_cancelled_turn_stops_the_stream() {
        let (base, _) = mock(vec![("200 OK", vec![sse("One. "), sse("Two. ")])]).await;
        let dir = tmp("stop");
        let (end, _, _) = run_ladder(&base, &["m"], &dir, &AtomicBool::new(true)).await;
        assert_eq!(end, QuickEnd::Stopped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A server that answers each model (by URL path) after its own delay, several connections at once.
    async fn mock_by_model(
        routes: Vec<(&'static str, u64, &'static str, Vec<Vec<u8>>)>,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let routes = Arc::new(routes);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let (log, routes) = (log.clone(), routes.clone());
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buf = [0u8; 8192];
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        data.extend_from_slice(&buf[..n]);
                        let s = String::from_utf8_lossy(&data).to_string();
                        if n == 0 {
                            break;
                        }
                        if let Some(i) = s.find("\r\n\r\n") {
                            let cl = s[..i].to_lowercase().split("content-length:").nth(1).and_then(|v| v.lines().next()?.trim().parse::<usize>().ok()).unwrap_or(0);
                            if data.len() >= i + 4 + cl {
                                break;
                            }
                        }
                    }
                    let req = String::from_utf8_lossy(&data).to_string();
                    let line = req.lines().next().unwrap_or("").to_string();
                    log.lock().unwrap().push(line.clone());
                    let Some((_, delay, status, pieces)) = routes.iter().find(|(m, ..)| line.contains(&format!("/models/{m}:"))) else { return };
                    tokio::time::sleep(Duration::from_millis(*delay)).await;
                    let head = format!("HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
                    if sock.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }
                    for p in pieces {
                        let _ = sock.write_all(format!("{:x}\r\n", p.len()).as_bytes()).await;
                        let _ = sock.write_all(p).await;
                        let _ = sock.write_all(b"\r\n").await;
                        let _ = sock.flush().await;
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    let _ = sock.write_all(b"0\r\n\r\n").await;
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    #[tokio::test]
    async fn a_slow_model_is_raced_by_the_next_one_and_the_first_to_answer_wins() {
        // "slow" answers after 5 s (past HEDGE_AFTER); "quick" answers at once once asked.
        let (base, seen) = mock_by_model(vec![
            ("slow", 5_000, "200 OK", vec![sse("From the slow one.")]),
            ("quick", 0, "200 OK", vec![sse("From the quick one. "), sse("Second clause.")]),
        ])
        .await;
        let dir = tmp("hedge");
        let t = Instant::now();
        let (end, run, got) = run_ladder(&base, &["slow", "quick"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Done);
        assert_eq!(run.model, "quick");
        assert_eq!(got, vec!["From the quick one.", "Second clause."]);
        let ms = t.elapsed().as_millis() as u64;
        assert!(ms >= HEDGE_AFTER.as_millis() as u64 && ms < 4_500, "took {ms} ms");
        assert_eq!(seen.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_fast_first_model_never_starts_a_backup_request() {
        let (base, seen) = mock_by_model(vec![
            ("a", 0, "200 OK", vec![sse("Answer A.")]),
            ("b", 0, "200 OK", vec![sse("Answer B.")]),
        ])
        .await;
        let dir = tmp("nohedge");
        let (end, run, _) = run_ladder(&base, &["a", "b"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Done);
        assert_eq!(run.model, "a");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(seen.lock().unwrap().len(), 1, "no extra request on a quick turn");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn when_the_backup_fails_the_slow_model_is_still_used() {
        let (base, _) = mock_by_model(vec![
            ("slow", 3_200, "200 OK", vec![sse("Slow but fine.")]),
            ("broken", 0, "503 Service Unavailable", vec![b"busy".to_vec()]),
        ])
        .await;
        let dir = tmp("hedgefail");
        let (end, run, got) = run_ladder(&base, &["slow", "broken"], &dir, &AtomicBool::new(false)).await;
        assert_eq!(end, QuickEnd::Done);
        assert_eq!(run.model, "slow");
        assert_eq!(got, vec!["Slow but fine."]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_cancel_during_the_race_stops_at_once() {
        let (base, _) = mock_by_model(vec![("slow", 5_000, "200 OK", vec![sse("Late.")])]).await;
        let dir = tmp("hedgestop");
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            s2.store(true, Ordering::SeqCst);
        });
        let t = Instant::now();
        let (end, _, got) = run_ladder(&base, &["slow"], &dir, &stop).await;
        assert_eq!(end, QuickEnd::Stopped);
        assert!(got.is_empty());
        assert!(t.elapsed() < Duration::from_millis(1_500), "stopped late: {:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Real-API smoke test (ignored): `NEXUS_REAL_KEYRING=1 cargo test --lib screen_quick_smoke -- --ignored --nocapture --test-threads=1`.
/// Never prints the key; prints only the first ~80 characters of the answer.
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

    #[tokio::test]
    #[ignore = "live: uses the owner's Gemini key, the screen and the network"]
    async fn screen_quick_smoke_real_ladder() {
        let key = real_key();
        if key.is_empty() {
            println!("SKIP: no Gemini key reachable (set NEXUS_REAL_KEYRING=1)");
            return;
        }
        let (mw, mh) = crate::screen::primary_monitor_size().expect("monitor size");
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).build().unwrap();
        let models = quick_model_ladder(None);
        println!("ladder: {models:?}");
        let dir = std::env::temp_dir().join(format!("nexus-sq-smoke-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        for run_no in 1..=std::env::var("SQ_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(3) {
            let t0 = Instant::now();
            let img = crate::vision::capture_region_rgba(0, 0, mw, mh).expect("capture");
            let cap_ms = t0.elapsed().as_millis();
            let t1 = Instant::now();
            let b64 = encode_jpeg_base64(&img, QUICK_LONG_SIDE, QUICK_JPEG_QUALITY).expect("encode");
            let enc_ms = t1.elapsed().as_millis();
            let prompt = build_prompt("analyse my screen", "");
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            let stop = AtomicBool::new(false);
            let mut run = QuickRun::default();
            let collector = async {
                let mut clauses: Vec<(Instant, String)> = Vec::new();
                while let Some(c) = rx.recv().await {
                    clauses.push((Instant::now(), c));
                }
                clauses
            };
            let ladder = async {
                let end = stream_ladder(&client, GEMINI_BASE, &key, &models, &prompt, &b64, &dir, &stop, &tx, &mut run).await;
                drop(tx);
                end
            };
            let (end, clauses) = tokio::join!(ladder, collector);
            let total = run.request_sent.map(|s| s.elapsed().as_millis()).unwrap_or(0);
            let sent = run.request_sent;
            let ms = |t: Option<Instant>| match (t, sent) {
                (Some(t), Some(s)) => t.duration_since(s).as_millis().to_string(),
                _ => "-".into(),
            };
            let first_clause = clauses.first().map(|(t, _)| *t);
            let head: String = run.raw.chars().take(80).collect();
            println!(
                "RUN {run_no}: capture {cap_ms}ms encode {enc_ms}ms ({} KB b64) | first_token {}ms | first_clause {}ms | total {}ms | model {} | clauses {} | end {:?} | head {:?}",
                b64.len() / 1024, ms(run.first_token), ms(first_clause), total, run.model, clauses.len(), end, head
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Why a model gives no text: HTTP status and a short, key-redacted error per model, plus which
    /// flash models the key can see. Text-only request (no image), 16 output tokens.
    #[tokio::test]
    #[ignore = "live: uses the owner's Gemini key and the network"]
    async fn screen_quick_smoke_model_status() {
        let key = real_key();
        if key.is_empty() {
            println!("SKIP: no Gemini key reachable (set NEXUS_REAL_KEYRING=1)");
            return;
        }
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).build().unwrap();
        let clip = |s: &str| -> String { s.replace(&key, "***").chars().take(220).collect::<String>().replace('\n', " ") };
        match client.get(format!("{GEMINI_BASE}/models?pageSize=200")).header("x-goog-api-key", &key).send().await {
            Ok(r) => {
                let status = r.status().as_u16();
                let v: serde_json::Value = r.json().await.unwrap_or_default();
                let names: Vec<String> = v["models"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter(|m| {
                                m["supportedGenerationMethods"]
                                    .as_array()
                                    .map_or(false, |g| g.iter().any(|x| x == "generateContent" || x == "bidiGenerateContent"))
                            })
                            .filter_map(|m| m["name"].as_str().map(|n| n.trim_start_matches("models/").to_string()))
                            .filter(|n| n.contains("flash") || n.contains("live"))
                            .collect()
                    })
                    .unwrap_or_default();
                println!("MODELS HTTP {status}: {names:?}");
            }
            Err(e) => println!("MODELS error: {}", clip(&e.to_string())),
        }
        let models: Vec<String> = std::env::var("SQ_MODELS")
            .map(|s| s.split(',').map(str::to_string).collect())
            .unwrap_or_else(|_| quick_model_ladder(None));
        // SQ_THINK: comma list of thinkingConfig JSONs to try ("none" = no thinkingConfig).
        let variants: Vec<String> = std::env::var("SQ_THINK")
            .map(|s| s.split(';').map(str::to_string).collect())
            .unwrap_or_else(|_| vec![r#"{"thinkingBudget":0}"#.into(), "none".into()]);
        for model in &models {
            for variant in &variants {
                let mut body = request_body("x", "", Thinking::Default);
                body["contents"][0]["parts"] = serde_json::json!([{ "text": "Say hello in three words." }]);
                body["generationConfig"]["maxOutputTokens"] = serde_json::json!(16);
                if variant != "none" {
                    body["generationConfig"]["thinkingConfig"] = serde_json::from_str(variant).unwrap();
                }
                let thinking_off = variant;
                let t = Instant::now();
                match client.post(stream_url(GEMINI_BASE, model)).header("x-goog-api-key", &key).json(&body).send().await {
                    Ok(r) => {
                        let status = r.status().as_u16();
                        let text = r.text().await.unwrap_or_default();
                        let got: String =
                            text.lines().filter_map(|l| l.strip_prefix("data: ")).filter_map(gemini_delta).collect();
                        println!(
                            "{model} thinking_off={thinking_off}: HTTP {status} in {}ms | text {:?} | body {}",
                            t.elapsed().as_millis(),
                            got,
                            if got.is_empty() { clip(&text) } else { String::new() }
                        );
                    }
                    Err(e) => println!("{model}: error {}", clip(&e.to_string())),
                }
            }
        }
    }

    /// Image latency matrix on ONE captured frame: model x long side x thinking. Prints first-token ms and the
    /// usage counts from the last chunk (prompt / thoughts / output tokens). SQ_COMBOS = "model|side|think;..."
    /// with think = minimal | budget0 | default.
    #[tokio::test]
    #[ignore = "live: uses the owner's Gemini key, the screen and the network"]
    async fn screen_quick_smoke_image_matrix() {
        let key = real_key();
        if key.is_empty() {
            println!("SKIP: no Gemini key reachable (set NEXUS_REAL_KEYRING=1)");
            return;
        }
        let combos = std::env::var("SQ_COMBOS").unwrap_or_else(|_| {
            "gemini-flash-lite-latest|1280|minimal;gemini-flash-lite-latest|768|minimal;gemini-flash-lite-latest|1280|default;gemini-3.5-flash|1280|budget0;gemini-3.5-flash|768|budget0".into()
        });
        let (mw, mh) = crate::screen::primary_monitor_size().expect("monitor size");
        let img = crate::vision::capture_region_rgba(0, 0, mw, mh).expect("capture");
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).build().unwrap();
        let prompt = build_prompt("analyse my screen", "");
        for combo in combos.split(';') {
            let f: Vec<&str> = combo.split('|').collect();
            let (model, side, think) = (f[0], f[1].parse::<u32>().unwrap(), f[2]);
            let thinking = match think {
                "minimal" => Thinking::Minimal,
                "budget0" => Thinking::BudgetZero,
                _ => Thinking::Default,
            };
            let b64 = encode_jpeg_base64(&img, side, QUICK_JPEG_QUALITY).expect("encode");
            let body = request_body(&prompt, &b64, thinking);
            let t = Instant::now();
            let r = client.post(stream_url(GEMINI_BASE, model)).header("x-goog-api-key", &key).json(&body).send().await;
            let Ok(mut r) = r else {
                println!("{combo}: network error");
                continue;
            };
            let status = r.status().as_u16();
            let headers_ms = t.elapsed().as_millis();
            let mut first_ms: Option<u128> = None;
            let mut sse = SseBuffer::default();
            let mut last_usage = serde_json::Value::Null;
            let mut text = String::new();
            let mut err = String::new();
            while let Ok(Some(chunk)) = r.chunk().await {
                let s = String::from_utf8_lossy(&chunk).into_owned();
                if status != 200 {
                    err.push_str(&s);
                    continue;
                }
                for payload in sse.push(&s) {
                    if let Some(piece) = gemini_delta(&payload) {
                        if first_ms.is_none() && !piece.trim().is_empty() {
                            first_ms = Some(t.elapsed().as_millis());
                        }
                        text.push_str(&piece);
                    }
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload) {
                        if !v["usageMetadata"].is_null() {
                            last_usage = v["usageMetadata"].clone();
                        }
                    }
                }
            }
            let u = |k: &str| last_usage[k].as_u64().map(|n| n.to_string()).unwrap_or("-".into());
            println!(
                "{combo}: HTTP {status} | {} KB | headers {headers_ms}ms | first_token {}ms | total {}ms | tokens prompt {} thoughts {} out {} | {}",
                b64.len() / 1024,
                first_ms.map(|m| m.to_string()).unwrap_or("-".into()),
                t.elapsed().as_millis(),
                u("promptTokenCount"),
                u("thoughtsTokenCount"),
                u("candidatesTokenCount"),
                if status == 200 { text.chars().take(50).collect::<String>() } else { err.replace(&key, "***").chars().take(160).collect::<String>().replace(char::from(10), " ") }
            );
        }
    }

    /// No network: time capture + the 1280 px q80 JPEG encode, 5 times. Run in release to see the real cost.
    #[test]
    #[ignore = "bench: reads the screen"]
    fn screen_quick_encode_bench() {
        let (mw, mh) = crate::screen::primary_monitor_size().expect("monitor size");
        for i in 1..=5 {
            let t0 = Instant::now();
            let img = crate::vision::capture_region_rgba(0, 0, mw, mh).expect("capture");
            let cap = t0.elapsed().as_millis();
            let t1 = Instant::now();
            let b64 = encode_jpeg_base64(&img, QUICK_LONG_SIDE, QUICK_JPEG_QUALITY).expect("encode");
            println!("ENCODE {i}: {}x{} capture {cap}ms encode {}ms ({} KB)", img.width(), img.height(), t1.elapsed().as_millis(), b64.len() / 1024);
        }
    }
}
