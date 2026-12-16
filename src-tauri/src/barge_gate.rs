//! Echo-aware onset gate for speech over TTS (barge-in without wake word).
//!
//! Tracks the ratio `r = mic_rms / (ref_level * REF_SCALE + EPS)` with a slow EMA
//! as the learned speaker-to-mic echo gain. A chunk is a candidate onset if
//! `mic_rms > max(BARGE_RMS_FLOOR, 2.5 * ema * (ref_level * REF_SCALE + EPS))`.
//! Returns true after `BARGE_ONSET_CHUNKS = 3` consecutive onset chunks (240 ms).
//! Resets on any non-onset chunk. When `ref_level` is None, falls back to
//! `mic_rms > 2 * BARGE_RMS_FLOOR`.

pub const BARGE_RMS_FLOOR: f32 = 0.01;
pub const BARGE_ONSET_CHUNKS: u32 = 3;
pub const REF_SCALE: f32 = 1.0;
pub const EPS: f32 = 1e-4;
pub const DEFAULT_RATIO_EMA: f32 = 0.1;
pub const EMA_ALPHA: f32 = 0.03;
/// Chunks (80 ms each) at the start of a TTS session during which the gate only LEARNS the echo gain
/// and never reports an onset, so the default gain guess cannot duck every reply at its start.
pub const WARMUP_CHUNKS: u32 = 10;
/// While a reference level exists, an onset also needs the mic above this absolute level. Between words and in the
/// tail of a reply the reference is near zero, so the relative threshold fell to the 0.01 floor and the room's reverb of
/// the voice itself counted as someone talking over it. A person speaking over a reply is far louder (0.05 to 0.2).
pub const ONSET_FLOOR: f32 = 0.03;
/// With no reference level (the first 0.2 to 0.5 s of a reply, before playback is "playing") the mic must exceed this
/// level, and only after the warm-up. Before, 2 x `BARGE_RMS_FLOOR` (0.02) with no warm-up let room noise start a
/// barge-in right at the start of most replies; each one ducked the voice to 25% until the capture was classified.
pub const NO_REF_ONSET: f32 = 0.04;
/// The learned echo gain never goes below this: measured against a near-silent reference it collapsed to 0.01.
pub const MIN_RATIO: f32 = 0.05;
/// An onset needs the mic to exceed this multiple of the learned echo (was 2.5).
pub const ONSET_MULT: f32 = 3.0;
/// The mic hears the speaker a little after the reference level says it played, so a new word makes the mic briefly
/// louder than the CURRENT reference. The threshold uses the loudest reference of the last `REF_WINDOW` chunks (400 ms).
pub const REF_WINDOW: usize = 5;
/// While learning (the first chunks of a reply) the echo gain moves this fast, from every chunk: the owner is not
/// talking over the first 0.8 s of a reply, and learning only from "quiet" chunks left a too-low gain that then
/// flagged the echo itself as an onset forever.
pub const LEARN_ALPHA: f32 = 0.2;

#[derive(Debug, Clone)]
pub struct EchoGate {
    pub ratio_ema: f32,
    pub run: u32,
    pub seen: u32,
    recent: [f32; REF_WINDOW],
}

/// Pure-Rust WebRTC AEC3 processor (`sonora`) operating on 10 ms (160-sample @ 16 kHz) mono frames.
/// Used to subtract NEXUS's own TTS playback from the mic stream before VAD/barge-in.
pub struct AecProcessor {
    apm: sonora::AudioProcessing,
}

impl AecProcessor {
    pub const FRAME: usize = 160;
    pub const SAMPLE_RATE: u32 = 16_000;

    pub fn new() -> Self {
        let config = sonora::Config {
            echo_canceller: Some(sonora::config::EchoCanceller::default()),
            noise_suppression: Some(sonora::config::NoiseSuppression::default()),
            ..Default::default()
        };
        let apm = sonora::AudioProcessing::builder()
            .config(config)
            .capture_config(sonora::StreamConfig::new(Self::SAMPLE_RATE, 1))
            .render_config(sonora::StreamConfig::new(Self::SAMPLE_RATE, 1))
            .build();
        Self { apm }
    }

    /// Feed a 10 ms (160-sample) far-end TTS playback frame into the echo canceller.
    pub fn push_render_10ms(&mut self, frame: &[f32]) -> Result<(), String> {
        if frame.len() != Self::FRAME {
            return Err(format!("aec render: expected {} samples, got {}", Self::FRAME, frame.len()));
        }
        let mut dummy = [0.0f32; Self::FRAME];
        self.apm
            .process_render_f32(&[frame], &mut [&mut dummy])
            .map_err(|e| format!("aec render: {e:?}"))
    }

    /// Process a 10 ms (160-sample) near-end mic frame and write the echo-cancelled audio to `out`.
    pub fn process_capture_10ms(&mut self, near: &[f32], out: &mut [f32]) -> Result<(), String> {
        if near.len() != Self::FRAME || out.len() != Self::FRAME {
            return Err(format!(
                "aec capture: expected {} samples, got near={} out={}",
                Self::FRAME,
                near.len(),
                out.len()
            ));
        }
        self.apm
            .process_capture_f32(&[near], &mut [out])
            .map_err(|e| format!("aec capture: {e:?}"))
    }
}

impl Default for AecProcessor {
    fn default() -> Self {
        Self::new()
    }
}

/// Longest reply whose whole reference we hold (60 s). The reference is pushed per utterance and consumed at mic
/// pace; the old 8 s cap threw away the START of a longer reply, so the canceller compared the mic against audio from
/// the wrong moment for the whole reply. Beyond the cap the NEWEST samples are refused: the start stays aligned.
const MAX_RENDER_SAMPLES: usize = 16_000 * 60;

/// A converged filter is kept between replies (reset used to rebuild it on every idle 80 ms chunk, so each reply started
/// unconverged); one idle for longer than this is rebuilt, because the room, volume or device may have changed.
const AEC_STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(120);

/// 10 ms frames of a reply the canceller needs before its output may start a barge-in (400 ms).
const AEC_WARMUP_FRAMES: u32 = 40;

/// Echo return loss enhancement in dB from summed squares of the mic before and after cancelling. Pure.
pub fn erle_db(sum_sq_in: f64, sum_sq_out: f64) -> f32 {
    if sum_sq_in <= 0.0 {
        return 0.0;
    }
    (10.0 * (sum_sq_in / sum_sq_out.max(1e-12)).log10()) as f32
}

/// How many of `incoming` samples fit into a ring that holds `len` of at most `cap`. Pure.
fn render_room(len: usize, incoming: usize, cap: usize) -> usize {
    incoming.min(cap.saturating_sub(len))
}

struct AecEngine {
    aec: AecProcessor,
    render_ring: std::collections::VecDeque<f32>,
    active: bool,
    last_used: Option<std::time::Instant>,
    rebuilds: u32,
    /// Frames processed since the reply's reference started; gates the barge-in onset.
    frames: u32,
    sum_sq_in: f64,
    sum_sq_out: f64,
    refused: bool,
}

impl AecEngine {
    fn new() -> Self {
        Self {
            aec: AecProcessor::new(),
            render_ring: std::collections::VecDeque::with_capacity(16_000),
            active: false,
            last_used: None,
            rebuilds: 0,
            frames: 0,
            sum_sq_in: 0.0,
            sum_sq_out: 0.0,
            refused: false,
        }
    }

    /// Per-reply log: how much of the mic's level the canceller removed. Only meaningful while the owner is quiet.
    fn log_reply(&self) {
        if self.frames >= AEC_WARMUP_FRAMES {
            let n = (self.frames as usize * AecProcessor::FRAME) as f64;
            tracing::info!(
                "[AEC] reply: {} frames, mic rms {:.4} -> {:.4}, erle {:.1} dB{}",
                self.frames,
                (self.sum_sq_in / n).sqrt(),
                (self.sum_sq_out / n).sqrt(),
                erle_db(self.sum_sq_in, self.sum_sq_out),
                if self.refused { " (reference over the 60 s cap was refused)" } else { "" }
            );
        }
    }

    fn reset(&mut self) {
        if self.frames > 0 {
            self.log_reply();
        }
        self.render_ring.clear();
        self.active = false;
        self.frames = 0;
        self.sum_sq_in = 0.0;
        self.sum_sq_out = 0.0;
        self.refused = false;
        // Keep the converged filter; rebuild only a stale one.
        let stale = self.last_used.map_or(false, |t| t.elapsed() > AEC_STALE_AFTER);
        if stale {
            self.aec = AecProcessor::new();
            self.rebuilds += 1;
            self.last_used = None;
        }
    }
}

static RENDER_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// While the voice is paused (barge-in) nothing is played, so the far-end reference must not be consumed: the canceller is
/// fed silence and the reference ring keeps its place for when the voice plays on.
pub fn set_render_paused(paused: bool) {
    RENDER_PAUSED.store(paused, std::sync::atomic::Ordering::Relaxed);
}

/// True once the canceller has run long enough on this reply for its output to be trusted for a barge-in onset.
pub fn aec_warmed_up() -> bool {
    AEC_ENGINE.try_lock().map_or(true, |g| g.frames >= AEC_WARMUP_FRAMES)
}

static AEC_ENGINE: once_cell::sync::Lazy<parking_lot::Mutex<AecEngine>> =
    once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(AecEngine::new()));

fn resample_16k(samples: &[f32], from_sr: u32) -> Vec<f32> {
    if from_sr == AecProcessor::SAMPLE_RATE || from_sr == 0 || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = from_sr as f64 / AecProcessor::SAMPLE_RATE as f64;
    let out_len = (samples.len() as f64 / ratio) as usize;
    (0..out_len)
        .map(|i| {
            let p = i as f64 * ratio;
            let k = p as usize;
            let frac = (p - k as f64) as f32;
            let a = samples[k.min(samples.len() - 1)];
            let b = samples[(k + 1).min(samples.len() - 1)];
            a + (b - a) * frac
        })
        .collect()
}

/// Tap mono TTS playback samples into the AEC3 far-end reference ring (called from `tts.rs`).
pub fn push_render_audio(sample_rate: u32, samples: &[f32]) {
    if samples.is_empty() {
        return;
    }
    let resampled = resample_16k(samples, sample_rate);
    let mut g = AEC_ENGINE.lock();
    g.active = true;
    let room = render_room(g.render_ring.len(), resampled.len(), MAX_RENDER_SAMPLES);
    if room < resampled.len() {
        g.refused = true;
    }
    g.render_ring.extend(resampled.into_iter().take(room));
}

/// Clear the AEC3 render buffer and state (called when TTS ends or resets).
pub fn reset_aec() {
    AEC_ENGINE.lock().reset();
}

/// Process a 16 kHz mono mic chunk through AEC3 if TTS render audio is active.
/// Non-blocking (`try_lock`): returns `None` if no render tap is active or if locked,
/// allowing `wakeword_oww.rs` to fall back cleanly to `EchoGate`.
pub fn aec_process_chunk(near: &[f32]) -> Option<Vec<f32>> {
    if near.is_empty() || near.len() % AecProcessor::FRAME != 0 {
        return None;
    }
    let mut g = AEC_ENGINE.try_lock()?;
    if !g.active {
        return None;
    }
    let mut cleaned = vec![0.0f32; near.len()];
    let mut far_frame = [0.0f32; AecProcessor::FRAME];
    let paused = RENDER_PAUSED.load(std::sync::atomic::Ordering::Relaxed);
    for (in_chunk, out_chunk) in near
        .chunks_exact(AecProcessor::FRAME)
        .zip(cleaned.chunks_exact_mut(AecProcessor::FRAME))
    {
        for s in &mut far_frame {
            *s = if paused { 0.0 } else { g.render_ring.pop_front().unwrap_or(0.0) };
        }
        if g.aec.push_render_10ms(&far_frame).is_err()
            || g.aec.process_capture_10ms(in_chunk, out_chunk).is_err()
        {
            return None;
        }
        g.frames = g.frames.saturating_add(1);
        g.sum_sq_in += in_chunk.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>();
        g.sum_sq_out += out_chunk.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>();
    }
    g.last_used = Some(std::time::Instant::now());
    if g.render_ring.is_empty() {
        g.active = false;
    }
    Some(cleaned)
}

impl EchoGate {
    pub const fn new() -> Self {
        Self {
            ratio_ema: DEFAULT_RATIO_EMA,
            run: 0,
            seen: 0,
            recent: [0.0; REF_WINDOW],
        }
    }

    pub fn reset(&mut self) {
        self.ratio_ema = DEFAULT_RATIO_EMA;
        self.run = 0;
        self.seen = 0;
        self.recent = [0.0; REF_WINDOW];
    }

    /// Is this chunk the owner's voice rather than NEXUS's own (possibly ducked) echo? Used by the
    /// capture endpointer while a barge capture runs over TTS: the Silero/energy VAD would call the
    /// echo "speech" forever and the turn would never end until the 10 s cap.
    pub fn is_voice_chunk(&self, mic_rms: f32, ref_level: Option<f32>, duck_gain: f32) -> bool {
        match ref_level {
            Some(r) => {
                let expected = self.ratio_ema * (r * REF_SCALE + EPS) * duck_gain;
                mic_rms > (BARGE_RMS_FLOOR + 0.002).max(1.5 * expected)
            }
            None => mic_rms > 2.0 * BARGE_RMS_FLOOR * duck_gain.max(0.5),
        }
    }

    pub fn update(&mut self, mic_rms: f32, ref_level: Option<f32>) -> bool {
        match ref_level {
            Some(ref_lvl) => {
                let slot = (self.seen as usize) % REF_WINDOW;
                self.recent[slot] = ref_lvl;
                let peak = self.recent.iter().copied().fold(0.0_f32, f32::max);
                let denom = peak * REF_SCALE + EPS;
                let r = mic_rms / denom;
                let threshold = ONSET_FLOOR.max(ONSET_MULT * self.ratio_ema * denom);
                self.seen = self.seen.saturating_add(1);
                if self.seen <= WARMUP_CHUNKS {
                    // learning phase: every chunk teaches the echo gain, and nothing can fire
                    if peak >= 0.01 {
                        self.ratio_ema = (self.ratio_ema * (1.0 - LEARN_ALPHA) + r.clamp(0.0, 1.0) * LEARN_ALPHA).clamp(MIN_RATIO, 1.0);
                    }
                    return false;
                }
                let is_onset = mic_rms > threshold;

                if is_onset {
                    self.run = self.run.saturating_add(1);
                    if self.run >= BARGE_ONSET_CHUNKS {
                        return true;
                    }
                } else {
                    self.run = 0;
                    // Only update ratio_ema when reference level indicates active speech
                    if peak >= 0.01 {
                        let r_clamped = r.clamp(0.0, 1.0);
                        self.ratio_ema = (self.ratio_ema * (1.0 - EMA_ALPHA) + r_clamped * EMA_ALPHA).clamp(MIN_RATIO, 1.0);
                    }
                }
                false
            }
            None => {
                self.seen = self.seen.saturating_add(1);
                let is_onset = self.seen > WARMUP_CHUNKS && mic_rms > NO_REF_ONSET;
                if is_onset {
                    self.run = self.run.saturating_add(1);
                    if self.run >= BARGE_ONSET_CHUNKS {
                        return true;
                    }
                } else {
                    self.run = 0;
                }
                false
            }
        }
    }
}

impl Default for EchoGate {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warm(g: &mut EchoGate) {
        for _ in 0..WARMUP_CHUNKS {
            assert!(!g.update(0.05, Some(0.5)));
        }
    }

    #[test]
    fn test_steady_echo_never_fires() {
        let mut gate = EchoGate::new();
        // Steady echo: reference level is 0.5, mic hears echo at 10% gain (0.05).
        for _ in 0..100 {
            assert!(!gate.update(0.05, Some(0.5)));
            assert_eq!(gate.run, 0);
        }
    }

    #[test]
    fn test_echo_plus_loud_voice_fires_in_3_chunks() {
        let mut gate = EchoGate::new();
        // Adapt on steady echo
        for _ in 0..20 {
            assert!(!gate.update(0.05, Some(0.5)));
        }

        // Owner speaks over TTS: mic_rms jumps to 0.25 (well above 2.5 * 0.1 * 0.5 = 0.125)
        assert!(!gate.update(0.25, Some(0.5)), "chunk 1 should not fire");
        assert_eq!(gate.run, 1);
        assert!(!gate.update(0.25, Some(0.5)), "chunk 2 should not fire");
        assert_eq!(gate.run, 2);
        assert!(gate.update(0.25, Some(0.5)), "chunk 3 must fire");
        assert_eq!(gate.run, 3);
    }

    #[test]
    fn a_loud_echo_is_learned_in_the_first_chunks_and_never_fires() {
        // Mic next to the speaker: the echo is 30% of the reference, three times the default gain guess.
        let mut gate = EchoGate::new();
        for i in 0..200 {
            assert!(!gate.update(0.15, Some(0.5)), "chunk {i}: steady loud echo is not the owner");
        }
        assert!(gate.ratio_ema > 0.25, "learned {}", gate.ratio_ema);
    }

    #[test]
    fn a_word_onset_in_the_echo_that_arrives_late_does_not_fire() {
        // The mic hears each reference level three chunks (240 ms) later, so in the pause after a word it is still
        // louder than the reference of that moment.
        let reference = [0.1_f32, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8];
        let mut gate = EchoGate::new();
        for (i, _) in reference.iter().enumerate() {
            let heard = reference[i.saturating_sub(3)] * 0.3;
            assert!(!gate.update(heard, Some(reference[i])), "chunk {i}");
        }
    }

    #[test]
    fn reverb_in_the_tail_of_a_reply_is_not_someone_talking_over_it() {
        let mut gate = EchoGate::new();
        for _ in 0..30 {
            assert!(!gate.update(0.15, Some(0.5)));
        }
        // the reply ends: the reference falls to nothing, the room still rings at 0.015 for a second
        for i in 0..20 {
            assert!(!gate.update(0.015, Some(0.003)), "tail chunk {i}");
        }
        assert!(gate.ratio_ema >= MIN_RATIO, "the echo gain must not collapse: {}", gate.ratio_ema);
        // a real voice over a quiet moment still gets through
        for _ in 0..2 {
            assert!(!gate.update(0.12, Some(0.003)));
        }
        assert!(gate.update(0.12, Some(0.003)));
    }

    #[test]
    fn test_echo_gain_change_adapts() {
        let mut gate = EchoGate::new();
        // Volume rises slowly: echo ratio increases from 0.05 to 0.08 over 60 chunks
        for i in 0..60 {
            let gain = 0.05 + 0.03 * (i as f32 / 60.0);
            let mic_rms = 0.5 * gain;
            assert!(!gate.update(mic_rms, Some(0.5)), "slow echo transition must not fire");
            assert_eq!(gate.run, 0);
        }
        // EMA has adapted towards ~0.08
        assert!(gate.ratio_ema < 0.12);
    }

    #[test]
    fn test_silence_never_fires() {
        let mut gate = EchoGate::new();
        // Digital silence and quiet room tone
        for _ in 0..50 {
            assert!(!gate.update(0.001, Some(0.0)));
            assert!(!gate.update(0.001, Some(0.5)));
            assert_eq!(gate.run, 0);
        }
    }

    #[test]
    fn test_none_reference_fallback() {
        let mut gate = EchoGate::new();
        // Quiet room during the warm-up
        for _ in 0..WARMUP_CHUNKS {
            assert!(!gate.update(0.015, None));
            assert_eq!(gate.run, 0);
        }

        // A real voice well above the no-reference threshold fires after three chunks
        assert!(!gate.update(0.08, None), "chunk 1 should not fire");
        assert_eq!(gate.run, 1);
        assert!(!gate.update(0.08, None), "chunk 2 should not fire");
        assert_eq!(gate.run, 2);
        assert!(gate.update(0.08, None), "chunk 3 must fire");
        assert_eq!(gate.run, 3);
    }

    #[test]
    fn room_noise_at_the_start_of_a_reply_does_not_duck_the_voice() {
        // No reference yet (playback not "playing"): a 0.03 burst for the whole first second used to fire at once
        // (it exceeded 0.02) and duck the reply to 25%.
        let mut gate = EchoGate::new();
        for i in 0..WARMUP_CHUNKS {
            assert!(!gate.update(0.5, None), "warm-up chunk {i}: nothing can fire, whatever the level");
        }
        for i in 0..30 {
            assert!(!gate.update(0.03, None), "chunk {i}: ordinary room level is not someone talking over the reply");
        }
        assert_eq!(gate.run, 0);
    }

    #[test]
    fn test_reset_clears_state() {
        let mut gate = EchoGate::new();
        warm(&mut gate);
        let _ = gate.update(0.25, Some(0.5));
        let _ = gate.update(0.25, Some(0.5));
        assert_eq!(gate.run, 2);

        gate.reset();
        assert_eq!(gate.run, 0);
        assert_eq!(gate.seen, 0);
        assert!((gate.ratio_ema - DEFAULT_RATIO_EMA).abs() < 1e-6);
    }

    #[test]
    fn test_non_onset_chunk_resets_run() {
        let mut gate = EchoGate::new();
        warm(&mut gate);
        assert!(!gate.update(0.25, Some(0.5)));
        assert_eq!(gate.run, 1);
        assert!(!gate.update(0.25, Some(0.5)));
        assert_eq!(gate.run, 2);

        // A single non-onset chunk resets run to 0
        assert!(!gate.update(0.02, Some(0.5)));
        assert_eq!(gate.run, 0);

        // Next chunk starts from 1 again
        assert!(!gate.update(0.25, Some(0.5)));
        assert_eq!(gate.run, 1);
    }

    #[test]
    fn test_warmup_never_fires_even_on_loud_voice() {
        let mut gate = EchoGate::new();
        for _ in 0..WARMUP_CHUNKS {
            assert!(!gate.update(0.5, Some(0.5)));
        }
    }

    #[test]
    fn test_is_voice_chunk_ignores_ducked_echo_but_hears_voice() {
        let gate = EchoGate::new();
        // echo 0.05 at reference 0.5 ducked to 25%: expected 0.0125; voice 0.2 is far above
        assert!(!gate.is_voice_chunk(0.012, Some(0.5), 0.25));
        assert!(gate.is_voice_chunk(0.2, Some(0.5), 0.25));
        assert!(!gate.is_voice_chunk(0.005, None, 1.0));
        assert!(gate.is_voice_chunk(0.05, None, 1.0));
    }

    #[test]
    fn a_converged_filter_survives_the_idle_resets_and_only_a_stale_one_is_rebuilt() {
        let mut e = AecEngine::new();
        e.last_used = Some(std::time::Instant::now());
        for _ in 0..50 {
            e.reset(); // the mic loop resets on every idle chunk
        }
        assert_eq!(e.rebuilds, 0, "idle resets must keep the converged filter");
        e.last_used = std::time::Instant::now().checked_sub(AEC_STALE_AFTER + std::time::Duration::from_secs(1));
        e.reset();
        assert_eq!(e.rebuilds, 1, "a filter idle for minutes is rebuilt");
        assert!(e.last_used.is_none());
    }

    #[test]
    fn a_long_reply_keeps_the_start_of_its_reference_and_refuses_the_rest() {
        let cap = MAX_RENDER_SAMPLES;
        assert_eq!(cap, 16_000 * 60);
        assert_eq!(render_room(0, 16_000 * 20, cap), 16_000 * 20, "a 20 s reply fits whole (was cut at 8 s)");
        assert_eq!(render_room(cap - 10, 100, cap), 10, "beyond the cap the newest samples are refused");
        assert_eq!(render_room(cap, 100, cap), 0);
    }

    #[test]
    fn erle_is_in_db_and_safe_on_silence() {
        assert!((erle_db(100.0, 1.0) - 20.0).abs() < 0.01);
        assert_eq!(erle_db(0.0, 0.0), 0.0);
        assert!(erle_db(1.0, 0.0).is_finite());
    }

    #[test]
    fn the_reply_counters_clear_on_reset_and_the_warm_up_needs_forty_frames() {
        let mut e = AecEngine::new();
        e.frames = AEC_WARMUP_FRAMES - 1;
        assert!(e.frames < AEC_WARMUP_FRAMES);
        e.frames = AEC_WARMUP_FRAMES;
        e.sum_sq_in = 5.0;
        e.refused = true;
        e.reset();
        assert_eq!((e.frames, e.sum_sq_in, e.refused), (0, 0.0, false));
        assert!(AEC_WARMUP_FRAMES * 10 == 400, "400 ms at 10 ms frames");
    }

    #[test]
    fn aec_processor_validates_frame_len_and_attenuates_synthetic_echo() {
        let mut aec = AecProcessor::new();
        assert!(aec.push_render_10ms(&[0.0; 10]).is_err());
        let mut out = [0.0f32; AecProcessor::FRAME];
        assert!(aec.process_capture_10ms(&[0.0; 10], &mut out).is_err());

        // Feed 2.5 s of delayed synthetic echo (40 ms delay) and verify post-convergence RMS drops.
        let mut ring = std::collections::VecDeque::new();
        let mut in_sq = 0.0f64;
        let mut out_sq = 0.0f64;
        for f in 0..250 {
            let mut far = [0.0f32; AecProcessor::FRAME];
            for i in 0..AecProcessor::FRAME {
                let t = (f * AecProcessor::FRAME + i) as f32 / AecProcessor::SAMPLE_RATE as f32;
                far[i] = 0.25 * (2.0 * std::f32::consts::PI * 240.0 * t).sin()
                    + 0.15 * (2.0 * std::f32::consts::PI * 520.0 * t).sin();
            }
            aec.push_render_10ms(&far).unwrap();
            ring.push_back(far);
            let echo = if ring.len() > 4 { ring.pop_front().unwrap() } else { [0.0f32; AecProcessor::FRAME] };
            let near: [f32; AecProcessor::FRAME] = echo.map(|x| 0.45 * x);
            aec.process_capture_10ms(&near, &mut out).unwrap();
            if f >= 150 {
                in_sq += near.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>();
                out_sq += out.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>();
            }
        }
        assert!(out_sq < in_sq * 0.25, "expected >6 dB echo reduction, got in_sq={in_sq} out_sq={out_sq}");
    }

    #[test]
    fn aec_render_tap_processes_80ms_chunk_and_resets_cleanly() {
        reset_aec();
        assert!(aec_process_chunk(&[0.0; 1280]).is_none(), "inactive without render tap");
        let render = vec![0.1f32; 1280];
        push_render_audio(16_000, &render);
        let cleaned = aec_process_chunk(&[0.05f32; 1280]).expect("active after render push");
        assert_eq!(cleaned.len(), 1280);
        reset_aec();
        assert!(aec_process_chunk(&[0.0; 1280]).is_none(), "reset clears active state");
    }
}
