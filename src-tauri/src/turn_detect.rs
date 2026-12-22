//! Smart Turn v3.2 end-of-turn detector (pipecat-ai/smart-turn, BSD-2-Clause).
//!
//! Used by the capture endpoint (`wakeword_oww::smart_turn_poll`), on by default (`smartTurn`).
//!
//! Pipeline (mirrors the reference `inference.py` + `audio_utils.py`):
//!   last ≤8 s of 16 kHz mono f32 → zeros in FRONT up to 8 s (the audio ends at the end of the window) →
//!   zero-mean/unit-var over the whole window → Whisper log-mel (80 × 800) → ONNX → P(turn complete).
//! The padding side matters: with the zeros behind the audio the model says "complete" to 21 % of unfinished real
//! sentences instead of 13 % at 400 ms of silence, and to nearly every short one (docs/changes/262-...).
//! The model already outputs a probability; ≥ 0.5 means "complete".

use std::path::Path;

pub const SAMPLE_RATE: usize = 16_000;
pub const WINDOW_SAMPLES: usize = 8 * SAMPLE_RATE;
const N_FFT: usize = 400;
const HOP: usize = 160;
const N_FREQ: usize = N_FFT / 2 + 1; // 201
pub const N_MELS: usize = 80;
pub const N_FRAMES: usize = WINDOW_SAMPLES / HOP; // 800 (801 STFT frames, last dropped)

// ── Slaney mel scale (matches HF `mel_filter_bank(norm="slaney", mel_scale="slaney")`) ──
fn hz_to_mel(f: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    let min_log_mel = MIN_LOG_HZ / F_SP;
    let logstep = (6.4f64).ln() / 27.0;
    if f >= MIN_LOG_HZ {
        min_log_mel + (f / MIN_LOG_HZ).ln() / logstep
    } else {
        f / F_SP
    }
}

fn mel_to_hz(m: f64) -> f64 {
    const F_SP: f64 = 200.0 / 3.0;
    const MIN_LOG_HZ: f64 = 1000.0;
    let min_log_mel = MIN_LOG_HZ / F_SP;
    let logstep = (6.4f64).ln() / 27.0;
    if m >= min_log_mel {
        MIN_LOG_HZ * (logstep * (m - min_log_mel)).exp()
    } else {
        F_SP * m
    }
}

/// `[N_MELS][N_FREQ]` triangular filterbank, Slaney-normalised, 0–8 kHz.
fn mel_filters() -> Vec<[f32; N_FREQ]> {
    let fft_freqs: Vec<f64> = (0..N_FREQ)
        .map(|i| i as f64 * (SAMPLE_RATE as f64 / 2.0) / (N_FREQ - 1) as f64)
        .collect();
    let (mel_min, mel_max) = (hz_to_mel(0.0), hz_to_mel(SAMPLE_RATE as f64 / 2.0));
    let filter_freqs: Vec<f64> = (0..N_MELS + 2)
        .map(|i| mel_to_hz(mel_min + (mel_max - mel_min) * i as f64 / (N_MELS + 1) as f64))
        .collect();
    let diff: Vec<f64> = filter_freqs.windows(2).map(|w| w[1] - w[0]).collect();
    (0..N_MELS)
        .map(|m| {
            let enorm = 2.0 / (filter_freqs[m + 2] - filter_freqs[m]);
            let mut row = [0f32; N_FREQ];
            for (k, &f) in fft_freqs.iter().enumerate() {
                let down = -(filter_freqs[m] - f) / diff[m];
                let up = (filter_freqs[m + 2] - f) / diff[m + 1];
                row[k] = (down.min(up).max(0.0) * enorm) as f32;
            }
            row
        })
        .collect()
}

struct Tables {
    window: Vec<f64>,
    fft: std::sync::Arc<dyn rustfft::Fft<f64>>,
    filters: Vec<[f32; N_FREQ]>,
}

fn tables() -> &'static Tables {
    static T: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let window: Vec<f64> = (0..N_FFT)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N_FFT as f64).cos())
            .collect();
        let fft = rustfft::FftPlanner::<f64>::new().plan_fft_forward(N_FFT);
        Tables { window, fft, filters: mel_filters() }
    })
}

/// Whisper-style log-mel for up to 8 s of 16 kHz audio → row-major `[80 × 800]`.
/// Puts the zeros in front of short audio, then normalises over the whole window, as the reference does.
pub fn log_mel(samples: &[f32]) -> Vec<f32> {
    // Keep the last 8 s; short audio goes to the END of the window.
    let s = if samples.len() > WINDOW_SAMPLES {
        &samples[samples.len() - WINDOW_SAMPLES..]
    } else {
        samples
    };
    let mut wave = vec![0f32; WINDOW_SAMPLES];
    wave[WINDOW_SAMPLES - s.len()..].copy_from_slice(s);
    let n = WINDOW_SAMPLES as f64;
    let mean = wave.iter().map(|&x| x as f64).sum::<f64>() / n;
    let var = wave.iter().map(|&x| (x as f64 - mean).powi(2)).sum::<f64>() / n;
    let inv = 1.0 / (var + 1e-7).sqrt();
    for d in wave.iter_mut() {
        *d = ((*d as f64 - mean) * inv) as f32;
    }

    // Reflect-pad N_FFT/2 each side (STFT center=True).
    let pad = N_FFT / 2;
    let mut padded = Vec::with_capacity(WINDOW_SAMPLES + 2 * pad);
    for i in (1..=pad).rev() {
        padded.push(wave[i]);
    }
    padded.extend_from_slice(&wave);
    for i in 1..=pad {
        padded.push(wave[WINDOW_SAMPLES - 1 - i]);
    }

    let Tables { window, fft, filters } = tables();

    let mut mel = vec![0f32; N_MELS * N_FRAMES];
    let mut power = [0f64; N_FREQ];
    let mut buf = [rustfft::num_complex::Complex::new(0.0f64, 0.0f64); N_FFT];
    for f in 0..N_FRAMES {
        let off = f * HOP;
        for t in 0..N_FFT {
            buf[t] = rustfft::num_complex::Complex::new(padded[off + t] as f64 * window[t], 0.0);
        }
        fft.process(&mut buf);
        for k in 0..N_FREQ {
            power[k] = buf[k].norm_sqr();
        }
        for m in 0..N_MELS {
            let mut acc = 0f64;
            for k in 0..N_FREQ {
                acc += filters[m][k] as f64 * power[k];
            }
            mel[m * N_FRAMES + f] = acc.max(1e-10).log10() as f32;
        }
    }

    // Whisper dynamic-range clamp + scale.
    let max = mel.iter().cloned().fold(f32::MIN, f32::max);
    for v in mel.iter_mut() {
        *v = (v.max(max - 8.0) + 4.0) / 4.0;
    }
    mel
}

/// Loaded Smart Turn model (ONNX Runtime — tract 0.23 cannot analyse the quantized Conv1d).
/// ~tens of ms per call on CPU: NOT for the audio callback — run from a worker thread
/// once trailing silence has persisted.
pub struct TurnDetector {
    session: std::sync::Mutex<ort::session::Session>,
}

impl TurnDetector {
    pub fn load(path: &Path) -> Result<Self, String> {
        let session = ort::session::Session::builder()
            .map_err(|e| format!("smart-turn: session builder: {e}"))?
            .commit_from_file(path)
            .map_err(|e| format!("smart-turn: load failed: {e}"))?;
        Ok(Self { session: std::sync::Mutex::new(session) })
    }

    /// P(turn complete) in [0,1] for the most recent ≤8 s of 16 kHz mono audio.
    pub fn predict(&self, samples: &[f32]) -> Result<f32, String> {
        let mel = log_mel(samples);
        let input = ort::value::Tensor::<f32>::from_array(([1usize, N_MELS, N_FRAMES], mel.into_boxed_slice()))
            .map_err(|e| format!("smart-turn: tensor: {e}"))?;
        let mut session = self.session.lock().map_err(|_| "smart-turn: poisoned".to_string())?;
        let outputs = session
            .run(ort::inputs!["input_features" => input])
            .map_err(|e| format!("smart-turn: run failed: {e}"))?;
        let (_, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("smart-turn: extract: {e}"))?;
        data.first().copied().ok_or_else(|| "smart-turn: empty output".to_string())
    }
}

/// Pure endpoint policy: combine the model with the existing silence counter.
/// `silence_chunks` are 80 ms chunks of trailing silence (same unit as `STT_SILENCE_CHUNKS`).
/// * Below `min_silence_chunks` never ask the model (avoid cutting mid-word).
/// * At/above `hard_limit_chunks` always stop (fallback = today's behaviour).
/// * In between, stop only when the model says the turn is complete.
pub fn should_end_turn(
    silence_chunks: u32,
    min_silence_chunks: u32,
    hard_limit_chunks: u32,
    prob_complete: Option<f32>,
    threshold: f32,
) -> bool {
    if silence_chunks >= hard_limit_chunks {
        return true;
    }
    if silence_chunks < min_silence_chunks {
        return false;
    }
    matches!(prob_complete, Some(p) if p >= threshold)
}

/// How eagerly the assistant ends the user's turn (mirrors the OpenAI Realtime `semantic_vad`
/// `eagerness` concept: low = let the user take their time, high = answer as soon as possible).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eagerness {
    Low,
    Medium,
    High,
}

impl Eagerness {
    /// Unknown / empty strings fall back to `Medium` (never fail on a typo in settings.json).
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "low" => Eagerness::Low,
            "high" => Eagerness::High,
            _ => Eagerness::Medium,
        }
    }
}

/// Smart-Turn endpoint policy in 80 ms capture chunks. Smart Turn can only end a turn EARLIER than
/// the existing silence rule (never before `min_silence_chunks`) or hold it open LONGER when the
/// model says the speaker is not finished (`patient_chunks`). Between the two thresholds the silence rule decides.
/// Medium was chosen on 538 real English recordings (docs/changes/262-...).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnPolicy {
    /// Ask the model after this much silence. Earlier than `min_silence_chunks`, so that the answer is there in time.
    pub ask_after_chunks: u32,
    /// Never end a turn before this much silence.
    pub min_silence_chunks: u32,
    /// "Finished" from here on: end the turn early.
    pub end_threshold: f32,
    /// "Not finished" below this: hold the turn open up to `patient_chunks`.
    pub hold_below: f32,
    pub patient_chunks: u32,
}

pub fn policy_for(e: Eagerness) -> TurnPolicy {
    match e {
        // 240 ms earliest stop, permissive; holds open to at most 800 ms.
        Eagerness::High => TurnPolicy {
            ask_after_chunks: 2, min_silence_chunks: 3, end_threshold: 0.5, hold_below: 0.3, patient_chunks: 10,
        },
        // 240 ms earliest stop when clearly finished; holds open to ~1.2 s when not.
        Eagerness::Medium => TurnPolicy {
            ask_after_chunks: 2, min_silence_chunks: 3, end_threshold: 0.7, hold_below: 0.5, patient_chunks: 15,
        },
        // Never ends earlier than the silence rule; holds open to ~1.8 s unless clearly finished.
        Eagerness::Low => TurnPolicy {
            ask_after_chunks: 2, min_silence_chunks: 7, end_threshold: 0.7, hold_below: 0.7, patient_chunks: 22,
        },
    }
}

/// Ask the model now? Once early in each silence run, then every 3 chunks. `last` is the silence at the previous
/// question in this run, 0 = not asked yet.
pub fn should_ask(silence_chunks: u32, last: u32, pol: &TurnPolicy) -> bool {
    silence_chunks >= pol.ask_after_chunks && (last == 0 || silence_chunks >= last + 3)
}

/// End the turn now? (model verdict for the CURRENT silence run + enough trailing silence)
pub fn smart_end(silence_chunks: u32, pol: &TurnPolicy, prob_complete: Option<f32>) -> bool {
    silence_chunks >= pol.min_silence_chunks
        && matches!(prob_complete, Some(p) if p >= pol.end_threshold)
}

/// Silence limit to use: if the model says the speaker is NOT finished, hold the turn open to at
/// least `patient_chunks`; otherwise leave the existing limit untouched.
pub fn extended_limit(base_limit: u32, pol: &TurnPolicy, prob_complete: Option<f32>) -> u32 {
    match prob_complete {
        Some(p) if p < pol.hold_below => base_limit.max(pol.patient_chunks),
        _ => base_limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic wave also generated by the Python reference (HF WhisperFeatureExtractor).
    fn synth() -> Vec<f32> {
        (0..40_000)
            .map(|i| {
                let t = i as f64;
                let a = 0.3 * (2.0 * std::f64::consts::PI * 440.0 * t / 16000.0).sin();
                let b = 0.2
                    * (2.0 * std::f64::consts::PI * 1234.5 * t / 16000.0).sin()
                    * (1.0 + (2.0 * std::f64::consts::PI * 3.0 * t / 16000.0).sin())
                    * 0.5;
                (a + b) as f32
            })
            .collect()
    }

    fn at(m: &[f32], mel: usize, frame: usize) -> f32 {
        m[mel * N_FRAMES + frame]
    }

    #[test]
    fn log_mel_matches_hf_reference() {
        let m = log_mel(&synth());
        assert_eq!(m.len(), N_MELS * N_FRAMES);
        let tol = 2e-3;
        for &(mel, fr, want) in &[
            (0usize, 550usize, 1.190844f32),
            (12, 670, 1.627970),
            (25, 749, -0.123696),
            (30, 775, 0.143273),
            (60, 799, 0.013608),
            (10, 549, 0.701677),
            (5, 10, -0.227348), // the silence in front
        ] {
            let got = at(&m, mel, fr);
            assert!((got - want).abs() < tol, "({mel},{fr}) got {got} want {want}");
        }
        // the 2.5 s of audio sit in the last 250 frames, not the first
        let late: f64 = (0..N_MELS)
            .flat_map(|mm| (550..N_FRAMES).map(move |f| (mm, f)))
            .map(|(mm, f)| at(&m, mm, f) as f64)
            .sum();
        assert!((late - (-217.345695)).abs() < 2.0, "late sum {late}");
        let all: f64 = m.iter().map(|&x| x as f64).sum();
        assert!((all - (-10182.509423)).abs() < 5.0, "total sum {all}");
    }

    /// Model sanity. NOTE: probabilities are NOT pinned to a reference value — this quantized
    /// model is unstable on out-of-distribution input (a pure tone gave 0.118 in Python onnxruntime
    /// vs 0.171 in Rust `ort` from byte-identical features). On real speech clips the two runtimes
    /// agreed to ~0.01 (see docs/research/jarvis-landscape/03-smart-turn-prototype-2026-10-04.md).
    /// Feature parity is pinned by `log_mel_matches_hf_reference` instead.
    #[test]
    fn model_loads_and_runs() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/smart_turn/smart-turn-v3.2-cpu.onnx");
        let det = TurnDetector::load(&path).expect("model must load");
        let wave = synth();
        let p = det.predict(&wave).unwrap();
        assert!(p.is_finite() && (0.0..=1.0).contains(&p), "prob out of range: {p}");
    }

    /// Run alone on an otherwise idle machine. Wall-clock latency is not a
    /// deterministic library-suite assertion while other ONNX sessions and
    /// system processes can consume the same CPU and paging resources.
    #[test]
    #[ignore = "run in isolation to measure steady-state Smart Turn latency"]
    fn isolated_model_latency_budget() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/smart_turn/smart-turn-v3.2-cpu.onnx");
        let det = TurnDetector::load(&path).expect("model must load");
        let wave = synth();
        // The first call pays one-off session warm-up and, in a parallel test run, CPU contention
        // from other tests; the endpoint check cares about steady state, so time the best of three.
        det.predict(&wave).unwrap();
        let ms = (0..3)
            .map(|_| {
                let t0 = std::time::Instant::now();
                det.predict(&wave).unwrap();
                t0.elapsed().as_millis()
            })
            .min()
            .unwrap();
        println!("smart-turn predict (best of 3): {ms} ms");
        assert!(ms < 5000, "inference too slow for an endpoint check: {ms} ms");
    }

    #[test]
    fn policy_table() {
        // never ask before the minimum silence
        assert!(!should_end_turn(1, 3, 15, Some(0.99), 0.5));
        // model says done after minimum silence
        assert!(should_end_turn(3, 3, 15, Some(0.9), 0.5));
        // model says "still talking" → keep waiting
        assert!(!should_end_turn(8, 3, 15, Some(0.1), 0.5));
        // model unavailable → wait for hard limit (today's behaviour)
        assert!(!should_end_turn(8, 3, 15, None, 0.5));
        assert!(should_end_turn(15, 3, 15, None, 0.5));
    }

    #[test]
    fn eagerness_parse_and_policies() {
        assert_eq!(Eagerness::parse("LOW"), Eagerness::Low);
        assert_eq!(Eagerness::parse(" high "), Eagerness::High);
        assert_eq!(Eagerness::parse("medium"), Eagerness::Medium);
        assert_eq!(Eagerness::parse("banana"), Eagerness::Medium);
        assert_eq!(Eagerness::parse(""), Eagerness::Medium);
        let (l, m, h) = (
            policy_for(Eagerness::Low),
            policy_for(Eagerness::Medium),
            policy_for(Eagerness::High),
        );
        // eager ends sooner, patient waits longer: strictly ordered
        assert!(h.min_silence_chunks <= m.min_silence_chunks && m.min_silence_chunks < l.min_silence_chunks);
        assert!(h.end_threshold < m.end_threshold && m.end_threshold <= l.end_threshold);
        assert!(h.hold_below < m.hold_below && m.hold_below < l.hold_below);
        assert!(h.patient_chunks < m.patient_chunks && m.patient_chunks < l.patient_chunks);
        for p in [l, m, h] {
            // asked before it may stop, and one probability never means both "finished" and "not finished"
            assert!(p.ask_after_chunks < p.min_silence_chunks && p.hold_below <= p.end_threshold);
        }
        // nothing may end a turn before 240 ms of silence
        assert!(h.min_silence_chunks >= 3);
    }

    #[test]
    fn smart_end_and_extension_table() {
        let m = policy_for(Eagerness::Medium); // ask 2, min 3, end 0.7, hold below 0.5, patient 15
        // asked once early, then every 3 chunks
        assert!(!should_ask(1, 0, &m) && should_ask(2, 0, &m));
        assert!(!should_ask(4, 2, &m) && should_ask(5, 2, &m));
        // too little silence: never ends, whatever the model says
        assert!(!smart_end(2, &m, Some(0.99)));
        // enough silence + model confident: end before the 400 ms rule
        assert!(smart_end(3, &m, Some(0.7)));
        // enough silence but model not sure: keep listening
        assert!(!smart_end(4, &m, Some(0.69)));
        // ...and an unsure model leaves the silence rule as it is
        assert_eq!(extended_limit(5, &m, Some(0.6)), 5);
        // no verdict (model missing / still computing): never ends via Smart Turn
        assert!(!smart_end(9, &m, None));
        // extension only when the model says "not done"
        assert_eq!(extended_limit(5, &m, Some(0.49)), 15);
        assert_eq!(extended_limit(10, &m, Some(0.9)), 10);
        assert_eq!(extended_limit(10, &m, None), 10);
        // an already-patient base is never shortened
        assert_eq!(extended_limit(20, &m, Some(0.1)), 20);
        // high eagerness never extends the standard 800 ms rule
        assert_eq!(extended_limit(10, &policy_for(Eagerness::High), Some(0.0)), 10);
    }
}
