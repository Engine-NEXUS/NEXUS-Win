//! STT proxy — routes to Groq cloud STT (primary) or local Moonshine (fallback).
//!
//! Primary: Groq Whisper Large v3 Turbo (cloud, ~247ms, $0 free tier)
//! Fallback: Moonshine Small Streaming (local Python sidecar, ~165ms, 7.84% WER)
//!
//! The fallback is used when:
//! - No Groq API key is set in settings
//! - Groq API is unreachable (network error)
//! - Groq rate limit is hit (429)
//! - Groq returns an error
//! - localSttOnly is true (privacy mode — audio never leaves the device)

use std::sync::Arc;
use tauri::State;

static SHARED_STT_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

/// Global shared reqwest client with persistent HTTP/2 connection pooling
/// and TCP keep-alive. Reused across all STT capture turns to eliminate cold
/// TLS handshake latency (~180ms saved per turn).
pub fn shared_client() -> &'static reqwest::Client {
    SHARED_STT_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .tcp_keepalive(std::time::Duration::from_secs(60))
            .build()
            .expect("failed to build shared STT HTTP client")
    })
}

/// Non-blocking wake-time warmup for `shared_client()` (rate-limited by `router::WARM_MIN_GAP_MS`).
/// Opens TLS to Groq on a background task while the user speaks so the first STT upload pays no handshake cost.
pub fn prewarm<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST_STT_WARM_MS: AtomicU64 = AtomicU64::new(0);
    let _ = shared_client();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let last = LAST_STT_WARM_MS.load(Ordering::Relaxed);
    if !crate::router::warm_due(last, now)
        || LAST_STT_WARM_MS
            .compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    let key = crate::commands::read_groq_api_key(app);
    let local_only = crate::commands::read_local_stt_only(app);
    if key.is_empty() || local_only {
        return;
    }
    // The same free request tells whether the key works, so a rejected one is known before the command needs it.
    let app = app.clone();
    tauri::async_runtime::spawn(async move { crate::api_keys::check_saved_key(&app, "groq").await });
}

pub struct SttState {
    /// Reused HTTP client — avoids building a new reqwest::Client per transcription.
    pub client: Arc<reqwest::Client>,
}

impl SttState {
    pub fn new() -> Self {
        Self { client: Arc::new(shared_client().clone()) }
    }
}

const STT_URL: &str = "http://127.0.0.1:39217/transcribe";

/// Turn-packet markers (approach A): which STT path ran + whether the
/// hallucination filter rewrote the text. Written at every branch of
/// `transcribe_audio`/`transcribe_samples`, read once by the Rust capture
/// receiver after each turn. Best-effort diagnostics only — the receiver
/// thread is the sole reader in the capture flow, so no lock needed.
static LAST_STT_PATH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static LAST_FILTER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Path codes: 1 groq · 2 groq-error→local · 3 keyless→local · 4 local-only
/// (privacy) · 5 short-buffer reject · 6 low-energy reject · 7 local error ·
/// 8 deepgram · 9 groq, the smaller model.
pub(crate) fn reset_turn_markers() {
    LAST_STT_PATH.store(0, std::sync::atomic::Ordering::Relaxed);
    LAST_FILTER.store(0, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn last_stt_path_str() -> &'static str {
    match LAST_STT_PATH.load(std::sync::atomic::Ordering::Relaxed) {
        1 => "groq",
        2 => "groq_err_local",
        3 => "keyless_local",
        4 => "local_only",
        5 => "short_reject",
        6 => "energy_reject",
        7 => "local_err",
        8 => "deepgram",
        9 => "groq_turbo",
        _ => "unknown",
    }
}

pub(crate) fn last_filter_str() -> &'static str {
    match LAST_FILTER.load(std::sync::atomic::Ordering::Relaxed) {
        1 => "hallucination",
        2 => "dict_gate",
        3 => "non_ascii",
        4 => "fragment",
        5 => "repeat_loop",
        6 => "cjk",
        7 => "too_short",
        8 => "prompt_echo",
        _ => "none",
    }
}

/// Why `evaluate_transcript` blanked a transcript (codes shared with `last_filter_str`).
const R_PHRASE: u8 = 1;
const R_DICT: u8 = 2;
const R_NON_ASCII: u8 = 3;
const R_FRAGMENT: u8 = 4;
const R_REPEAT: u8 = 5;
const R_CJK: u8 = 6;
const R_SHORT: u8 = 7;
const R_ECHO: u8 = 8;

/// Dictated text is private: while a dictation is being transcribed, log lines show only how long a transcript is.
static PRIVATE_TURNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct PrivateTurn;
impl PrivateTurn {
    fn new() -> Self {
        PRIVATE_TURNS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self
    }
}
impl Drop for PrivateTurn {
    fn drop(&mut self) {
        PRIVATE_TURNS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A transcript as it may be written to a log.
pub(crate) fn loggable(text: &str) -> String {
    if PRIVATE_TURNS.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        format!("<{} chars>", text.chars().count())
    } else {
        text.to_string()
    }
}

fn mark_path(code: u8) {
    LAST_STT_PATH.store(code, std::sync::atomic::Ordering::Relaxed);
}

fn mark_filtered(original: &str, filtered: &str) {
    // `filter_transcript_counted` already stored the specific reason; this only covers a caller
    // that filtered without it (the marker was still "none").
    if filtered != original
        && LAST_FILTER.load(std::sync::atomic::Ordering::Relaxed) == 0
    {
        LAST_FILTER.store(R_PHRASE, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Worst-case Whisper confidence over a turn's segments: (lowest avg_logprob, highest
/// no_speech_prob). `None` when the engine returned no segment metadata.
pub(crate) fn confidence_summary(segments: &[crate::stt_groq::GroqSegment]) -> Option<(f32, f32)> {
    if segments.is_empty() {
        return None;
    }
    let min_lp = segments.iter().map(|s| s.avg_logprob).fold(f32::INFINITY, f32::min);
    let max_ns = segments.iter().map(|s| s.no_speech_prob).fold(f32::NEG_INFINITY, f32::max);
    Some((min_lp, max_ns))
}

/// One `[STT-CONF]` log line per command turn (P0 measurement; opt-in `sttLogConfidence`).
/// Picked up by scripts/run.ps1's catch-all and greppable for threshold selection.
pub(crate) fn format_confidence_line(
    text: &str,
    segments: &[crate::stt_groq::GroqSegment],
    samples: usize,
) -> String {
    let dur = samples as f32 / 16000.0;
    let words = text.split_whitespace().count();
    match confidence_summary(segments) {
        Some((lp, ns)) => format!(
            "[STT-CONF] dur={dur:.2}s words={words} segs={} min_avg_logprob={lp:.3} max_no_speech={ns:.3} text='{}'",
            segments.len(),
            text.trim()
        ),
        None => format!("[STT-CONF] dur={dur:.2}s words={words} segs=0 (no confidence info) text='{}'", text.trim()),
    }
}

/// Minimum audio samples required for transcription (200ms at 16kHz).
pub const MIN_AUDIO_SAMPLES: usize = 3200;

/// Root-mean-square energy floor below which audio is treated as silence / noise.
pub const RMS_ENERGY_FLOOR: f64 = 0.005;

/// Pre-gate decision for raw audio buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPreGate {
    Pass,
    TooShort,
    LowEnergy,
}

/// Compute root-mean-square energy of raw PCM samples.
/// Returns 0.0 for empty buffers and guards against NaN.
pub fn audio_rms(samples: &[i16]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| {
        let f = s as f64 / 32768.0;
        f * f
    }).sum();
    let mean = sum_sq / samples.len() as f64;
    if mean <= 0.0 || mean.is_nan() {
        0.0
    } else {
        mean.sqrt()
    }
}

/// Acoustic pre-gate: drops buffers shorter than 200ms (3200 samples)
/// or with RMS energy under 0.005 before any cloud API or local server call.
pub fn check_audio_pre_gate(samples: &[i16]) -> AudioPreGate {
    if samples.len() < MIN_AUDIO_SAMPLES {
        return AudioPreGate::TooShort;
    }
    let rms = audio_rms(samples);
    if rms.is_nan() || rms < RMS_ENERGY_FLOOR {
        return AudioPreGate::LowEnergy;
    }
    AudioPreGate::Pass
}

/// STT execution engines ordered in a route plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SttEngine {
    Deepgram,
    Groq,
    Local,
}

/// Ordered list of STT engines to attempt.
pub type RoutePlan = Vec<SttEngine>;

/// Pure routing decision: decides which STT engines to attempt in order.
/// If `local_only` is true (privacy mode), only `[Local]` is returned.
/// Otherwise, engines with available keys are prioritized: Deepgram -> Groq -> Local.
pub fn choose_route(local_only: bool, has_deepgram: bool, has_groq: bool) -> RoutePlan {
    if local_only {
        return vec![SttEngine::Local];
    }
    let mut plan = Vec::with_capacity(3);
    if has_deepgram {
        plan.push(SttEngine::Deepgram);
    }
    if has_groq {
        plan.push(SttEngine::Groq);
    }
    plan.push(SttEngine::Local);
    plan
}

/// Classification of errors from STT engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SttError {
    Network(String),
    RateLimited,
    Unauthorized,
    ServerError(u16),
    Timeout,
    EmptyCloudTranscript,
    InvalidAudio(String),
    TooShort { samples: usize, min_samples: usize },
    Other(String),
}

impl std::fmt::Display for SttError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SttError::Network(msg) => write!(f, "Network error: {msg}"),
            SttError::RateLimited => write!(f, "Rate limit hit (429)"),
            SttError::Unauthorized => write!(f, "Unauthorized (401)"),
            SttError::ServerError(code) => write!(f, "Server error ({code})"),
            SttError::Timeout => write!(f, "Request timed out"),
            SttError::EmptyCloudTranscript => write!(f, "Empty transcript returned from cloud"),
            SttError::InvalidAudio(msg) => write!(f, "Invalid audio: {msg}"),
            SttError::TooShort { samples, min_samples } => {
                write!(f, "Audio buffer too short ({samples} < {min_samples} samples)")
            }
            SttError::Other(msg) => write!(f, "STT error: {msg}"),
        }
    }
}

impl std::error::Error for SttError {}

impl SttError {
    pub fn from_error_message(msg: &str) -> Self {
        let lower = msg.to_lowercase();
        if lower.contains("too short") || lower.contains("empty audio") {
            SttError::TooShort { samples: 0, min_samples: MIN_AUDIO_SAMPLES }
        } else if lower.starts_with("invalid audio:") {
            // Only OUR own pre-validation message. A cloud provider rejecting the file ("invalid audio mime type",
            // "mime error") is a provider-side failure: the local engine can still transcribe it, so it falls back.
            SttError::InvalidAudio(msg.to_string())
        } else if lower.contains("429") || lower.contains("rate limit") {
            SttError::RateLimited
        } else if lower.contains("401") || lower.contains("unauthorized") || lower.contains("invalid api key") || lower.contains("api key invalid") {
            SttError::Unauthorized
        } else if lower.contains("timeout") || lower.contains("timed out") {
            SttError::Timeout
        } else if lower.contains("empty transcript") {
            SttError::EmptyCloudTranscript
        } else if lower.contains("500") || lower.contains("502") || lower.contains("503") || lower.contains("504") {
            SttError::ServerError(500)
        } else if lower.contains("network") || lower.contains("connection") || lower.contains("request failed") {
            SttError::Network(msg.to_string())
        } else {
            SttError::Other(msg.to_string())
        }
    }
}

/// True while Groq refuses the WAKE CHECK (its model's rate limit, or a rejected key; also across a restart). Only the
/// slow local engine is left for it then, so the wake rules must know. Commands use another model with its own limit.
pub(crate) fn cloud_stt_limited() -> bool {
    crate::cloud_refusals::refused(crate::cloud_refusals::GROQ, crate::stt_groq::GROQ_MODEL_TURBO)
}

/// The large model, which commands normally use, refuses right now, and `rememberRefusals` is on. For what is not worth a
/// request from the wake check's allowance: live captions, and talk over NEXUS's voice.
pub(crate) fn command_model_refused<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    crate::cloud_refusals::refused(crate::cloud_refusals::GROQ, crate::stt_groq::GROQ_COMMAND_MODEL)
        && crate::commands::read_remember_refusals(app)
}

/// Start loading the local engine now when it is the one the next command will use (it needs about 5 s).
pub(crate) fn warm_local_if_needed<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if stt_uses_local_path(app) || commands_refused(app) {
        std::thread::spawn(crate::lazy_stt::ensure_stt_running);
    }
}

/// Neither Groq model can take a COMMAND right now.
pub(crate) fn commands_refused<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    command_model_refused(app) && !turbo_may_help()
}

/// May the wake check's model take a command, because the large one refuses? Each Groq model has its own daily number of
/// requests. The wake word stops working well without turbo, so commands leave it two fifths of the day. `left` is
/// (requests left, limit), `None` when not known yet: then the next reply will tell. Pure.
fn turbo_allowed(turbo_refused: bool, left: Option<(u32, u32)>) -> bool {
    !turbo_refused && left.is_none_or(|(left, limit)| u64::from(left) * 5 > u64::from(limit) * 2)
}

/// A rejected key refuses turbo as well, so this is false then.
fn turbo_may_help() -> bool {
    use crate::cloud_refusals::{refused, requests_left, GROQ};
    use crate::stt_groq::GROQ_MODEL_TURBO;
    turbo_allowed(refused(GROQ, GROQ_MODEL_TURBO), requests_left(GROQ, GROQ_MODEL_TURBO))
}

/// [`groq_command_on`] with the settings of the app. `log` is the opt-in confidence line.
async fn groq_command<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    samples: &[i16],
    api_key: &str,
    client: &reqwest::Client,
    prompt: Option<&'static str>,
    log: bool,
) -> Result<(String, u8), String> {
    let gate = crate::commands::read_stt_confidence_gate(app);
    groq_command_on(samples, api_key, client, prompt, gate, log, command_model_refused(app)).await
}

/// One command on Groq: the large model, or turbo while the large one refuses (also when it does so just now). Returns
/// the text and the path code.
pub(crate) async fn groq_command_on(
    samples: &[i16],
    api_key: &str,
    client: &reqwest::Client,
    prompt: Option<&'static str>,
    gate: bool,
    log: bool,
    large_refused: bool,
) -> Result<(String, u8), String> {
    use crate::stt_groq::{GROQ_COMMAND_MODEL, GROQ_MODEL_TURBO};
    if !(large_refused && turbo_may_help()) {
        match groq_turn(samples, api_key, client, prompt, gate, log, GROQ_COMMAND_MODEL).await {
            Ok(text) => return Ok((text, 1)),
            // a timeout or a server error is no refusal: turbo would meet the same trouble
            Err(e) if !crate::cloud_refusals::refused(crate::cloud_refusals::GROQ, GROQ_COMMAND_MODEL) || !turbo_may_help() => return Err(e),
            Err(e) => tracing::warn!("stt: the large Groq model refused ({e}), using turbo"),
        }
    }
    groq_turn(samples, api_key, client, prompt, gate, log, GROQ_MODEL_TURBO).await.map(|text| (text, 9))
}

fn deepgram_refused<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    crate::cloud_refusals::refused(crate::cloud_refusals::DEEPGRAM, crate::stt_deepgram::MODEL)
        && crate::commands::read_remember_refusals(app)
}

/// The local engine failed too, and Groq was left out because it refused a while ago: ask it once after all. A
/// remembered refusal may save time, it must never be the reason that nothing is heard.
async fn groq_after_all<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    samples: &[i16],
    client: &reqwest::Client,
    prompt: Option<&'static str>,
) -> Option<String> {
    let key = crate::commands::read_groq_api_key(app);
    if key.is_empty() || crate::commands::read_local_stt_only(app) || !commands_refused(app) {
        return None;
    }
    tracing::warn!("stt: the local engine failed, asking Groq although it refused lately");
    groq_command(app, samples, &key, client, prompt, false).await.ok().map(|(text, _)| text)
}

/// Fallback decision: returns true if the error is a transient failure or provider issue
/// that warrants falling back to the next engine in the plan.
/// Client-side invalid inputs (e.g. invalid audio format or buffer too short) do not fall back.
pub fn should_fall_back(err: &SttError) -> bool {
    match err {
        SttError::Network(_)
        | SttError::RateLimited
        | SttError::Unauthorized
        | SttError::ServerError(_)
        | SttError::Timeout
        | SttError::EmptyCloudTranscript
        | SttError::Other(_) => true,
        SttError::InvalidAudio(_)
        | SttError::TooShort { .. } => false,
    }
}

/// One Groq transcription for a normal (non-verifier) turn. With the
/// confidence gate on, ask for `verbose_json` and drop the transcript when
/// Groq's own segment statistics reject it (`stt_groq::confidence_rejects`);
/// off (default), the plain `json` request is unchanged. `log` (opt-in `sttLogConfidence`) writes those statistics to
/// the log and never changes the result.
async fn groq_turn(
    samples: &[i16],
    api_key: &str,
    client: &reqwest::Client,
    prompt: Option<&'static str>,
    confidence_gate: bool,
    log: bool,
    model: &'static str,
) -> Result<String, String> {
    if !confidence_gate && !log {
        return crate::stt_groq::transcribe_with_groq_model(samples, api_key, client, prompt, model).await;
    }
    let (text, segments) =
        crate::stt_groq::transcribe_with_groq_verbose_model(samples, api_key, client, prompt, model).await?;
    if log {
        tracing::info!("{}", format_confidence_line(&text, &segments, samples.len()));
    }
    if confidence_gate && !text.trim().is_empty() && crate::stt_groq::confidence_rejects(&segments) {
        tracing::info!(
            "stt: confidence gate rejected '{}' ({} segs, min avg_logprob {:.2}, max compression {:.2})",
            loggable(&text),
            segments.len(),
            segments.iter().map(|s| s.avg_logprob).fold(f32::INFINITY, f32::min),
            segments.iter().map(|s| s.compression_ratio).fold(0.0, f32::max),
        );
        LAST_FILTER.store(1, std::sync::atomic::Ordering::Relaxed);
        return Ok(String::new());
    }
    Ok(text)
}

/// Transcribe audio — tries Groq cloud first, falls back to local faster-whisper.
///
/// The frontend sends Int16 PCM samples at 16kHz. We route to Groq if an API
/// key is configured, otherwise use the local Python sidecar.
#[tauri::command]
pub async fn transcribe_audio(
    samples: Vec<i16>,
    state: State<'_, SttState>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    tracing::info!("stt: received {} samples for transcription", samples.len());

    match check_audio_pre_gate(&samples) {
        AudioPreGate::TooShort => {
            tracing::info!("stt: buffer too short ({} samples), skipping STT", samples.len());
            mark_path(5);
            return Ok("".to_string());
        }
        AudioPreGate::LowEnergy => {
            let rms = audio_rms(&samples);
            tracing::info!("stt: audio energy below threshold (RMS {:.5} < 0.005), skipping STT", rms);
            mark_path(6);
            return Ok("".to_string());
        }
        AudioPreGate::Pass => {}
    }

    // Read API keys from settings
    let deepgram_key = crate::commands::read_api_key(&app, "deepgram");
    let groq_key = crate::commands::read_groq_api_key(&app);
    let local_only = crate::commands::read_local_stt_only(&app);

    let groq_refused = !groq_key.is_empty() && commands_refused(&app);
    let plan = choose_route(local_only, !deepgram_key.is_empty() && !deepgram_refused(&app), !groq_key.is_empty() && !groq_refused);

    if plan.first() == Some(&SttEngine::Local) {
        if local_only {
            tracing::info!("stt: localSttOnly=true, using local whisper (privacy mode)");
            mark_path(4);
        } else if groq_refused {
            tracing::info!("stt: Groq refused lately, using the local engine at once");
            mark_path(2);
        } else {
            tracing::info!("stt: no groq/deepgram key, using local whisper directly");
            mark_path(3);
        }
    }

    if plan.contains(&SttEngine::Deepgram) {
        match crate::stt_deepgram::transcribe_with_deepgram(&samples, &deepgram_key, &state.client).await {
            Ok(text) => {
                let filtered = filter_transcript_counted(&text);
                mark_path(8);
                heard_by("deepgram");
                mark_filtered(&text, &filtered);
                tracing::info!("stt: deepgram transcript: '{}'", loggable(&filtered));
                return Ok(filtered);
            }
            Err(e) => {
                let err = SttError::from_error_message(&e);
                if should_fall_back(&err) {
                    tracing::warn!("stt: deepgram failed ({}), falling back to Groq LPU pipeline", e);
                } else {
                    tracing::warn!("stt: deepgram failed with non-fallback error ({})", e);
                    return Err(e);
                }
            }
        }
    }

    if plan.contains(&SttEngine::Groq) {
        // Use the shared neutral decoder default. The legacy command vocabulary
        // duplicated a single owner utterance in controlled same-clip replays.
        let log = crate::commands::read_stt_log_confidence(&app);
        let groq_result = groq_command(&app, &samples, &groq_key, &state.client, None, log).await;
        match groq_result {
            Ok((text, path)) => {
                let filtered = filter_transcript_counted(&text);
                mark_path(path);
                heard_by(engine_of(path));
                mark_filtered(&text, &filtered);
                if filtered != text {
                    tracing::info!("stt: filtered hallucination '{}' -> '{}'", loggable(&text), loggable(&filtered));
                } else {
                    tracing::info!("stt: groq transcript: '{}'", loggable(&filtered));
                }
                return Ok(filtered);
            }
            Err(e) => {
                let err = SttError::from_error_message(&e);
                if should_fall_back(&err) {
                    tracing::warn!("stt: groq failed ({}), falling back to local whisper", e);
                    println!("[STT-ERR] Groq STT failed, falling back to local (slower, may reorder turns): {e}");
                    mark_path(2);
                } else {
                    tracing::warn!("stt: groq failed with non-fallback error ({})", e);
                    return Err(e);
                }
            }
        }
    }

    // Fallback: local faster-whisper Python sidecar
    match transcribe_local(&samples, &state.client).await {
        // already filtered by `transcribe_local`: the local engine confabulates on silence like the cloud one
        Ok(text) => {
            heard_by("local");
            note_weaker_engine(&app);
            Ok(text)
        }
        Err(e) => {
            if let Some(text) = groq_after_all(&app, &samples, &state.client, None).await {
                let filtered = filter_transcript_counted(&text);
                mark_path(1);
                mark_filtered(&text, &filtered);
                return Ok(filtered);
            }
            mark_path(7);
            Err(e)
        }
    }
}

/// Transcribe audio samples using the full STT pipeline (Groq → local fallback).
/// This is the same logic as `transcribe_audio` but can be called from
/// the Rust-side STT capture thread (no Tauri command context needed).
///
/// # Arguments
/// * `samples` - Raw i16 PCM samples at 16kHz mono
/// * `client` - Reused reqwest client
/// * `app` - Optional AppHandle for reading Groq API key and local_stt_only setting
/// * `prompt` - Optional Groq decoder-bias hint (None for normal transcription)
pub async fn transcribe_samples<R: tauri::Runtime>(
    samples: &[i16],
    client: &reqwest::Client,
    app: Option<&tauri::AppHandle<R>>,
    prompt: Option<&'static str>,
) -> Result<String, String> {
    tracing::info!("stt: transcribing {} samples (Rust-side capture)", samples.len());

    match check_audio_pre_gate(samples) {
        AudioPreGate::TooShort => {
            tracing::info!("stt: buffer too short ({} samples), skipping STT", samples.len());
            mark_path(5);
            return Ok("".to_string());
        }
        AudioPreGate::LowEnergy => {
            let rms = audio_rms(samples);
            tracing::info!("stt: audio energy below threshold (RMS {:.5} < 0.005), skipping STT", rms);
            mark_path(6);
            return Ok("".to_string());
        }
        AudioPreGate::Pass => {}
    }

    let (text, engine) = raw_transcript(samples, client, app, prompt).await?;
    let filtered = filter_transcript_counted(&text);
    mark_filtered(&text, &filtered);
    if filtered != text {
        tracing::info!("stt: filtered hallucination '{}' -> '{}'", loggable(&text), loggable(&filtered));
    } else {
        tracing::info!("stt: {engine} transcript: '{}'", loggable(&filtered));
    }
    Ok(filtered)
}

/// The words as the speech engine wrote them, from the configured route (Deepgram, then Groq, then the local engine),
/// with the engine's name. Nothing is judged here: each caller applies its own filter.
async fn raw_transcript<R: tauri::Runtime>(
    samples: &[i16],
    client: &reqwest::Client,
    app: Option<&tauri::AppHandle<R>>,
    prompt: Option<&'static str>,
) -> Result<(String, &'static str), String> {
    // Read API keys from settings (if app handle is available)
    if let Some(app) = app {
        let deepgram_key = crate::commands::read_api_key(app, "deepgram");
        let groq_key = crate::commands::read_groq_api_key(app);
        let local_only = crate::commands::read_local_stt_only(app);

        let groq_refused = !groq_key.is_empty() && commands_refused(app);
        let plan = choose_route(local_only, !deepgram_key.is_empty() && !deepgram_refused(app), !groq_key.is_empty() && !groq_refused);

        if plan.first() == Some(&SttEngine::Local) {
            if local_only {
                tracing::info!("stt: localSttOnly=true, using local whisper (privacy mode)");
                mark_path(4);
            } else if groq_refused {
                tracing::info!("stt: Groq refused lately, using the local engine at once");
                mark_path(2);
            } else {
                tracing::info!("stt: no groq/deepgram key, using local whisper directly");
                mark_path(3);
            }
        }

        if plan.contains(&SttEngine::Deepgram) {
            // Optional Deepgram Nova-2 cloud STT
            match crate::stt_deepgram::transcribe_with_deepgram(samples, &deepgram_key, client).await {
                Ok(text) => {
                    mark_path(8);
                    heard_by("deepgram");
                    return Ok((text, "deepgram"));
                }
                Err(e) => {
                    let err = SttError::from_error_message(&e);
                    if should_fall_back(&err) {
                        tracing::warn!("stt: deepgram failed ({}), falling back to Groq LPU pipeline", e);
                    } else {
                        tracing::warn!("stt: deepgram failed with non-fallback error ({})", e);
                        return Err(e);
                    }
                }
            }
        }

        if plan.contains(&SttEngine::Groq) {
            match groq_command(app, samples, &groq_key, client, prompt, false).await {
                Ok((text, path)) => {
                    mark_path(path);
                    heard_by(engine_of(path));
                    return Ok((text, engine_of(path)));
                }
                Err(e) => {
                    let err = SttError::from_error_message(&e);
                    if should_fall_back(&err) {
                        tracing::warn!("stt: groq failed ({}), falling back to local whisper", e);
                        println!("[STT-ERR] Groq STT failed, falling back to local (slower, may reorder turns): {e}");
                        mark_path(2);
                    } else {
                        tracing::warn!("stt: groq failed with non-fallback error ({})", e);
                        return Err(e);
                    }
                }
            }
        }
    }

    // Fallback: local faster-whisper Python sidecar
    match local_raw(samples, client).await {
        Ok(text) => {
            heard_by("local");
            if let Some(app) = app {
                note_weaker_engine(app);
            }
            Ok((text, "local"))
        }
        Err(e) => {
            if let Some(app) = app {
                if let Some(text) = groq_after_all(app, samples, client, prompt).await {
                    mark_path(1);
                    return Ok((text, "groq"));
                }
            }
            mark_path(7);
            // The caller tells the user (`failure_line`): a command as its reply, typing in its own words.
            Err(e)
        }
    }
}

/// What dictation got back: text to type, or (empty text) why there is none.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Dictated {
    pub text: String,
    /// "quiet", "too_short", or a filter reason; `None` when there is text or the engine heard nothing.
    pub dropped: Option<&'static str>,
    /// Part of a long recording could not be transcribed: `text` has a gap.
    pub incomplete: bool,
}

/// Speech to text for words that are going to be TYPED. Same engines as a command, but the dictation filter, a prompt
/// that never carries command vocabulary, and no words in the logs.
pub(crate) async fn transcribe_dictation<R: tauri::Runtime>(
    samples: &[i16],
    client: &reqwest::Client,
    app: Option<&tauri::AppHandle<R>>,
) -> Result<Dictated, String> {
    let _private = PrivateTurn::new();
    tracing::info!("stt: transcribing {} samples (dictation)", samples.len());
    let pieces = crate::hold_audio::pieces(samples);
    if let [only] = pieces.as_slice() {
        return dictation_piece(only, client, app).await;
    }
    // Several at once keeps a long dictation quick; the order stays. The local engine does one thing at a time.
    let local = app.is_none_or(|a| {
        crate::commands::read_local_stt_only(a) || crate::commands::read_groq_api_key(a).is_empty() || commands_refused(a)
    });
    tracing::info!("stt: long dictation, {} pieces", pieces.len());
    use futures_util::StreamExt;
    let heard: Vec<Result<Dictated, String>> = futures_util::stream::iter(&pieces)
        .map(|piece| async move {
            match dictation_piece(piece, client, app).await {
                Err(e) => {
                    tracing::warn!("stt: a piece of the dictation failed ({e}), once more");
                    dictation_piece(piece, client, app).await
                }
                ok => ok,
            }
        })
        .buffered(if local { 1 } else { 3 })
        .collect()
        .await;
    join_pieces(heard)
}

/// The pieces of one dictation as one text. Only when nothing at all came back is it a failure. Pure.
fn join_pieces(heard: Vec<Result<Dictated, String>>) -> Result<Dictated, String> {
    let mut texts = Vec::new();
    let (mut dropped, mut failed) = (None, None);
    for piece in heard {
        match piece {
            Ok(d) if d.text.trim().is_empty() => dropped = dropped.or(d.dropped),
            Ok(d) => texts.push(d.text.trim().to_string()),
            Err(e) => failed = Some(e),
        }
    }
    match (texts.is_empty(), failed) {
        (true, Some(e)) => Err(e),
        (true, None) => Ok(Dictated { text: String::new(), dropped, incomplete: false }),
        (false, failed) => Ok(Dictated { text: texts.join(" "), dropped: None, incomplete: failed.is_some() }),
    }
}

async fn dictation_piece<R: tauri::Runtime>(
    samples: &[i16],
    client: &reqwest::Client,
    app: Option<&tauri::AppHandle<R>>,
) -> Result<Dictated, String> {
    match check_audio_pre_gate(samples) {
        AudioPreGate::TooShort => {
            mark_path(5);
            return Ok(Dictated { text: String::new(), dropped: Some("too_short"), incomplete: false });
        }
        AudioPreGate::LowEnergy => {
            mark_path(6);
            return Ok(Dictated { text: String::new(), dropped: Some("quiet"), incomplete: false });
        }
        AudioPreGate::Pass => {}
    }
    let prompt = crate::stt_groq::NEUTRAL_DECODER_PROMPT;
    let (text, engine) = raw_transcript(samples, client, app, Some(prompt)).await?;
    Ok(match evaluate_dictation(&text, prompt) {
        Ok(kept) => {
            tracing::info!("stt: {engine} dictation, {} chars", kept.chars().count());
            Dictated { text: kept, dropped: None, incomplete: false }
        }
        Err(code) => {
            LAST_FILTER.store(code, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("stt: {engine} dictation dropped ({})", last_filter_str());
            Dictated { text: String::new(), dropped: Some(last_filter_str()), incomplete: false }
        }
    })
}

/// The words of a sentence, lowercase, without punctuation.
fn plain_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Is `sentence` the speech engine reading back (part of) the prompt it was given? Three or more words in a row from
/// the prompt, including one of the words that only the instruction would use.
fn echoes_prompt(sentence: &[String], prompt: &[String]) -> bool {
    sentence.len() >= 3
        && sentence.iter().any(|w| w == "transcribe" || w == "audio")
        && prompt.windows(sentence.len()).any(|run| run == sentence)
}

/// The filter for DICTATED text. Dictation is whatever the person says, so nothing is judged by how it reads (names,
/// accents, "thanks", repeats all pass). Only what a speech engine writes on silence is dropped: a video sign-off said
/// on its own, an echo of its prompt, or Chinese, Japanese or Korean script when English was asked for. `Err` carries
/// the reason code.
pub(crate) fn evaluate_dictation(text: &str, prompt: &str) -> Result<String, u8> {
    let kept = text.trim();
    if kept.is_empty() {
        return Ok(String::new());
    }
    let words = plain_words(kept);
    if words.is_empty() {
        return Err(R_SHORT);
    }
    const SIGN_OFFS: &[&str] = &[
        "thank you for watching", "thanks for watching", "thank you so much for watching", "thanks for listening",
        "thank you for listening", "see you in the next video", "like and subscribe", "please subscribe",
        "subscribe to my channel", "don't forget to subscribe", "subtitles by the amara org community",
    ];
    if SIGN_OFFS.contains(&words.join(" ").as_str()) || kept.to_lowercase().contains("amara.org") {
        return Err(R_PHRASE);
    }
    let prompt_words = plain_words(prompt);
    let mut sentences = kept.split(['.', '!', '?']).map(plain_words).filter(|s| !s.is_empty()).peekable();
    if sentences.peek().is_some() && sentences.all(|s| echoes_prompt(&s, &prompt_words)) {
        return Err(R_ECHO);
    }
    let cjk = kept
        .chars()
        .filter(|c| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}'))
        .count();
    if cjk >= 2 {
        return Err(R_CJK);
    }
    Ok(kept.to_string())
}

// ── Which engine heard the last command, and saying when it is the weaker one (plan 266, phase 1) ──
// On the owner's voice the local engine got half of the command words wrong and Groq's large model none (bench
// 2026-12-04), so a silent change between them looked as if speech recognition had broken.

/// (engine, unix ms) of the last words that were recognised.
static LAST_HEARD: std::sync::Mutex<Option<(&'static str, u64)>> = std::sync::Mutex::new(None);

fn engine_of(path: u8) -> &'static str {
    if path == 9 { "groq_turbo" } else { "groq" }
}

fn heard_by(engine: &'static str) {
    *LAST_HEARD.lock().unwrap_or_else(|e| e.into_inner()) = Some((engine, unix_ms()));
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Which engine takes a command right now, for Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechStatus {
    /// "deepgram", "groq" (the large model), "groq_turbo" or "local".
    pub engine: &'static str,
    /// Groq rejected the saved key.
    pub groq_key_rejected: bool,
    /// The large model's limit is used up until this time (unix ms).
    pub limited_until_ms: Option<u64>,
    /// The engine that heard the last words since the start, and when.
    pub last_engine: Option<&'static str>,
    pub last_at_ms: Option<u64>,
}

/// The engine that the route starts with. Pure.
fn engine_now(plan: &[SttEngine], large_refused: bool) -> &'static str {
    match plan.first() {
        Some(SttEngine::Deepgram) => "deepgram",
        Some(SttEngine::Groq) if large_refused => "groq_turbo",
        Some(SttEngine::Groq) => "groq",
        _ => "local",
    }
}

/// IPC: which speech engine is in use, and why it is not the best one.
#[tauri::command]
pub fn stt_engine_status(app: tauri::AppHandle) -> SpeechStatus {
    use crate::cloud_refusals::{key_refused, refused_until, GROQ};
    let has_groq = !crate::commands::read_groq_api_key(&app).is_empty();
    let has_deepgram = !crate::commands::read_api_key(&app, "deepgram").is_empty();
    let plan = choose_route(crate::commands::read_local_stt_only(&app), has_deepgram && !deepgram_refused(&app), has_groq && !commands_refused(&app));
    let rejected = has_groq && key_refused(GROQ);
    let last = *LAST_HEARD.lock().unwrap_or_else(|e| e.into_inner());
    SpeechStatus {
        engine: engine_now(&plan, command_model_refused(&app)),
        groq_key_rejected: rejected,
        limited_until_ms: refused_until(GROQ, crate::stt_groq::GROQ_COMMAND_MODEL).filter(|_| has_groq && !rejected),
        last_engine: last.map(|(e, _)| e),
        last_at_ms: last.map(|(_, at)| at),
    }
}

/// A limit that ends sooner than this is not worth a sentence (Groq also has a limit per minute).
const NOTICE_MIN_WAIT_MS: u64 = 10 * 60 * 1000;
const NOTICE_FILE: &str = "stt_weaker_engine_notice.json";

/// What to say when a command went to the local engine although a Groq key is saved: (kind, sentence). Pure.
fn weaker_engine_notice(key_rejected: bool, limited_for_ms: Option<u64>) -> Option<(&'static str, &'static str)> {
    if key_rejected {
        return Some(("key", "Groq no longer accepts your key, sir, so I am using my weaker local speech engine and may mishear you. Please save a new key in Command Hub, under API Keys."));
    }
    limited_for_ms.filter(|ms| *ms >= NOTICE_MIN_WAIT_MS).map(|_| {
        ("limit", "Your free Groq speech requests are used up for now, sir, so I am using my weaker local speech engine and may mishear you.")
    })
}

/// Is `kind` still to be said on `day`? Marks it as said. Pure over the map (kind -> day it was last said).
fn notice_due(said: &mut std::collections::HashMap<String, u64>, kind: &str, day: u64) -> bool {
    said.insert(kind.to_string(), day) != Some(day)
}

/// The local engine did the work. When a refused key or a used-up limit is the reason, say so once a day for each reason.
fn note_weaker_engine<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use crate::cloud_refusals::{key_refused, refused_until, GROQ};
    use std::collections::HashMap;
    if crate::commands::read_local_stt_only(app) || crate::commands::read_groq_api_key(app).is_empty() {
        return;
    }
    let now = unix_ms();
    let wait = refused_until(GROQ, crate::stt_groq::GROQ_COMMAND_MODEL).map(|t| t - now.min(t));
    let Some((kind, text)) = weaker_engine_notice(key_refused(GROQ), wait) else { return };
    static SAID: std::sync::Mutex<Option<HashMap<String, u64>>> = std::sync::Mutex::new(None);
    let file = crate::app_dirs::nexus_data_dir().map(|d| d.join(NOTICE_FILE));
    let day = now / (24 * 60 * 60 * 1000);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let said = said.get_or_insert_with(|| {
            file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
        });
        if !notice_due(said, kind, day) {
            return;
        }
        if let (Some(f), Ok(json)) = (&file, serde_json::to_string(said)) {
            let _ = std::fs::write(f, json);
        }
    }
    tracing::warn!("stt: telling the user that the local engine is in use ({kind})");
    crate::orchestrator::speak_proactive_alert(app, text.to_string(), crate::google::types::AlertUrgency::Medium, format!("stt_weaker_{kind}_{day}"));
}

/// Start of the errors that mean "say it again in a moment", not "something is broken".
const STILL_STARTING: &str = "the local speech engine is still starting";
const TOO_SLOW: &str = "speech-to-text took too long";

/// What to tell the user when NO speech engine could transcribe. Pure.
///   * the local engine is loading, or an engine was too slow: say it again;
///   * no Groq key: the free cloud key is the easy fix;
///   * key present but "Local STT only" on: the toggle is the fix;
///   * Groq rejects the key: a new key is the fix, never "check your internet";
///   * key present and cloud mode: Groq AND local both failed → connectivity.
pub fn stt_unavailable_guidance(error: &str, has_groq_key: bool, local_only: bool, key_rejected: bool) -> &'static str {
    if error.starts_with(STILL_STARTING) {
        "My speech engine is still starting, sir. Please say that again in a moment."
    } else if error.starts_with(TOO_SLOW) {
        "I could not make out your words in time, sir. Please say that again."
    } else if !has_groq_key {
        "I can't turn your speech into text, sir — my local speech engine isn't running. Add a free Groq key in Command Hub, Accounts, or install Python with the Moonshine package for offline speech."
    } else if local_only {
        "I can't turn your speech into text, sir — speech is set to local only and the local engine isn't running. Turn off Local STT only in Command Hub to use Groq, or install Python with the Moonshine package."
    } else if key_rejected {
        "I can't turn your speech into text, sir. Groq no longer accepts your key, and my local speech engine isn't running. Please save a new key in Command Hub, under API Keys."
    } else {
        "I can't reach any speech engine right now, sir. Check your internet connection."
    }
}

/// The spoken reply to a command that could not be turned into words. Every such command gets it: this used to be a
/// background notice, once per run, and the notice policy dropped it as "rate limited", so NEXUS just went quiet.
pub(crate) fn failure_line<R: tauri::Runtime>(app: &tauri::AppHandle<R>, error: &str) -> &'static str {
    stt_unavailable_guidance(
        error,
        !crate::commands::read_groq_api_key(app).is_empty(),
        crate::commands::read_local_stt_only(app),
        crate::cloud_refusals::key_refused(crate::cloud_refusals::GROQ),
    )
}

/// Longest time one command may spend in speech-to-text, whatever engine is tried. The screen shows "thinking" meanwhile,
/// so nothing behind it may wait without an end (2026-12-25: 101 s for an engine that could not start).
pub(crate) fn command_time_limit(samples: usize) -> std::time::Duration {
    std::time::Duration::from_secs(35) + std::time::Duration::from_millis(samples as u64 / 16)
}

/// [`transcribe_samples`] for a spoken command, with an end.
pub(crate) async fn within_time_limit(
    samples: usize,
    work: impl std::future::Future<Output = Result<String, String>>,
) -> Result<String, String> {
    end_after(command_time_limit(samples), work).await
}

async fn end_after(
    limit: std::time::Duration,
    work: impl std::future::Future<Output = Result<String, String>>,
) -> Result<String, String> {
    tokio::time::timeout(limit, work).await.unwrap_or_else(|_| {
        tracing::error!("stt: no engine answered within {} s, giving this command up", limit.as_secs());
        Err(format!("{TOO_SLOW} ({} s)", limit.as_secs()))
    })
}

/// Verbose variant for the wake-word verifier (v3 confidence gate).
/// Returns (transcript, segments); segments carry no_speech_prob/avg_logprob.
/// Groq path uses `verbose_json`; local fallback returns text with NO segments
/// (caller must treat empty segments as "no confidence info" → word gate only).
/// Applies the same hallucination filter to the transcript text.
/// Unused under `mock-wake` — allowed, not dead.
#[allow(dead_code)]
pub async fn transcribe_samples_verbose<R: tauri::Runtime>(
    samples: &[i16],
    client: &reqwest::Client,
    app: Option<&tauri::AppHandle<R>>,
    prompt: Option<&'static str>,
) -> Result<(String, Vec<crate::stt_groq::GroqSegment>), String> {
    if let Some(app) = app {
        let groq_key = crate::commands::read_groq_api_key(app);
        let local_only = crate::commands::read_local_stt_only(app);

        if local_only {
            tracing::info!("stt: localSttOnly=true, using local whisper (privacy mode)");
            mark_path(4);
        } else if cloud_stt_limited() {
            // The cloud refuses for its limit: every request would be one more 429 and a slower check. Go local.
            tracing::info!("stt: cloud speech unavailable (limit or rejected key), wake check uses the local engine");
            mark_path(2);
        } else if !groq_key.is_empty() {
            match crate::stt_groq::transcribe_with_groq_verbose(
                samples, &groq_key, client, prompt,
            )
            .await
            {
                Ok((text, segments)) => {
                    let filtered = filter_transcript_counted(&text);
                    mark_path(1);
                    mark_filtered(&text, &filtered);
                    if filtered != text {
                        tracing::info!("stt: filtered hallucination '{}' -> '{}'", text, filtered);
                    } else {
                        tracing::info!("stt: groq transcript: '{}'", filtered);
                    }
                    return Ok((filtered, segments));
                }
                Err(e) => {
                    tracing::warn!("stt: groq failed ({}), falling back to local whisper", e);
                println!("[STT-ERR] Groq STT failed, falling back to local (slower, may reorder turns): {e}");
                    mark_path(2);
                }
            }
        } else {
            tracing::info!("stt: no groq key, using local whisper directly");
            mark_path(3);
        }
    }

    // Fallback: local sidecar returns plain text (no segment metadata).
    match transcribe_local(samples, client).await {
        // already filtered by `transcribe_local`
        Ok(text) => Ok((text, Vec::new())),
        Err(e) => {
            mark_path(7);
            Err(e)
        }
    }
}

/// Pure: would a transcription use the local sidecar? (privacy mode, or no
/// Groq key — Groq failures that fall back to local are a runtime event.)
pub(crate) fn local_path_for(local_only: bool, groq_key_empty: bool) -> bool {
    local_only || groq_key_empty
}

/// Would `transcribe_samples_verbose` start on the local sidecar right now?
pub fn stt_uses_local_path<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    local_path_for(
        crate::commands::read_local_stt_only(app),
        crate::commands::read_groq_api_key(app).is_empty(),
    )
}

/// Transcribe using the local faster-whisper Python sidecar (port 39217).
pub async fn transcribe_local(samples: &[i16], client: &reqwest::Client) -> Result<String, String> {
    let text = local_raw(samples, client).await?;
    let filtered = filter_transcript_counted(&text);
    mark_filtered(&text, &filtered);
    if filtered != text {
        tracing::info!("stt: filtered local hallucination '{}' -> '{}'", loggable(&text), loggable(&filtered));
    } else {
        tracing::info!("stt: local transcript: '{}'", loggable(&filtered));
    }
    Ok(filtered)
}

/// How long a command waits for the local engine to load (about 5 s warm, 15 s right after a cold start).
const LOCAL_READY_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Wait until the local engine answers. Ends at once when it stopped, and after [`LOCAL_READY_WAIT`] in any case: 40 tries
/// of up to 2.5 s each used to be called "20 s" and took 100.
async fn wait_for_local(client: &reqwest::Client) -> Result<(), String> {
    let deadline = std::time::Instant::now() + LOCAL_READY_WAIT;
    let mut said = false;
    loop {
        let health = client.get("http://127.0.0.1:39217/health").timeout(std::time::Duration::from_secs(2)).send().await;
        if health.is_ok_and(|r| r.status().is_success()) {
            return Ok(());
        }
        if crate::lazy_stt::engine_is_down() {
            return Err("the local speech engine stopped while starting".to_string());
        }
        if std::time::Instant::now() >= deadline {
            crate::lazy_stt::forget_silent_external();
            return Err(format!("{STILL_STARTING} ({} s)", LOCAL_READY_WAIT.as_secs()));
        }
        if !said {
            said = true;
            tracing::info!("stt: waiting for local STT server to be ready...");
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
}

/// The local engine's words, unfiltered.
async fn local_raw(samples: &[i16], client: &reqwest::Client) -> Result<String, String> {
    // Ensure the STT server is running (lazy start). An engine that cannot start is an answer, not something to wait for.
    crate::lazy_stt::start_stt().map_err(|why| format!("the local speech engine cannot start: {why}"))?;
    crate::lazy_stt::mark_stt_request();
    wait_for_local(client).await?;

    let wav_bytes = encode_wav_for_upload(samples, 16000)?;
    tracing::info!("stt: sending {} bytes WAV to {}", wav_bytes.len(), STT_URL);

    let part = reqwest::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|e| format!("MIME error: {}", e))?;
    let form = reqwest::multipart::Form::new().part("audio", part);

    let resp = client
        .post(STT_URL)
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("STT server request failed: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        tracing::error!("stt: server returned {} : {}", status, body);
        return Err(format!("STT server error {}: {}", status, body));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("STT response parse error: {}", e))?;

    let text = json
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    Ok(text)
}
// NOTE: stt_status was deleted (audit) — its only frontend caller
// (stt.ts sttStatus) was dead code, and the IPC registration with it.

/// Convert raw i16 PCM samples to a WAV file (16-bit, mono, given sample rate).
pub(crate) fn pcm_to_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let num_samples = samples.len();
    let data_size = num_samples * 2; // 16-bit = 2 bytes per sample
    let mut wav = Vec::with_capacity(44 + data_size);

    // RIFF header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_size as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    // fmt chunk
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // chunk size
    wav.extend_from_slice(&1u16.to_le_bytes());  // audio format = PCM
    wav.extend_from_slice(&1u16.to_le_bytes());  // num channels = mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes());  // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample

    // data chunk
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_size as u32).to_le_bytes());

    // PCM samples (little-endian i16)
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }

    wav
}

/// Encode 16-bit mono PCM samples to a WAV byte buffer for upload to STT engines.
/// Returns an error if the sample buffer is empty (0 samples).
/// The last command's audio, in memory only, for a second reading in Hindi and Telugu (research 11, step 2).
static LAST_TURN_AUDIO: std::sync::Mutex<Option<Vec<i16>>> = std::sync::Mutex::new(None);

/// Keep this command's audio until the next command (memory only; never written anywhere).
pub(crate) fn remember_turn_audio(samples: &[i16]) {
    if let Ok(mut g) = LAST_TURN_AUDIO.lock() {
        *g = Some(samples.to_vec());
    }
}

/// From a romanized re-reading of "play X on Spotify", just X: the play word in front ("ple", or "pleke" glued to
/// the name) and the player part behind ("on Spotify", heard as "aans paadiphens") are cut. Pure.
///   "pleke sariyaa" → "ke sariyaa";  "ple husn aans paadiphens" → "husn";  "ple ke saryaa" → "ke saryaa"
pub(crate) fn name_part(romanized: &str) -> Option<String> {
    let mut words: Vec<String> = romanized
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    if let Some(first) = words.first().cloned() {
        let play = ["play", "plei", "pley", "plae", "ple", "pla"];
        if play.contains(&first.as_str()) {
            words.remove(0);
        } else if let Some(rest) = play.iter().find_map(|p| first.strip_prefix(p)).filter(|r| r.len() >= 2) {
            words[0] = rest.to_string();
        }
    }
    const JOINERS: &[&str] = &["on", "an", "aan", "aans", "and", "end", "en", "in", "from", "par", "pe", "mein"];
    let players = crate::sound_match::PhoneticIndex::new(
        [("spotify", "s"), ("youtube", "y"), ("music", "m")].iter().map(|(a, b)| (a.to_string(), b.to_string())),
    );
    let cut = words
        .iter()
        .position(|w| JOINERS.contains(&w.as_str()) || players.nearest_with(w, 0.45, 0.0).is_some())
        .unwrap_or(words.len());
    let name = words[..cut].join(" ");
    (!name.is_empty()).then_some(name)
}

/// The last command read again in Telugu and in Hindi at the same time, in English letters, name part only (Telugu
/// first: on the owner's clips it kept "husn" exact). Empty when there is no audio, no key, or both fail. Bounded to
/// 5 s per reading; readings that come back in English letters are ignored.
pub(crate) async fn reheard_names<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Vec<String> {
    let Some(samples) = LAST_TURN_AUDIO.lock().ok().and_then(|g| g.clone()) else { return Vec::new() };
    let key = crate::commands::read_groq_api_key(app);
    reheard_names_of(&samples, &key).await
}

/// [`reheard_names`] for given audio and key (also used by the live test on saved clips).
pub(crate) async fn reheard_names_of(samples: &[i16], key: &str) -> Vec<String> {
    if key.is_empty() || samples.is_empty() {
        return Vec::new();
    }
    let client = shared_client();
    // Each reading has its own limit: in the owner's try the Hindi one answered in 0.6 s with the English words
    // again, the Telugu one (the useful "ple kesriyaa") was slow, and one shared limit threw both away.
    let limit = std::time::Duration::from_secs(5);
    let te = tokio::time::timeout(limit, crate::stt_groq::transcribe_in_language(samples, key, &client, "te"));
    let hi = tokio::time::timeout(limit, crate::stt_groq::transcribe_in_language(samples, key, &client, "hi"));
    let (te, hi) = tokio::join!(te, hi);
    let mut out = Vec::new();
    for (res, lang) in [(te, crate::translit::Lang::Te), (hi, crate::translit::Lang::Hi)] {
        let text = match res {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => {
                tracing::info!("stt: second reading ({}) failed: {e}", lang.code());
                continue;
            }
            Err(_) => {
                tracing::info!("stt: second reading ({}) timed out", lang.code());
                continue;
            }
        };
        // A reading with no Hindi/Telugu letters is the English words again: nothing new.
        if !has_indic_script(&text) {
            tracing::info!("stt: second reading ({}) came back in English letters ('{}'); ignored", lang.code(), loggable(&text));
            continue;
        }
        let roman = crate::translit::to_casual_latin(&text, lang);
        tracing::info!("stt: second reading ({}): '{}' -> '{}'", lang.code(), loggable(&text), loggable(&roman));
        if let Some(name) = name_part(&roman) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// Any Devanagari or Telugu letter in the text? Pure.
pub(crate) fn has_indic_script(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x0900..=0x097F | 0x0C00..=0x0C7F))
}

/// Newest command clips kept by [`save_turn_audio`].
const TURN_AUDIO_KEEP: usize = 50;

/// Opt-in diagnosis: with `NEXUS_SAVE_TURN_AUDIO=1` in the environment, keep the exact audio each command turn sends
/// to the recogniser as `<app data>/turn-audio/<unix ms>.wav` (newest 50), so a mishearing can be replayed against
/// other engines and settings (`scripts/dictation-bench/turn_crosscheck.py`). Off by default; the clips never leave
/// the PC. Never fails the turn.
pub(crate) fn save_turn_audio(samples: &[i16]) {
    if std::env::var("NEXUS_SAVE_TURN_AUDIO").map_or(true, |v| v != "1") || samples.is_empty() {
        return;
    }
    let Some(dir) = crate::app_dirs::nexus_data_dir().map(|d| d.join("turn-audio")) else { return };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("{ms}.wav"));
    match encode_wav_for_upload(samples, 16000).map(|wav| std::fs::write(&path, wav)) {
        Ok(Ok(())) => tracing::info!("stt: turn audio saved to {}", path.display()),
        _ => return,
    }
    let mut clips: Vec<_> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "wav")).collect())
        .unwrap_or_default();
    clips.sort();
    for old in clips.iter().take(clips.len().saturating_sub(TURN_AUDIO_KEEP)) {
        let _ = std::fs::remove_file(old);
    }
}

pub(crate) fn encode_wav_for_upload(samples: &[i16], sample_rate: u32) -> Result<Vec<u8>, String> {
    if samples.is_empty() {
        return Err("cannot encode empty audio buffer (0 samples)".to_string());
    }
    Ok(pcm_to_wav(samples, sample_rate))
}

/// Confabulation counters (P0 deployment SLO: filter hits / total).
/// Incremented by `filter_transcript_counted` on every production STT
/// turn; read via the `stt_filter_stats` IPC command. Process-lifetime
/// counts — reset on restart (rates, not absolutes, are the SLO).
static FILTER_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static FILTER_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn filter_transcript_counted(text: &str) -> String {
    use std::sync::atomic::Ordering;
    FILTER_TOTAL.fetch_add(1, Ordering::Relaxed);
    let out = match evaluate_transcript(text) {
        Ok(kept) => kept,
        Err(code) => {
            LAST_FILTER.store(code, Ordering::Relaxed);
            // Live miss 2026-10-19: "practice unattended shut down." was blanked by the dictionary
            // gate and the user only saw "transcript = ''". Say what was heard and why it was dropped.
            #[cfg(not(test))]
            if !text.trim().is_empty() {
                let reason = last_filter_str();
                println!("[STT-DROP] heard '{}' -> blocked by {}", text.trim(), reason);
                crate::missed_intent_logger::log_missed_intent(text, "stt_filter", reason);
            }
            String::new()
        }
    };
    if out.is_empty() && !text.trim().is_empty() {
        FILTER_HITS.fetch_add(1, Ordering::Relaxed);
    }
    out
}

/// (total_captures, filtered_empty) for the SLO board. Rate =
/// filtered / total; alert when sustained > 1.5% (confabulation storm
/// or dead mic feeding noise into Groq).
pub fn hallucination_stats() -> (u64, u64) {
    use std::sync::atomic::Ordering;
    (
        FILTER_TOTAL.load(Ordering::Relaxed),
        FILTER_HITS.load(Ordering::Relaxed),
    )
}

/// IPC: read the confabulation counters (SLO dashboard / `nexus check`).
#[tauri::command]
pub fn stt_filter_stats() -> (u64, u64) {
    hallucination_stats()
}

/// True when the text ends with the same full sentence said twice in a row after at least one other
/// sentence ("It's very nice to know that it's not a person. It's a person. It's a person."): the
/// Whisper hallucination that is not an exact k-block loop because the first sentence differs.
/// Needs 3+ sentences and a 3+ word repeated sentence, so ordinary speech and emphatic repeats pass.
///
/// Returns the text with the duplicated closing sentence removed when that applies. The caller keeps this only
/// when it is itself a real command ("What is on my calendar? Please read it now. Please read it now.").
fn without_repeated_ending(text: &str) -> Option<String> {
    let sentences: Vec<String> = text
        .split(|c: char| matches!(c, '.' | '!' | '?'))
        .map(|s| {
            s.split_whitespace()
                .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\''))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    let n = sentences.len();
    if !(n >= 3 && sentences[n - 1] == sentences[n - 2] && sentences[n - 1].split_whitespace().count() >= 3) {
        return None;
    }
    // Cut at the end of the second-to-last sentence (the last terminator-delimited chunk is the duplicate).
    let trimmed = text.trim_end();
    let body = trimmed.trim_end_matches(|c: char| matches!(c, '.' | '!' | '?'));
    let cut = body.rfind(|c: char| matches!(c, '.' | '!' | '?'))?;
    Some(trimmed[..=cut].trim().to_string())
}

/// True if the word list is k≥2 repeats of one identical block (block ≥2
/// words). Pure — matrix-tested below.
fn is_repetition_loop(words: &[&str]) -> bool {
    let n = words.len();
    if n < 4 {
        return false;
    }
    // Safety-critical repeats must ALWAYS pass: a 4× "stop" / "no" is a
    // human hammering cancel/decline, and filtering it to "" would swallow
    // the drill-stop and the voice-decline (empty never reaches them).
    let stripped: Vec<String> = words
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphabetic())
                .to_lowercase()
        })
        .collect();
    if stripped.iter().all(|w| w == &stripped[0])
        && ["stop", "cancel", "exit", "quit", "no"].contains(&stripped[0].as_str())
    {
        return false;
    }
    for block in 2..=n / 2 {
        if n % block != 0 {
            continue;
        }
        if words.chunks(block).all(|c| c == &words[..block]) {
            return true;
        }
    }
    false
}

/// Common English + assistant command vocabulary. The dictionary gate only
/// fires on 3+ word transcripts, so single-word commands never consult it —
/// but multi-word commands ("open chat with mummy", "switch to tab 3")
/// must still pass, hence command verbs, app nouns and connectors live here.
const COMMON_WORDS: &[&str] = &[
    // articles / prepositions / pronouns
    "a", "an", "the", "to", "for", "in", "on", "and", "or", "of", "me",
    "you", "i", "it", "this", "that", "my", "your", "with", "from", "is",
    "are", "was", "what", "when", "where", "who", "how", "which", "there",
    "here", "out", "up", "so", "no", "not", "do", "does", "did", "can",
    "will", "would", "could", "should", "please", "thanks", "thank", "hello",
    "hi", "hey", "ok", "okay", "yes", "sir", "i'm", "im", "i've", "don't",
    "dont", "it's", "its", "s", "t",
    // more pure function words: ordinary statements ("I work at Google as a software
    // engineer") scored 2/8 on the old list and were blanked as "gibberish".
    "at", "as", "by", "about", "after", "all", "also", "am", "any", "because", "but", "he",
    "she", "her", "him", "his", "if", "into", "just", "know", "like", "more", "now", "only",
    "our", "over", "some", "than", "them", "then", "they", "their", "these", "those", "we",
    "were", "had", "has", "have", "us", "work", "my", "very", "much", "too", "about",
    // command verbs
    "open", "close", "start", "stop", "play", "pause", "press", "type",
    "send", "search", "create", "delete", "switch", "move", "go", "show",
    "set", "turn", "lock", "mute", "launch", "run", "quit", "exit",
    "kill", "message", "chat", "call", "tell", "say", "repeat", "cancel",
    "confirm", "check", "analyse", "analyze", "review", "map", "take",
    "make", "give", "put", "saying", "said", "told", "be", "been", "late",
    "early", "going", "get", "getting", "will",
    // app / domain nouns
    "new", "tab", "ghost", "mode", "nexus", "app", "browser", "whatsapp",
    "chrome", "brave", "spotify", "youtube", "music", "song", "repo",
    "pr", "branch", "code", "architect", "architecture", "settings",
    "timer", "alarm", "screenshot", "video", "mail", "email",
    "window", "screen", "volume", "mic", "time", "date", "news",
    "weather",
    // power / session vocabulary: "shut down my laptop" scored 0.25 and "practice unattended
    // shutdown" 0.00, so ordinary requests were blanked as gibberish (live miss 2026-10-19).
    "shut", "down", "off", "power", "restart", "reboot", "sleep", "hibernate", "laptop", "computer",
    "pc", "battery", "percentage", "charge", "charging", "practice", "unattended", "allow",
    "enable", "disable", "shutdown", "brightness", "watch", "session", "done", "until", "finished",
    "finish", "complete", "perfect", "wifi", "bluetooth", "level", "status",
    // general verbs / nouns real commands use
    "list", "pull", "request", "requests", "merge", "order", "find", "read",
    "reply", "forward", "back", "next", "previous", "scroll", "click", "copy",
    "paste", "save", "add", "remove", "food", "all", "latest", "first",
    "second", "third", "result", "results", "page", "file", "folder",
];

/// Fraction of whitespace tokens (letters only, lowercased) found in
/// `COMMON_WORDS`. Pure — matrix-tested below.
fn english_token_ratio(words: &[&str]) -> f32 {
    if words.is_empty() {
        return 1.0;
    }
    let hits = words
        .iter()
        .filter(|w| {
            let clean: String = w
                .chars()
                .filter(|c| c.is_alphabetic() || *c == '\'')
                .collect::<String>()
                .to_lowercase();
            COMMON_WORDS.contains(&clean.as_str())
        })
        .count();
    hits as f32 / words.len() as f32
}

/// Normalize punctuation Whisper may emit so the English-compatibility gate
/// does not mistake typography for another language.
fn normalize_english_punctuation(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '‘' | '’' | '‚' | '‛' => '\'',
            '“' | '”' | '„' | '‟' => '"',
            '–' | '—' | '―' => '-',
            '…' => '.',
            _ => c,
        })
        .collect()
}

/// English-only output gate. Translated or non-English source audio is not
/// actionable even when Whisper renders it in Latin characters; script and
/// lexical provenance gates happen downstream. This gate rejects text that
/// cannot be represented with ordinary English letters.
fn is_english_compatible_text(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return true;
    }
    letters.iter().all(|c| c.is_ascii_alphabetic())
}

/// True when the STT hallucination filter would blank this text (memory hygiene reuses the
/// exact same rules instead of keeping a second blocklist).
pub(crate) fn looks_hallucinated(text: &str) -> bool {
    !text.trim().is_empty() && apply_hallucination_filter(text).trim().is_empty()
}

/// Filter common Whisper hallucinations on noisy/silent audio.
/// `contains` entries are multi-word junk that never forms a command;
/// `exact` entries are single fragments Whisper emits on pure noise
/// (measured 2026-09-19 on room/TV/conversation clips with nobody speaking:
/// ' Thank you.', ' you', ' BOOAAA!', " It's a", ' out.', ' Oh').
/// Kept OUT deliberately: "i'm sorry" / "i'm not" (dictation-plausible).
fn apply_hallucination_filter(text: &str) -> String {
    evaluate_transcript(text).unwrap_or_default()
}

/// True when NEXUS has a grammar for this sentence. Gibberish and background chatter never parse,
/// so a parse is the strongest proof that the words are a real command, whatever the word list says.
fn is_known_command(text: &str) -> bool {
    crate::intent_parser::parse_deterministic(text).is_some()
        || crate::power_plan::parse_command(text).is_some()
        || crate::watch_power::parse(text).is_some()
        || crate::power_cmd::parse_weak(text).is_some()
        || crate::power_cmd::parse_casual(text).is_some()
}

/// The hallucination filter for text that is only SHOWN while the user still speaks (live captions): the same rules as the
/// final transcript, but none of its per-turn counters, logs or missed-intent records. None means "show nothing".
pub(crate) fn interim_transcript(text: &str) -> Option<String> {
    evaluate_transcript(text).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// `Ok(kept text)` or `Err(reason code)`.
fn evaluate_transcript(text: &str) -> Result<String, u8> {
    let normalized = normalize_english_punctuation(text);
    if !is_english_compatible_text(&normalized) {
        return Err(R_NON_ASCII);
    }
    let lower = normalized.to_lowercase();
    // Multi-word junk Whisper emits on silence / TV audio. Matched anywhere in
    // the transcript, so every entry must be a phrase nobody says as a command.
    // Short ones ("thank you.", "you.", "bye.") are NOT here: as a substring
    // they wiped real speech ("tell mom I love you.", "goodbye.") — they are
    // whole-utterance matches in `exact_fragments` below.
    let hallucinations = [
        "thank you for watching", "thanks for watching", "thank you so much for watching",
        "thanks for listening", "thank you for listening", "see you in the next video",
        "like and subscribe", "don't forget to subscribe", "amara.org",
        "please subscribe", "subscribe to my channel", "booaaa", "and the world is coming",
        "cunzon usarlo", "sarese manguer", "tadrao vara", "yeraddy",
        "subtitles by", "translated by", "all rights reserved",
    ];

    for h in hallucinations.iter() {
        if lower.contains(h) {
            return Err(R_PHRASE);
        }
    }

    let exact_fragments = [
        "you", "oh", "out", "it's a", "thank you", "thanks", "bye", "from the", "in the",
        "of the", "to the", "and then", "and the", "on the", "open drift", "open breath",
    ];
    let bare = lower.trim().trim_end_matches(|c: char| matches!(c, '.' | ',' | '?' | '!'));
    if exact_fragments.contains(&bare) {
        return Err(R_FRAGMENT);
    }

    // Repetition hallucination loop guard, n× general form: any full-phrase
    // repeat with k≥2 identical blocks ("Open breath. Open breath.",
    // "I'm gonna say that." ×3). The old check required an even word count
    // with exact half-split equality, so 3× loops (12 words, uneven thirds)
    // sailed through to cloud chat (live miss 2026-09-29 21:00).
    // Blocks are ≥2 words: single-word repeats ("stop stop stop stop")
    // pass through so emphatic real commands still work.
    let words: Vec<&str> = lower.split_whitespace().collect();
    if is_repetition_loop(&words) {
        tracing::info!("stt: filtered repetition loop hallucination: '{}'", text);
        return Err(R_REPEAT);
    }
    if let Some(kept) = without_repeated_ending(&normalized) {
        // A duplicated closing sentence is a hallucination tell, but a genuine request before it must survive:
        // keep the text without the duplicate only when that remainder is a command the parser acts on.
        if kept.split(|c: char| matches!(c, '.' | '!' | '?')).map(str::trim).any(|sentence| !sentence.is_empty() && is_known_command(sentence)) {
            tracing::info!("stt: dropped a repeated closing sentence, kept '{}'", kept);
            return Ok(kept);
        }
        tracing::info!("stt: filtered repetition loop hallucination: '{}'", text);
        return Err(R_REPEAT);
    }

    // Foreign-script guard (measured 2026-09-19: TV anime audio transcribed
    // as Japanese flowed through as a "command", got answered in Japanese,
    // and crashed Piper). 2+ CJK/Hiragana/Katakana/Hangul chars = background
    // media or non-English speech the English pipeline cannot act on → retry
    // prompt, never an action. Shorter fragments fall to the min-length rule
    // below, same safe direction.
    let cjk_count = text
        .chars()
        .filter(|c| {
            matches!(c,
                '\u{3040}'..='\u{30FF}'   // Hiragana + Katakana
                | '\u{4E00}'..='\u{9FFF}' // CJK Unified Ideographs
                | '\u{AC00}'..='\u{D7AF}' // Hangul Syllables
            )
        })
        .count();
    if cjk_count >= 2 {
        return Err(R_CJK);
    }

    // Latin-gibberish dictionary gate (live miss 2026-09-29 21:00:
    // "Tentang Otor. Post Immortal." — background audio routed to cloud
    // chat and spoken back). 3+ words with <30% common-English tokens is
    // not a command in any supported phrasing → retry. Short transcripts
    // skip this (single-word commands + the P1 validity gate own those).
    // NOTE: no_speech_prob veto deliberately NOT used here — measured
    // dormant (0.000 on every segment with whisper-large-v3-turbo, see
    // verify_confidence); wiring it would add latency for zero effect.
    // A transcript the command parser resolves to a real intent is a command
    // even when its nouns are outside the small dictionary ("list pull
    // requests", "order pizza from dominos" were wiped by this gate). The
    // parser is the same one that will act on it, so nothing gibberish gets
    // through that it would not have acted on anyway.
    let word_count = words.len();
    if word_count >= 3 && english_token_ratio(&words) < 0.30 && !is_known_command(&normalized) {
        tracing::info!("stt: filtered non-English/background gibberish: '{}'", text);
        return Err(R_DICT);
    }

    let alpha_count = normalized.chars().filter(|c| c.is_alphabetic()).count();
    if alpha_count < 2 {
        return Err(R_SHORT);
    }

    Ok(normalized)
}

#[cfg(test)]
mod tests {
    /// Live, by hand: a saved command clip through the second chance (Telugu + Hindi re-read, name, known name or plain
    /// spelling). `NEXUS_CLIP=<wav>` and GROQ_API_KEY (scripts/dictation-bench/with_groq_key.ps1), then
    /// `cargo test --lib live_second_chance -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "calls Groq with a saved clip; run by hand"]
    async fn live_second_chance() {
        let path = std::env::var("NEXUS_CLIP").expect("NEXUS_CLIP");
        let key = std::env::var("GROQ_API_KEY").expect("GROQ_API_KEY");
        let wav = std::fs::read(path).unwrap();
        let samples: Vec<i16> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let start = std::time::Instant::now();
        let heard = super::reheard_names_of(&samples, &key).await;
        let known = crate::vocabulary::closest_known(&heard);
        let plain = heard.first().map(|h| crate::vocabulary::plain_spelling(h));
        println!("heard {heard:?} known {known:?} plain {plain:?} in {} ms", start.elapsed().as_millis());
    }

    /// The name inside the owner's re-read clips of 2026-12-09 ("play Kesariya", "play Husn on Spotify").
    #[test]
    fn the_name_is_cut_out_of_a_reread_command() {
        use super::name_part;
        assert_eq!(name_part("pleke sariyaa").as_deref(), Some("ke sariyaa"));
        assert_eq!(name_part("ple ke saryaa").as_deref(), Some("ke saryaa"));
        assert_eq!(name_part("ple husn aans paadiphens").as_deref(), Some("husn"));
        assert_eq!(name_part("Play Huston and Spotify").as_deref(), Some("huston"));
        assert_eq!(name_part("play tum hi ho on youtube").as_deref(), Some("tum hi ho"));
        assert_eq!(name_part("ple").as_deref(), None);
        assert_eq!(name_part("ple kesriyaa").as_deref(), Some("kesriyaa"));
        assert!(super::has_indic_script("ప్లే కేస్రియా"));
        assert!(super::has_indic_script("प्ले के सर्या"));
        assert!(!super::has_indic_script("play case area"), "the English words again");
        assert_eq!(name_part("").as_deref(), None);
    }

    use super::apply_hallucination_filter;
    use super::{filter_transcript_counted, hallucination_stats};
    use super::{command_time_limit, end_after, stt_unavailable_guidance, within_time_limit, STILL_STARTING, TOO_SLOW};

    /// B10: the local engine's output goes through the same filter as Groq's.
    #[test]
    fn test_local_output_is_filtered() {
        let local = |text: &str| filter_transcript_counted(text);
        assert_eq!(local(" Thank you."), "");
        assert_eq!(local("Thanks for watching!"), "");
        assert_eq!(local("open brave open brave open brave"), "");
        assert_eq!(local("Open Chrome."), "Open Chrome.");
        assert_eq!(local("List pull requests."), "List pull requests.");
        assert_eq!(local(""), "");
        let src = include_str!("stt.rs");
        let command_route = src.split("pub async fn transcribe_local(").nth(1).unwrap().split("async fn local_raw(").next().unwrap();
        assert!(command_route.contains("filter_transcript_counted(&text)"), "the command route filters local output");
    }

    #[test]
    fn dictated_words_are_typed_however_they_read() {
        use super::{evaluate_dictation, last_filter_str};
        let prompt = crate::stt_groq::NEUTRAL_DECODER_PROMPT;
        for said in [
            "Thanks.", "Thank you.", "Bye", "you", "Oh", "in the", "and then", "Ok.",
            "café au lait", "Zoë said hi to Müller.", "I'm sorry. I'm sorry.", "no no no", "see you, see you",
            "Priyanka Venkataraghavan merged the Kubernetes manifests", "Tentang Otor Post Immortal",
            "Translated by Priya yesterday", "All rights reserved by the club", "Please subscribe me to the list",
            "It is exactly as spoken", "Send the audio file", "Open breath. Open breath.", "open drift", "5",
            "नमस्ते दोस्त", "I will transcribe the audio tonight",
        ] {
            assert_eq!(evaluate_dictation(said, prompt).as_deref(), Ok(said.trim()), "dropped dictation: {said} ({})", last_filter_str());
        }
        assert_eq!(evaluate_dictation("  ", prompt), Ok(String::new()));
    }

    #[test]
    fn dictation_drops_only_what_the_engine_writes_on_silence() {
        use super::{evaluate_dictation, R_CJK, R_ECHO, R_PHRASE, R_SHORT};
        let prompt = crate::stt_groq::NEUTRAL_DECODER_PROMPT;
        for (said, why) in [
            ("Thanks for watching!", R_PHRASE),
            ("Thank you for watching.", R_PHRASE),
            ("Subtitles by the Amara.org community", R_PHRASE),
            ("Transcribe this English audio exactly as spoken.", R_ECHO),
            ("Transcribe this English audio.", R_ECHO),
            ("this English audio. Transcribe this English audio.", R_ECHO),
            ("治療が縮まれ出ている。", R_CJK),
            (". . .", R_SHORT),
        ] {
            assert_eq!(evaluate_dictation(said, prompt), Err(why), "{said}");
        }
        // one echoed sentence next to a real one: the real words are kept
        assert!(evaluate_dictation("Transcribe this English audio. Meet me at five.", prompt).is_ok());
    }

    /// Both command paths leave a refusing Groq out, and ask it after all when the local engine fails too.
    #[test]
    fn a_refusing_groq_is_left_out_of_every_command_path() {
        let src = include_str!("stt.rs");
        for (from, to) in [
            ("pub async fn transcribe_audio(", "/// Transcribe audio samples using the full"),
            ("async fn raw_transcript<", "/// What dictation got back"),
        ] {
            let body = src.split(from).nth(1).unwrap().split(to).next().unwrap();
            for needle in ["!groq_key.is_empty() && !groq_refused)", "deepgram_refused(", "groq_after_all("] {
                assert!(body.contains(needle), "{from}: {needle}");
            }
        }
        let dictation = src.split("async fn transcribe_dictation<").nth(1).unwrap().split("fn join_pieces").next().unwrap();
        assert!(dictation.contains("commands_refused(a)"), "the local engine takes one piece at a time");
    }

    #[test]
    fn dictated_words_never_reach_the_log() {
        use super::{loggable, PrivateTurn};
        assert_eq!(loggable("open notepad"), "open notepad");
        {
            let _private = PrivateTurn::new();
            assert_eq!(loggable("my secret"), "<9 chars>");
        }
        assert_eq!(loggable("open notepad"), "open notepad");
        let src = include_str!("stt.rs");
        let route = src.split("pub(crate) async fn transcribe_dictation").nth(1).unwrap().split("/// The words of a sentence").next().unwrap();
        assert!(route.contains("PrivateTurn::new()"), "the dictation route must be private");
        assert!(!route.contains("filter_transcript_counted"), "dictation must not use the command filter");
        for line in route.lines().filter(|l| l.contains("tracing::") || l.contains("println!")) {
            assert!(!line.contains("{text") && !line.contains("{kept}") && !line.contains(", text") && !line.contains(", kept)"), "{line}");
        }
        let groq = include_str!("stt_groq.rs");
        for line in groq.lines().filter(|l| l.contains("tracing::") && l.contains("transcript '")) {
            assert!(line.contains("loggable(&text)"), "{line}");
        }
    }

    #[test]
    fn the_pieces_of_a_long_dictation_become_one_text_and_a_gap_is_never_hidden() {
        use super::{join_pieces, Dictated};
        let ok = |t: &str| Ok(Dictated { text: t.into(), ..Default::default() });
        let none = |why| Ok(Dictated { dropped: Some(why), ..Default::default() });
        assert_eq!(join_pieces(vec![ok("One."), ok(" Two. ")]).unwrap(), Dictated { text: "One. Two.".into(), dropped: None, incomplete: false });
        assert_eq!(join_pieces(vec![ok("One."), none("quiet"), ok("Two.")]).unwrap().text, "One. Two.", "a silent piece is no gap");
        let gap = join_pieces(vec![ok("One."), Err("timeout".into()), ok("Three.")]).unwrap();
        assert!(gap.incomplete && gap.text == "One. Three.");
        assert_eq!(join_pieces(vec![none("quiet"), Err("timeout".into())]), Err("timeout".to_string()));
        assert_eq!(join_pieces(vec![none("quiet"), none("too_short")]).unwrap().dropped, Some("quiet"));
    }

    #[test]
    fn test_local_path_for() {
        use super::local_path_for;
        assert!(local_path_for(true, false), "privacy mode is always local");
        assert!(local_path_for(false, true), "no key → local");
        assert!(local_path_for(true, true));
        assert!(!local_path_for(false, false), "key + cloud allowed → Groq first");
    }

    #[test]
    fn turbo_takes_commands_only_while_the_wake_check_keeps_its_share() {
        use super::turbo_allowed;
        assert!(turbo_allowed(false, None), "nothing known yet: the next reply tells");
        assert!(turbo_allowed(false, Some((41, 100))));
        assert!(!turbo_allowed(false, Some((40, 100))), "two fifths belong to the wake check");
        assert!(!turbo_allowed(false, Some((0, 0))));
        assert!(!turbo_allowed(true, Some((90, 100))), "turbo refuses too, or the key was rejected");
    }

    #[test]
    fn settings_names_the_engine_that_is_really_used() {
        use super::{choose_route, engine_now};
        assert_eq!(engine_now(&choose_route(false, true, true), false), "deepgram");
        assert_eq!(engine_now(&choose_route(false, false, true), false), "groq");
        assert_eq!(engine_now(&choose_route(false, false, true), true), "groq_turbo");
        assert_eq!(engine_now(&choose_route(false, false, false), true), "local");
        assert_eq!(engine_now(&choose_route(true, true, true), false), "local", "privacy mode");
    }

    #[test]
    fn a_weaker_engine_is_announced_for_a_reason_and_once_a_day() {
        use super::{notice_due, weaker_engine_notice, NOTICE_MIN_WAIT_MS};
        assert_eq!(weaker_engine_notice(true, Some(1)).unwrap().0, "key", "the key matters more than any limit");
        assert_eq!(weaker_engine_notice(false, Some(NOTICE_MIN_WAIT_MS)).unwrap().0, "limit");
        assert_eq!(weaker_engine_notice(false, Some(NOTICE_MIN_WAIT_MS - 1)), None, "a limit per minute is over soon");
        assert_eq!(weaker_engine_notice(false, None), None, "a dropped connection is no reason to talk");
        let mut said = std::collections::HashMap::new();
        assert!(notice_due(&mut said, "key", 5));
        assert!(!notice_due(&mut said, "key", 5));
        assert!(notice_due(&mut said, "limit", 5), "another reason");
        assert!(notice_due(&mut said, "key", 6), "another day");
    }

    #[test]
    fn test_stt_unavailable_guidance_names_the_right_fix() {
        let line = |has_key, local_only, rejected| stt_unavailable_guidance("the local speech engine cannot start: x", has_key, local_only, rejected);
        assert!(line(false, true, false).contains("free Groq key"));
        assert!(line(false, false, false).contains("free Groq key"));
        assert!(line(true, true, false).contains("Local STT only"));
        assert!(line(true, false, false).contains("internet"));
        // Never blames the network when the real cause is a missing engine/key.
        assert!(!line(false, true, false).contains("internet"));
        // The owner's laptop on 2026-12-25: a rejected key and no local engine.
        assert!(line(true, false, true).contains("new key"));
        assert!(!line(true, false, true).contains("internet"));
        assert!(stt_unavailable_guidance(&format!("{STILL_STARTING} (20 s)"), true, false, true).contains("say that again"));
        assert!(stt_unavailable_guidance(&format!("{TOO_SLOW} (38 s)"), true, false, false).contains("say that again"));
    }

    /// 2026-12-25 22:55: "thinking" for 101 s, until the owner pressed the key.
    #[tokio::test]
    async fn a_command_never_waits_without_an_end() {
        let never = std::future::pending::<Result<String, String>>();
        let err = end_after(std::time::Duration::from_millis(20), never).await.unwrap_err();
        assert!(err.starts_with(TOO_SLOW));
        assert!(command_time_limit(16_000 * 4) <= std::time::Duration::from_secs(40));
        assert_eq!(within_time_limit(16_000, async { Ok("yes".to_string()) }).await.unwrap(), "yes");
    }

    #[test]
    fn confidence_summary_takes_worst_case_across_segments() {
        use crate::stt_groq::GroqSegment;
        let seg = |lp: f32, ns: f32| GroqSegment { text: String::new(), avg_logprob: lp, no_speech_prob: ns, compression_ratio: 0.0 };
        assert_eq!(super::confidence_summary(&[]), None);
        let (lp, ns) = super::confidence_summary(&[seg(-0.2, 0.01), seg(-0.9, 0.05), seg(-0.4, 0.30)]).unwrap();
        assert!((lp - -0.9).abs() < 1e-6 && (ns - 0.30).abs() < 1e-6);
    }

    #[test]
    fn confidence_line_is_greppable_and_handles_missing_segments() {
        use crate::stt_groq::GroqSegment;
        let line = super::format_confidence_line(
            " open chrome ",
            &[GroqSegment { text: "open chrome".into(), avg_logprob: -0.31, no_speech_prob: 0.02, compression_ratio: 0.0 }],
            16000,
        );
        assert_eq!(
            line,
            "[STT-CONF] dur=1.00s words=2 segs=1 min_avg_logprob=-0.310 max_no_speech=0.020 text='open chrome'"
        );
        let none = super::format_confidence_line("hello", &[], 8000);
        assert!(none.contains("segs=0 (no confidence info)") && none.contains("dur=0.50s"));
    }

    /// Counted wrapper preserves filter semantics and moves the SLO
    /// counters exactly once per turn (empty → hit, speech → total only).
    #[test]
    fn test_counted_wrapper_moves_counters() {
        let (t0, h0) = hallucination_stats();
        assert_eq!(filter_transcript_counted(" Thank you."), "");
        assert_eq!(filter_transcript_counted("Open WhatsApp."), "Open WhatsApp.");
        let (t1, h1) = hallucination_stats();
        assert_eq!(t1 - t0, 2, "two counted turns");
        assert_eq!(h1 - h0, 1, "one filter hit");
        // An already-empty STST reply is not a filter decision.
        assert_eq!(filter_transcript_counted(""), "");
        assert_eq!(filter_transcript_counted("   "), "");
        let (_, h2) = hallucination_stats();
        assert_eq!(h2, h1, "empty raw replies must not count as filter hits");
    }

    /// Turn-packet markers (approach A): reset → codes → wire strings.
    /// The capture receiver is the sole reader; tests pin the mapping.
    #[test]
    fn test_turn_markers_roundtrip() {
        use super::{last_filter_str, last_stt_path_str, reset_turn_markers};
        use super::{LAST_FILTER, LAST_STT_PATH};
        use std::sync::atomic::Ordering;
        reset_turn_markers();
        assert_eq!(last_stt_path_str(), "unknown");
        assert_eq!(last_filter_str(), "none");
        LAST_STT_PATH.store(1, Ordering::Relaxed);
        assert_eq!(last_stt_path_str(), "groq");
        LAST_STT_PATH.store(2, Ordering::Relaxed);
        assert_eq!(last_stt_path_str(), "groq_err_local");
        LAST_STT_PATH.store(5, Ordering::Relaxed);
        assert_eq!(last_stt_path_str(), "short_reject");
        LAST_STT_PATH.store(7, Ordering::Relaxed);
        assert_eq!(last_stt_path_str(), "local_err");
        LAST_FILTER.store(1, Ordering::Relaxed);
        assert_eq!(last_filter_str(), "hallucination");
        reset_turn_markers();
        assert_eq!(last_stt_path_str(), "unknown");
        assert_eq!(last_filter_str(), "none");
    }

    /// Measured noise confabulations (2026-09-19 repro on pure background
    /// clips) are filtered; real commands and dictation pass through.
    #[test]
    fn test_noise_fragments_filtered() {
        for junk in [
            " Thank you.",
            " you",
            " BOOAAA!",
            " It's a",
            " out.",
            " Oh",
            " and the world is coming.",
        ] {
            assert_eq!(apply_hallucination_filter(junk), "", "'{junk}' must filter");
        }
    }

    #[test]
    fn test_real_speech_passes() {
        for real in [
            "Open WhatsApp.",
            "Nexus.",
            "type I'm sorry you feel bad",
            "What's up?",
        ] {
            assert_eq!(apply_hallucination_filter(real), real);
        }
    }

    #[test]
    fn test_english_typography_is_normalized_not_rejected() {
        assert_eq!(
            apply_hallucination_filter("Open “WhatsApp”…"),
            "Open \"WhatsApp\"."
        );
    }

    #[test]
    fn test_non_latin_letters_are_rejected() {
        assert_eq!(apply_hallucination_filter("café society"), "");
        assert_eq!(apply_hallucination_filter("naïve response"), "");
    }

    /// Foreign-script guard: TV-anime Japanese (the exact 2026-09-19
    /// crash transcript) filters to retry; English + single stray chars pass.
    #[test]
    fn test_foreign_script_filtered() {
        assert_eq!(
            apply_hallucination_filter("治療が縮まれ出ている。"),
            ""
        );
        assert_eq!(
            apply_hallucination_filter("治療が短くなっていると感じているのですね。"),
            ""
        );
        assert_eq!(apply_hallucination_filter("Open WhatsApp."), "Open WhatsApp.");
        // single stray CJK char: caught by the min-length rule → retry.
        assert_eq!(apply_hallucination_filter("愛"), "");
    }

    /// n× repetition loops (live misses 2026-09-29 21:00): 2× half-splits
    /// AND 3×+ loops filter; emphatic single-word repeats still pass.
    #[test]
    fn a_repeated_closing_sentence_is_a_hallucination() {
        // Live 2026-10-28 12:49: the owner said a short answer; Groq returned this and it went to the cloud.
        assert_eq!(
            apply_hallucination_filter("It's very nice to know that it's not a person. It's a person. It's a person."),
            ""
        );
        // Real speech with a repeated clause but no repeated closing sentence, and two-sentence emphasis, pass.
        for ok in ["Open the file. Save it. Close it.", "I said no. No."] {
            assert_eq!(apply_hallucination_filter(ok), ok, "'{ok}' must pass");
        }
    }

    #[test]
    fn test_repetition_loop_nx() {
        for junk in [
            "Open breath. Open breath.",
            "I'm gonna say that. I'm gonna say that. I'm gonna say that.",
            "hello hello hello hello",
        ] {
            assert_eq!(apply_hallucination_filter(junk), "", "'{junk}' must filter");
        }
        // Emphatic real speech passes (block-size-1 repeats allowed, and
        // safety-critical repeats never filter — see is_repetition_loop).
        assert_eq!(
            apply_hallucination_filter("stop stop stop stop"),
            "stop stop stop stop"
        );
        assert_eq!(apply_hallucination_filter("no no no no"), "no no no no");
    }

    /// Live miss 2026-10-19 15:05: the user said "practice unattended shutdown" three times and the
    /// dictionary gate blanked every transcript (0 of 4 words in the list), so NEXUS said "didn't catch
    /// that" although Groq had heard the words almost exactly.
    #[test]
    fn real_commands_the_word_list_does_not_know_are_not_blanked() {
        for real in [
            "practice unattended shut down.",
            "allow unattended shutdown",
            "turn off unattended shutdown",
            "shut down my laptop",
            "shut down the laptop",
            "power off the computer",
            "watch this session until it's done",
        ] {
            assert_eq!(apply_hallucination_filter(real), real.trim(), "'{real}' is a command and must pass");
        }
        // ordinary questions made of words the old list lacked
        assert_eq!(
            apply_hallucination_filter("what's the battery percentage"),
            "what's the battery percentage"
        );
    }

    /// The word list can never cover every title, name and place a command contains. These phrases are
    /// accepted by a grammar yet score under 30% on the word list, so ONLY the grammar bypass saves them
    /// (this is what makes the bypass non-vacuous: remove it and this test fails).
    #[test]
    fn a_grammar_match_saves_commands_made_of_names() {
        use super::{english_token_ratio, evaluate_transcript, is_known_command};
        for cmd in [
            "order paneer butter masala",
            "order chicken biryani paradise",
            "search kesariya arijit singh lyrics",
            "ask claude to fix kesariya arijit singh",
            "find kesariya arijit singh",
        ] {
            let words: Vec<&str> = cmd.split_whitespace().collect();
            assert!(english_token_ratio(&words) < 0.30, "'{cmd}' must be unknown to the word list for this test to mean anything");
            assert!(is_known_command(cmd), "'{cmd}' must parse");
            assert_eq!(evaluate_transcript(cmd), Ok(cmd.to_string()), "'{cmd}'");
        }
    }

    /// The bypass is "NEXUS has a grammar for it", so background audio and near-misses of the grammar
    /// still go through the gate and get a specific reason.
    #[test]
    fn the_gate_still_blocks_what_no_grammar_accepts() {
        use super::{evaluate_transcript, R_DICT};
        for junk in [
            "Tentang Otor. Post Immortal.",
            "Cunzon usarlo sarese manguer",
            "Souch Mamek tadrao vara yeraddy",
            "Raktis unobtended chaman",
        ] {
            assert!(evaluate_transcript(junk).is_err(), "'{junk}' must still be blocked");
            assert!(!super::is_known_command(junk), "'{junk}' must not parse as a command");
        }
        for junk in ["Tentang Otor. Post Immortal.", "Raktis unobtended chaman"] {
            assert_eq!(evaluate_transcript(junk), Err(R_DICT), "'{junk}' must be blocked by the dictionary gate");
        }
        // "Raktis unattended shutdown." (the live mishearing of "practice ...") is mostly ordinary words, so
        // it now passes the word-ratio gate; no grammar accepts it, so it can never act, it only reaches chat.
        assert!(evaluate_transcript("Raktis unattended shutdown.").is_ok());
        assert!(!super::is_known_command("Raktis unattended shutdown."));
    }

    /// Every blank carries its own reason (shown in `stt:turn_stats` and the `[STT-DROP]` line).
    #[test]
    fn each_blocked_transcript_names_its_reason() {
        use super::{evaluate_transcript, R_CJK, R_DICT, R_FRAGMENT, R_NON_ASCII, R_PHRASE, R_REPEAT, R_SHORT};
        assert_eq!(evaluate_transcript("café society"), Err(R_NON_ASCII));
        assert_eq!(evaluate_transcript("Thank you for watching"), Err(R_PHRASE));
        assert_eq!(evaluate_transcript("from the"), Err(R_FRAGMENT));
        assert_eq!(evaluate_transcript("Open breath. Open breath."), Err(R_REPEAT));
        // A genuine request followed by a doubled closing sentence keeps the request.
        assert_eq!(
            evaluate_transcript("Open brave. Please do it now. Please do it now."),
            Ok("Open brave. Please do it now.".to_string())
        );
        assert_eq!(
            evaluate_transcript("What is on my calendar? Please read it now. Please read it now."),
            Ok("What is on my calendar? Please read it now.".to_string())
        );
        assert_eq!(
            evaluate_transcript("It's very nice to know that it's not a person. It's a person. It's a person."),
            Err(R_REPEAT),
            "a hallucination whose remainder is no command is still blocked"
        );
        assert_eq!(evaluate_transcript("Tentang Otor. Post Immortal."), Err(R_DICT));
        assert_eq!(evaluate_transcript("x"), Err(R_SHORT));
        assert!(evaluate_transcript("open brave").is_ok());
        let _ = R_CJK;
    }

    #[test]
    fn the_counted_wrapper_stores_the_specific_reason() {
        use super::{last_filter_str, reset_turn_markers};
        reset_turn_markers();
        assert_eq!(filter_transcript_counted("Tentang Otor. Post Immortal."), "");
        assert_eq!(last_filter_str(), "dict_gate");
        reset_turn_markers();
        assert_eq!(filter_transcript_counted("practice unattended shut down."), "practice unattended shut down.");
        assert_eq!(last_filter_str(), "none");
        reset_turn_markers();
    }

    /// Latin-gibberish dictionary gate: background audio with (almost) no
    /// English tokens filters; every real command family passes, including
    /// contacts/repos the dictionary can't know (ratio, not blacklist).
    #[test]
    fn test_latin_gibberish_gate() {
        for junk in [
            "Tentang Otor. Post Immortal.",
            "Cunzon usarlo sarese manguer",
            "Souch Mamek tadrao vara yeraddy",
        ] {
            assert_eq!(apply_hallucination_filter(junk), "", "'{junk}' must filter");
        }
        for real in [
            "open brave",
            "open a new tab",
            "switch to tab 3",
            "close tab 5",
            "ghost mode",
            "message mummy",
            "open chat with mom",
            "type hello world",
            "press enter",
            "what is the capital of france",
            "analyse PR 24 in zync",
            "send mom a whatsapp message saying I'll be late",
        ] {
            assert_eq!(apply_hallucination_filter(real), real, "'{real}' must pass");
        }
    }

    /// Task ST: Full truth table for choose_route (8 combinations).
    #[test]
    fn test_choose_route_truth_table_all_combinations() {
        use super::{choose_route, SttEngine};

        // Privacy mode always yields only Local
        assert_eq!(choose_route(true, true, true), vec![SttEngine::Local]);
        assert_eq!(choose_route(true, true, false), vec![SttEngine::Local]);
        assert_eq!(choose_route(true, false, true), vec![SttEngine::Local]);
        assert_eq!(choose_route(true, false, false), vec![SttEngine::Local]);

        // Non-privacy routes based on available provider keys
        assert_eq!(
            choose_route(false, true, true),
            vec![SttEngine::Deepgram, SttEngine::Groq, SttEngine::Local]
        );
        assert_eq!(
            choose_route(false, true, false),
            vec![SttEngine::Deepgram, SttEngine::Local]
        );
        assert_eq!(
            choose_route(false, false, true),
            vec![SttEngine::Groq, SttEngine::Local]
        );
        assert_eq!(
            choose_route(false, false, false),
            vec![SttEngine::Local]
        );
    }

    /// Task ST: Privacy guarantee — local_only == true NEVER yields a cloud step.
    #[test]
    fn test_privacy_mode_never_yields_cloud_step() {
        use super::{choose_route, SttEngine};
        for has_deepgram in [false, true] {
            for has_groq in [false, true] {
                let plan = choose_route(true, has_deepgram, has_groq);
                assert!(
                    !plan.contains(&SttEngine::Deepgram),
                    "privacy mode must never route to Deepgram (keys: dg={has_deepgram}, groq={has_groq})"
                );
                assert!(
                    !plan.contains(&SttEngine::Groq),
                    "privacy mode must never route to Groq (keys: dg={has_deepgram}, groq={has_groq})"
                );
                assert_eq!(plan, vec![SttEngine::Local]);
            }
        }
    }

    /// Task ST: Fallback decision on transient/server errors vs client/invalid audio errors.
    #[test]
    fn test_should_fall_back_classification() {
        use super::{should_fall_back, SttError};

        // Network error -> fall back
        assert!(should_fall_back(&SttError::Network("connection reset".to_string())));
        // 429 Rate limit -> fall back
        assert!(should_fall_back(&SttError::RateLimited));
        // 401 Unauthorized -> fall back
        assert!(should_fall_back(&SttError::Unauthorized));
        // 5xx Server error -> fall back
        assert!(should_fall_back(&SttError::ServerError(500)));
        assert!(should_fall_back(&SttError::ServerError(502)));
        assert!(should_fall_back(&SttError::ServerError(503)));
        // Timeout -> fall back
        assert!(should_fall_back(&SttError::Timeout));
        // Empty cloud transcript -> fall back
        assert!(should_fall_back(&SttError::EmptyCloudTranscript));
        // Generic cloud error -> fall back
        assert!(should_fall_back(&SttError::Other("unknown error".to_string())));

        // Invalid audio or too short -> do NOT call downstream engines
        assert!(!should_fall_back(&SttError::InvalidAudio("unsupported format".to_string())));
        assert!(!should_fall_back(&SttError::TooShort { samples: 100, min_samples: 3200 }));

        // Test parser from message
        assert_eq!(SttError::from_error_message("429 Too Many Requests"), SttError::RateLimited);
        assert_eq!(SttError::from_error_message("Groq rate limit hit (2,000 req/day free tier)"), SttError::RateLimited);
        assert_eq!(SttError::from_error_message("Groq API key invalid — check Settings"), SttError::Unauthorized);
        assert_eq!(SttError::from_error_message("401 Unauthorized"), SttError::Unauthorized);
        assert_eq!(SttError::from_error_message("Groq STT error 500: internal server error"), SttError::ServerError(500));
        assert_eq!(SttError::from_error_message("Request timed out after 15s"), SttError::Timeout);
        assert_eq!(SttError::from_error_message("empty transcript received"), SttError::EmptyCloudTranscript);
        assert_eq!(SttError::from_error_message("Invalid audio: not 16 kHz mono"), SttError::InvalidAudio("Invalid audio: not 16 kHz mono".into()));
        // a provider rejecting the file is not our validation: it must still fall back to the local engine
        let provider = SttError::from_error_message("Groq STT error 400: invalid audio mime type");
        assert!(should_fall_back(&provider), "{provider:?}");
        assert!(should_fall_back(&SttError::from_error_message("mime error from provider")));
        assert_eq!(SttError::from_error_message("audio buffer too short"), SttError::TooShort { samples: 0, min_samples: 3200 });
        assert_eq!(SttError::from_error_message("Empty audio"), SttError::TooShort { samples: 0, min_samples: 3200 });
    }

    /// Task ST: Pre-gate boundary tests at exactly 3199, 3200, 3201 samples.
    #[test]
    fn test_pre_gate_sample_count_boundaries() {
        use super::{check_audio_pre_gate, AudioPreGate};

        // Constant amplitude 164 gives RMS = 164 / 32768 = ~0.0050049 > 0.005
        let make_buf = |len: usize| vec![164i16; len];

        assert_eq!(
            check_audio_pre_gate(&make_buf(3199)),
            AudioPreGate::TooShort,
            "3199 samples is below 3200 minimum (200ms at 16kHz)"
        );
        assert_eq!(
            check_audio_pre_gate(&make_buf(3200)),
            AudioPreGate::Pass,
            "3200 samples exactly meets 200ms threshold"
        );
        assert_eq!(
            check_audio_pre_gate(&make_buf(3201)),
            AudioPreGate::Pass,
            "3201 samples passes length threshold"
        );
    }

    /// Task ST: Pre-gate RMS energy boundary tests at 0.00499, 0.005, 0.00501.
    #[test]
    fn test_pre_gate_rms_energy_boundaries() {
        use super::{audio_rms, check_audio_pre_gate, AudioPreGate};

        // Construct 3200-sample buffers with precise RMS values:
        // Amplitude 163 -> RMS = 163 / 32768.0 = 0.004974 < 0.005
        let low_buf = vec![163i16; 3200];
        let low_rms = audio_rms(&low_buf);
        assert!(low_rms < 0.005, "low_rms must be < 0.005: {low_rms}");
        assert_eq!(check_audio_pre_gate(&low_buf), AudioPreGate::LowEnergy);

        // Amplitude 164 -> RMS = 164 / 32768.0 = 0.00500488 > 0.005
        let pass_buf = vec![164i16; 3200];
        let pass_rms = audio_rms(&pass_buf);
        assert!(pass_rms >= 0.005, "pass_rms must be >= 0.005: {pass_rms}");
        assert_eq!(check_audio_pre_gate(&pass_buf), AudioPreGate::Pass);

        // Amplitude 200 -> RMS = 200 / 32768.0 = 0.00610 > 0.00501
        let high_buf = vec![200i16; 3200];
        assert_eq!(check_audio_pre_gate(&high_buf), AudioPreGate::Pass);
    }

    /// Task ST: Silence, click, empty buffer, and NaN handling in pre-gate.
    #[test]
    fn test_pre_gate_silence_click_nan_empty_buffers() {
        use super::{audio_rms, check_audio_pre_gate, AudioPreGate};

        // Silence (all zeros) -> low energy
        let silence = vec![0i16; 3200];
        assert_eq!(audio_rms(&silence), 0.0);
        assert_eq!(check_audio_pre_gate(&silence), AudioPreGate::LowEnergy);

        // Single click impulse: 1 sample at 2000 amplitude, rest 3199 silence
        // RMS = sqrt((2000/32768)^2 / 3200) = ~0.00108 < 0.005
        let mut click = vec![0i16; 3200];
        click[0] = 2000;
        let click_rms = audio_rms(&click);
        assert!(click_rms < 0.005, "single click RMS {click_rms} should be < 0.005");
        assert_eq!(check_audio_pre_gate(&click), AudioPreGate::LowEnergy);

        // Empty buffer -> TooShort, no panic
        assert_eq!(audio_rms(&[]), 0.0);
        assert_eq!(check_audio_pre_gate(&[]), AudioPreGate::TooShort);
    }

    /// Task ST: Hallucination filter table of 40 inputs (20 removed, 20 kept).
    /// Reviews "thank you" behavior: isolated "thank you" is filtered as an exact noise fragment,
    /// while genuine conversational responses like "thank you very much" and "thank you nexus" pass.
    #[test]
    fn test_hallucination_filter_40_cases_table() {
        use super::apply_hallucination_filter;

        // 20 inputs that MUST be removed (blanked to "")
        let removed_cases = [
            "thank you for watching",
            "thanks for watching",
            "please subscribe",
            "subscribe to my channel",
            "all rights reserved",
            "subtitles by",
            "translated by",
            "booaaa",
            "and the world is coming",
            // Isolated "thank you" / "thanks" are Whisper noise fragments on silence/TV
            "thank you",
            "thanks",
            "from the",
            "to the",
            "open breath. open breath.",
            "open notepad open notepad open notepad",
            "I'm gonna say that. I'm gonna say that. I'm gonna say that.",
            "café society",
            "治療が短くなっている",
            "12345",
            "Tentang Otor. Post Immortal.",
        ];

        for junk in removed_cases {
            assert_eq!(
                apply_hallucination_filter(junk),
                "",
                "Hallucination filter must remove '{junk}'"
            );
        }

        // 20 real commands and genuine phrases that MUST be kept
        let kept_cases = [
            "open notepad",
            "open brave",
            "open a new tab",
            "switch to tab 3",
            "close tab 5",
            "ghost mode",
            "shut down my laptop",
            "restart the computer",
            "type hello world",
            "press enter",
            "what time is it",
            "what's the weather today",
            "order food",
            "analyse PR 24 in zync",
            "stop stop stop stop",
            "cancel cancel cancel cancel",
            "no no no no",
            // Genuine conversational replies containing gratitude with context pass through
            "thank you very much",
            "thank you nexus",
            "practice unattended shutdown",
        ];

        for cmd in kept_cases {
            let res = apply_hallucination_filter(cmd);
            assert!(
                !res.is_empty(),
                "Hallucination filter must keep valid command '{cmd}'"
            );
        }
    }

    /// Task ST: Repetition loops of different lengths (2x2, 3x2, 2x3, 3x3, 2x4, 3x4).
    /// Emphatic safety-critical single-word repeats must pass.
    #[test]
    fn test_hallucination_filter_repetition_loops_various_lengths() {
        use super::apply_hallucination_filter;

        // 2-word block, 2 repeats (len 4)
        assert_eq!(apply_hallucination_filter("open drift open drift"), "");
        // 2-word block, 3 repeats (len 6)
        assert_eq!(apply_hallucination_filter("open notepad open notepad open notepad"), "");
        // 3-word block, 2 repeats (len 6)
        assert_eq!(apply_hallucination_filter("open a tab open a tab"), "");
        // 3-word block, 3 repeats (len 9)
        assert_eq!(apply_hallucination_filter("switch the tab switch the tab switch the tab"), "");
        // 4-word block, 2 repeats (len 8)
        assert_eq!(apply_hallucination_filter("what is the time what is the time"), "");
        // 4-word block, 3 repeats (len 12)
        assert_eq!(
            apply_hallucination_filter("I'm gonna say that. I'm gonna say that. I'm gonna say that."),
            ""
        );

        // Safety-critical single word repeats pass
        assert_eq!(apply_hallucination_filter("stop stop stop stop"), "stop stop stop stop");
        assert_eq!(apply_hallucination_filter("cancel cancel cancel cancel"), "cancel cancel cancel cancel");

        // Non-safety single-word repeats filter
        assert_eq!(apply_hallucination_filter("hello hello hello hello"), "");
    }

    /// Task ST: Mixed case and punctuation normalization in hallucination filter.
    #[test]
    fn test_hallucination_filter_mixed_case_and_punctuation() {
        use super::apply_hallucination_filter;

        assert_eq!(apply_hallucination_filter("OPEN NOTEPAD"), "OPEN NOTEPAD");
        assert_eq!(apply_hallucination_filter("Open Brave."), "Open Brave.");
        assert_eq!(apply_hallucination_filter("What's up?"), "What's up?");
        // Typographical punctuation normalization
        assert_eq!(apply_hallucination_filter("Open “WhatsApp”…"), "Open \"WhatsApp\".");
    }

    /// Task ST: Text with only digits is rejected (fewer than 2 alphabetic characters).
    #[test]
    fn test_hallucination_filter_digits_only_rejected() {
        use super::apply_hallucination_filter;

        assert_eq!(apply_hallucination_filter("12345"), "");
        assert_eq!(apply_hallucination_filter("999"), "");
        assert_eq!(apply_hallucination_filter("42"), "");
        assert_eq!(apply_hallucination_filter("0"), "");
    }

    /// Task ST: WAV encoding for upload header fields (sample rate 16000, mono, 16-bit PCM).
    #[test]
    fn test_wav_encoding_header_fields_mono_16bit_16000hz() {
        use super::encode_wav_for_upload;

        let samples = vec![100i16; 160];
        let wav = encode_wav_for_upload(&samples, 16000).expect("valid wav encoding");

        // Magic markers
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");

        // Format chunk size (16 for PCM)
        let fmt_chunk_size = u32::from_le_bytes([wav[16], wav[17], wav[18], wav[19]]);
        assert_eq!(fmt_chunk_size, 16);

        // Audio format = 1 (PCM)
        let audio_format = u16::from_le_bytes([wav[20], wav[21]]);
        assert_eq!(audio_format, 1);

        // Num channels = 1 (mono)
        let channels = u16::from_le_bytes([wav[22], wav[23]]);
        assert_eq!(channels, 1);

        // Sample rate = 16000
        let sample_rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        assert_eq!(sample_rate, 16000);

        // Byte rate = sample_rate * channels * bits/8 = 16000 * 1 * 16 / 8 = 32000
        let byte_rate = u32::from_le_bytes([wav[28], wav[29], wav[30], wav[31]]);
        assert_eq!(byte_rate, 32000);

        // Block align = channels * bits/8 = 1 * 16 / 8 = 2
        let block_align = u16::from_le_bytes([wav[32], wav[33]]);
        assert_eq!(block_align, 2);

        // Bits per sample = 16
        let bits_per_sample = u16::from_le_bytes([wav[34], wav[35]]);
        assert_eq!(bits_per_sample, 16);
    }

    /// Task ST: WAV encoding length field matches exact data size.
    #[test]
    fn test_wav_encoding_length_field_matches_data() {
        use super::encode_wav_for_upload;

        for count in [10, 100, 3200, 8000] {
            let samples = vec![50i16; count];
            let wav = encode_wav_for_upload(&samples, 16000).expect("valid wav");
            let data_size = (count * 2) as u32;

            // RIFF chunk size at bytes 4..8 = 36 + data_size
            let riff_size = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]);
            assert_eq!(riff_size, 36 + data_size);

            // Data chunk size at bytes 40..44 = data_size
            let read_data_size = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]);
            assert_eq!(read_data_size, data_size);

            assert_eq!(wav.len(), 44 + (count * 2));
        }
    }

    /// Task ST: A buffer of 0 samples is refused for upload.
    #[test]
    fn test_wav_encoding_refuses_empty_buffer() {
        use super::encode_wav_for_upload;

        let empty: Vec<i16> = Vec::new();
        let res = encode_wav_for_upload(&empty, 16000);
        assert!(res.is_err(), "A buffer of 0 samples must be refused for upload");
    }

    /// Task ST: Odd sample counts work and produce correct WAV encoding.
    #[test]
    fn test_wav_encoding_odd_sizes_work() {
        use super::encode_wav_for_upload;

        for count in [1, 3199, 3201] {
            let samples = vec![42i16; count];
            let wav = encode_wav_for_upload(&samples, 16000).expect("odd size wav");
            let data_size = (count * 2) as u32;

            let riff_size = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]);
            assert_eq!(riff_size, 36 + data_size);

            let read_data_size = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]);
            assert_eq!(read_data_size, data_size);
            assert_eq!(wav.len(), 44 + (count * 2));
        }
}

    /// Real commands the speech engine transcribed correctly must reach the
    /// parser (audit defect 11, confirmed offline: "list pull requests" and
    /// "order pizza from dominos" were wiped by the dictionary gate; "tell mom
    /// I love you." by the "you." substring). Whisper adds the trailing period.
    #[test]
    fn test_real_commands_survive_the_filter() {
        for real in [
            "List pull requests.",
            "order pizza from dominos",
            "Order pizza from Dominos.",
            "Order biryani.",
            "Search for shoes on Amazon.",
            "Merge PR 23 in zync.",
            "Tell mom I love you.",
            "Send mummy a WhatsApp message saying hi.",
            "I love you.",
            "Thank you. Open Chrome.",
            "Say goodbye.",
            "Good morning.",
            // Live run 2026-11-14: dropped by the dictionary gate before the fix.
            "Let's reverse engineer this website.",
            "Reverse engineer this website.",
        ] {
            assert_eq!(apply_hallucination_filter(real), normalized(real), "'{real}' must pass");
        }
    }

    /// The wholly-hallucinated forms still go, including the YouTube-outro
    /// family that previously leaked.
    #[test]
    fn test_youtube_outro_hallucinations_filtered() {
        for junk in [
            "Thank you.",
            "Thank you",
            "You.",
            "Bye.",
            "Bye",
            "Thanks for watching!",
            "Thank you so much for watching.",
            "See you in the next video.",
            "Don't forget to like and subscribe.",
            "Thanks for listening.",
            "Subtitles by the Amara.org community",
            "Thank you. Thank you.",
        ] {
            assert_eq!(apply_hallucination_filter(junk), "", "'{junk}' must filter");
        }
    }

    /// The parser exemption must not reopen the gibberish gate: nonsense that
    /// the parser cannot act on is still dropped.
    #[test]
    fn test_gibberish_still_dropped_with_parser_exemption() {
        for junk in [
            "Tentang Otor. Post Immortal.",
            "Souch Mamek tadrao vara",
            "blargle wargle xyz",
            "asdkfjhasd qwerty zxcv",
        ] {
            assert_eq!(apply_hallucination_filter(junk), "", "'{junk}' must filter");
        }
    }

    fn normalized(s: &str) -> String {
        super::normalize_english_punctuation(s)
    }
}
