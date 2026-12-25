//! On-device second check for the wake word (plan 252, steps 1, 2 and 5).
//!
//! Apple's Hey Siri re-checks a possible call on the device in milliseconds instead of asking a cloud service. This
//! module does the same with what NEXUS already has, and trains nothing:
//!
//! 1. **Sounds like your "Nexus"**: the wake model judges a 16 x 96 window of sound features (one 96-number vector
//!    per 80 ms). At setup each of the owner's takes is run through the same model and the window it scored highest
//!    is kept. A candidate's window is compared with every take by dynamic time warping (the standard way to match
//!    two recordings of one word said at different speeds), using cosine distance after each window is normalised
//!    per number (the raw features of every word look alike: measured 2026-12-19, raw distances 0.012-0.049 for calls
//!    and other words alike). The distance is divided by the takes' own spread (how far each take is from the
//!    nearest other one), so the cut-offs mean the same thing for every voice and microphone.
//! 2. **Sounds like you**: the Voice Lock speaker model (WeSpeaker) score against the owner's profile.
//!
//! Both clearly yes: wake at once. Both clearly no: drop at once. Anything else, or a missing score: the existing
//! speech check decides. The setting `wakeLocalCheck` is `off`, `shadow` (default: score and log only) or `on`.
//!
//! Measured on 48 Windows-voice clips (2 voices x 3 speeds; "Nexus", "Hey Nexus", Next, Texas, Lexus, Necklace,
//! Hello there, Play music), one voice's calls as the takes: other words landed at 0.64-2.4 x the spread (half of
//! them at 2.3 or more), the other voice's real calls at 0.96-2.10. Sound-alikes in the owner's own voice can look
//! like a call, so the word check never decides alone: the voice must agree. Not measured on a person or a real
//! microphone; the owner's shadow log decides the cut-offs before the setting is switched to `on`.

/// Frames in a window (the wake model's input).
pub const WINDOW_FRAMES: usize = 16;
/// Numbers per frame (openWakeWord's embedding size).
pub const FRAME_DIM: usize = 96;
/// A fire can land a chunk or two after the chunk that scored highest; the peak within this long is the call.
pub const PEAK_WINDOW_MS: u64 = 480;
/// A setup take is kept only when the wake model itself heard a call in it.
pub const MIN_TAKE_PROB: f32 = 0.30;
/// Word ratio (distance / takes' spread) at or below which the call "sounds like your Nexus": inside the spread of
/// the owner's own takes.
pub const TAKE_YES: f32 = 1.0;
/// Word ratio at or above which it "clearly does not": above every real call measured (2.10, another voice).
pub const TAKE_NO: f32 = 2.5;
/// Fewer takes than this give no word score (the spread needs several).
pub const MIN_TAKES: usize = 3;
/// Voice score this far above the profile's own threshold is "clearly you".
pub const VOICE_YES_MARGIN: f32 = 0.10;
/// Voice score this far below the profile's threshold is "clearly not you".
pub const VOICE_NO_MARGIN: f32 = 0.15;

/// Should the engine's kept peak window be replaced by the window of the chunk just scored? Pure.
pub fn replaces_peak(prob: f32, peak_prob: f32, since_peak_ms: u64) -> bool {
    prob.is_finite() && (prob >= peak_prob || since_peak_ms > PEAK_WINDOW_MS)
}

fn frame(window: &[f32], i: usize) -> &[f32] {
    &window[i * FRAME_DIM..(i + 1) * FRAME_DIM]
}

fn cosine_distance(a: &[f32], b: &[f32]) -> Option<f32> {
    let (mut dot, mut na, mut nb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= f32::EPSILON || nb <= f32::EPSILON {
        return None;
    }
    Some((1.0 - dot / (na.sqrt() * nb.sqrt())).clamp(0.0, 2.0))
}

/// A usable window: the right size, every number finite, no frame all zeros. Pure.
pub fn valid_window(w: &[f32]) -> bool {
    w.len() == WINDOW_FRAMES * FRAME_DIM
        && w.iter().all(|x| x.is_finite())
        && (0..WINDOW_FRAMES).all(|i| frame(w, i).iter().any(|x| *x != 0.0))
}

/// Each of the 96 numbers scaled to zero mean and unit spread across the window's 16 frames. Pure.
fn normalised(w: &[f32]) -> Vec<f32> {
    let mut out = w.to_vec();
    for k in 0..FRAME_DIM {
        let col = (0..WINDOW_FRAMES).map(|i| w[i * FRAME_DIM + k]);
        let mean = col.clone().sum::<f32>() / WINDOW_FRAMES as f32;
        let var = col.map(|x| (x - mean) * (x - mean)).sum::<f32>() / WINDOW_FRAMES as f32;
        let sd = var.sqrt() + 1e-6;
        for i in 0..WINDOW_FRAMES {
            out[i * FRAME_DIM + k] = (w[i * FRAME_DIM + k] - mean) / sd;
        }
    }
    out
}

/// Dynamic-time-warping distance between two windows (each normalised first): the mean cosine distance along the
/// cheapest alignment (steps right, down or diagonal). 0 = the same sounds in the same order. `None` for an
/// unusable window. Pure.
pub fn take_distance(a: &[f32], b: &[f32]) -> Option<f32> {
    if !valid_window(a) || !valid_window(b) {
        return None;
    }
    let (a, b) = (normalised(a), normalised(b));
    let (a, b) = (a.as_slice(), b.as_slice());
    let n = WINDOW_FRAMES;
    let mut d = vec![[0f32; WINDOW_FRAMES]; WINDOW_FRAMES];
    for i in 0..n {
        for j in 0..n {
            d[i][j] = cosine_distance(frame(a, i), frame(b, j))?;
        }
    }
    // cost[i][j] = (total cost, path length) of the best path to (i, j)
    let mut cost = vec![[(f32::INFINITY, 0u32); WINDOW_FRAMES]; WINDOW_FRAMES];
    for i in 0..n {
        for j in 0..n {
            let here = d[i][j];
            let best = if i == 0 && j == 0 {
                (0.0, 0)
            } else {
                let mut best = (f32::INFINITY, 0u32);
                let mut take = |c: (f32, u32)| {
                    // Compare by mean so long detours are not favoured or punished by length alone.
                    let mean = |c: (f32, u32)| if c.1 == 0 { c.0 } else { c.0 / c.1 as f32 };
                    if c.0.is_finite() && (!best.0.is_finite() || mean(c) < mean(best)) {
                        best = c;
                    }
                };
                if i > 0 {
                    take(cost[i - 1][j]);
                }
                if j > 0 {
                    take(cost[i][j - 1]);
                }
                if i > 0 && j > 0 {
                    take(cost[i - 1][j - 1]);
                }
                best
            };
            cost[i][j] = (best.0 + here, best.1 + 1);
        }
    }
    let (total, steps) = cost[n - 1][n - 1];
    (steps > 0 && total.is_finite()).then(|| total / steps as f32)
}

/// Distance to the closest of the owner's takes. `None` when there are no usable takes or the candidate window is
/// unusable. Pure.
pub fn nearest_take(candidate: &[f32], takes: &[Vec<f32>]) -> Option<f32> {
    takes
        .iter()
        .filter_map(|t| take_distance(candidate, t))
        .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
}

/// The takes' own spread: for each take, the distance to the nearest other take; the largest of those. `None` with
/// fewer than `MIN_TAKES` usable takes or a spread of 0. Pure.
pub fn take_spread(takes: &[Vec<f32>]) -> Option<f32> {
    let usable: Vec<&Vec<f32>> = takes.iter().filter(|t| valid_window(t)).collect();
    if usable.len() < MIN_TAKES {
        return None;
    }
    let mut spread = 0f32;
    for (i, a) in usable.iter().enumerate() {
        let nearest = usable
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .filter_map(|(_, b)| take_distance(a, b))
            .fold(f32::INFINITY, f32::min);
        if !nearest.is_finite() {
            return None;
        }
        spread = spread.max(nearest);
    }
    (spread > 1e-6).then_some(spread)
}

/// How far the candidate is from the owner's takes, in units of the takes' own spread. Pure.
pub fn word_ratio(candidate: &[f32], takes: &[Vec<f32>]) -> Option<f32> {
    Some(nearest_take(candidate, takes)? / take_spread(takes)?)
}

/// `wakeLocalCheck`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Shadow,
    On,
}

impl Mode {
    /// Unknown or missing values are `Shadow`: scoring is cheap and changes nothing. Pure.
    pub fn parse(value: Option<&str>) -> Mode {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("off") => Mode::Off,
            Some("on") => Mode::On,
            _ => Mode::Shadow,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Shadow => "shadow",
            Mode::On => "on",
        }
    }
}

/// What the on-device check says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Wake,
    Drop,
    Unsure,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Wake => "wake",
            Verdict::Drop => "drop",
            Verdict::Unsure => "unsure",
        }
    }
}

/// The decision table. `take`: word ratio (`word_ratio`); `voice`: speaker score; `voice_threshold`: the
/// profile's own threshold. Both scores are needed for a clear answer either way. Pure.
pub fn decide(take: Option<f32>, voice: Option<f32>, voice_threshold: f32) -> Verdict {
    let (Some(take), Some(voice)) = (take, voice) else { return Verdict::Unsure };
    if !take.is_finite() || !voice.is_finite() || !voice_threshold.is_finite() {
        return Verdict::Unsure;
    }
    let word_yes = take <= TAKE_YES;
    let word_no = take >= TAKE_NO;
    let voice_yes = voice >= voice_threshold + VOICE_YES_MARGIN;
    let voice_no = voice <= voice_threshold - VOICE_NO_MARGIN;
    if word_yes && voice_yes {
        Verdict::Wake
    } else if word_no && voice_no {
        Verdict::Drop
    } else {
        Verdict::Unsure
    }
}

/// The one log line per candidate (`[WAKE-LOCAL]`), read by `scripts/summarize-wake-local.mjs`. `need` is the voice profile's
/// own threshold. Pure.
pub fn log_line(mode: Mode, prob: f32, takes: usize, take: Option<f32>, voice: Option<f32>, voice_threshold: f32, verdict: Verdict) -> String {
    let f = |v: Option<f32>| v.map(|v| format!("{v:.3}")).unwrap_or_else(|| "none".into());
    format!(
        "[WAKE-LOCAL] mode={} prob={prob:.3} takes={takes} word={} voice={} need={voice_threshold:.3} verdict={}",
        mode.as_str(),
        f(take),
        f(voice),
        verdict.as_str()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One made-up "sound": a fixed pseudo-random 96-number vector per id.
    fn sound(id: usize) -> Vec<f32> {
        (0..FRAME_DIM).map(|k| (((id * 131 + k * 17) as f32) * 12.9898).sin() * 43.758).map(|x| x - x.floor() - 0.5).collect()
    }

    /// A window made of `sounds` (one id per frame), plus a small per-take wobble.
    fn window(sounds: &[usize], wobble: f32) -> Vec<f32> {
        let mut w = Vec::with_capacity(WINDOW_FRAMES * FRAME_DIM);
        for (i, id) in sounds.iter().enumerate().take(WINDOW_FRAMES) {
            for (k, x) in sound(*id).into_iter().enumerate() {
                w.push(x + wobble * ((k * 7 + i) as f32).cos());
            }
        }
        w
    }

    // "Nexus" as 8 sounds, each held two frames; another word uses 8 different sounds.
    const NEXUS: [usize; 16] = [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7];
    const SLOW: [usize; 16] = [0, 0, 0, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 6, 7, 7];
    const OTHER: [usize; 16] = [8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15];

    #[test]
    fn the_same_word_is_close_and_a_different_one_is_far() {
        let take = window(&NEXUS, 0.0);
        let again = window(&NEXUS, 0.05);
        let other = window(&OTHER, 0.0);
        let same = take_distance(&take, &again).unwrap();
        let diff = take_distance(&take, &other).unwrap();
        assert!(same < 0.1, "same word {same}");
        assert!(diff > same * 4.0, "different word {diff} vs same {same}");
        assert!(take_distance(&take, &take).unwrap() < 1e-5, "a take against itself");
    }

    #[test]
    fn a_slower_take_of_the_same_word_still_matches() {
        // The first sounds held longer, the last ones shorter: DTW lines the sounds up.
        let d_slow = take_distance(&window(&NEXUS, 0.0), &window(&SLOW, 0.0)).unwrap();
        let d_other = take_distance(&window(&NEXUS, 0.0), &window(&OTHER, 0.0)).unwrap();
        assert!(d_slow < 0.01, "slow {d_slow}");
        assert!(d_other > 0.5, "other {d_other}");
    }

    #[test]
    fn broken_windows_give_no_score() {
        let good = window(&NEXUS, 0.0);
        assert_eq!(take_distance(&good, &[]), None);
        assert_eq!(take_distance(&good, &vec![0.0; WINDOW_FRAMES * FRAME_DIM]), None, "silence");
        let mut nan = good.clone();
        nan[5] = f32::NAN;
        assert_eq!(take_distance(&good, &nan), None);
        assert_eq!(take_distance(&good, &good[..FRAME_DIM * 15]), None, "short");
        assert_eq!(nearest_take(&good, &[]), None, "no takes");
    }

    #[test]
    fn the_word_ratio_is_measured_against_the_takes_own_spread() {
        let takes = vec![window(&NEXUS, 0.0), window(&NEXUS, 0.05), window(&SLOW, 0.03)];
        let spread = take_spread(&takes).unwrap();
        assert!(spread > 0.0);
        let call = word_ratio(&window(&NEXUS, 0.02), &takes).unwrap();
        let other = word_ratio(&window(&OTHER, 0.0), &takes).unwrap();
        assert!(call <= TAKE_YES, "call ratio {call}");
        assert!(other >= TAKE_NO, "other ratio {other}");
        assert_eq!(take_spread(&takes[..2]), None, "two takes are too few");
        assert_eq!(word_ratio(&window(&NEXUS, 0.0), &takes[..2]), None);
    }

    /// The real problem (measured 2026-12-19): every frame of the wake model's features shares a large common part,
    /// so on raw windows every word looks like every other one. Normalising removes it.
    #[test]
    fn a_shared_part_in_every_frame_does_not_hide_the_word() {
        let common: Vec<f32> = (0..FRAME_DIM).map(|k| 8.0 + (k as f32 * 0.3).cos() * 4.0).collect();
        let with_common = |w: Vec<f32>| -> Vec<f32> { w.iter().enumerate().map(|(i, x)| x + common[i % FRAME_DIM]).collect() };
        let takes = vec![
            with_common(window(&NEXUS, 0.0)),
            with_common(window(&NEXUS, 0.05)),
            with_common(window(&SLOW, 0.03)),
        ];
        let call = word_ratio(&with_common(window(&NEXUS, 0.02)), &takes).unwrap();
        let other = word_ratio(&with_common(window(&OTHER, 0.0)), &takes).unwrap();
        assert!(call <= TAKE_YES, "call ratio {call}");
        assert!(other >= TAKE_NO, "other ratio {other}");
        // The distance itself, not only the ratio: on raw windows the shared part makes this about 0.01.
        let d = take_distance(&takes[0], &with_common(window(&OTHER, 0.0))).unwrap();
        assert!(d > 0.5, "another word through the shared part: {d}");
    }

    #[test]
    fn the_nearest_take_counts() {
        let takes = vec![window(&OTHER, 0.0), window(&NEXUS, 0.02), Vec::new()];
        let d = nearest_take(&window(&NEXUS, 0.0), &takes).unwrap();
        assert!(d < 0.05, "{d}");
    }

    #[test]
    fn both_checks_must_agree_for_a_clear_answer() {
        let t = 0.45; // profile threshold
        assert_eq!(decide(Some(0.8), Some(0.70), t), Verdict::Wake);
        assert_eq!(decide(Some(3.0), Some(0.20), t), Verdict::Drop);
        assert_eq!(decide(Some(0.8), Some(0.20), t), Verdict::Unsure, "your word, not your voice");
        assert_eq!(decide(Some(3.0), Some(0.70), t), Verdict::Unsure, "your voice, other words");
        assert_eq!(decide(Some(1.6), Some(0.50), t), Verdict::Unsure, "middle");
        assert_eq!(decide(Some(2.1), Some(0.10), t), Verdict::Unsure, "another voice's real call (measured 2.10)");
        assert_eq!(decide(None, Some(0.90), t), Verdict::Unsure, "no takes");
        assert_eq!(decide(Some(0.5), None, t), Verdict::Unsure, "no profile");
        assert_eq!(decide(Some(f32::NAN), Some(0.9), t), Verdict::Unsure);
    }

    #[test]
    fn the_cut_offs_are_exact_at_their_edges() {
        let t = 0.45;
        assert_eq!(decide(Some(TAKE_YES), Some(t + VOICE_YES_MARGIN), t), Verdict::Wake);
        assert_eq!(decide(Some(TAKE_YES + 0.001), Some(0.99), t), Verdict::Unsure);
        assert_eq!(decide(Some(TAKE_YES), Some(t + VOICE_YES_MARGIN - 0.001), t), Verdict::Unsure);
        assert_eq!(decide(Some(TAKE_NO), Some(t - VOICE_NO_MARGIN + 0.001), t), Verdict::Unsure);
        assert_eq!(decide(Some(TAKE_NO), Some(t - VOICE_NO_MARGIN), t), Verdict::Drop);
        assert_eq!(decide(Some(TAKE_NO - 0.001), Some(0.0), t), Verdict::Unsure);
        assert!(TAKE_YES < TAKE_NO);
    }

    #[test]
    fn the_peak_window_is_the_best_recent_chunk() {
        assert!(replaces_peak(0.9, 0.8, 80), "higher replaces");
        assert!(!replaces_peak(0.7, 0.9, 160), "lower and recent keeps the peak");
        assert!(replaces_peak(0.1, 0.9, PEAK_WINDOW_MS + 1), "an old peak expires");
        assert!(!replaces_peak(f32::NAN, 0.0, 999));
    }

    #[test]
    fn the_setting_defaults_to_shadow() {
        assert_eq!(Mode::parse(None), Mode::Shadow);
        assert_eq!(Mode::parse(Some("")), Mode::Shadow);
        assert_eq!(Mode::parse(Some(" ON ")), Mode::On);
        assert_eq!(Mode::parse(Some("off")), Mode::Off);
        assert_eq!(Mode::parse(Some("maybe")), Mode::Shadow);
    }

    /// Wiring: the check only acts in `on`, never for barge-in (prob floor), and setup stores the takes.
    #[test]
    fn the_check_is_wired_in_shadow_by_default() {
        let oww = include_str!("wakeword_oww.rs");
        let start = oww.find("fn verify_candidate<R: Runtime>").expect("verifier");
        let body = &oww[start..start + 6000];
        for needle in [
            "let local_mode = crate::commands::read_wake_local_check(app);",
            "if local_mode != crate::local_wake_check::Mode::Off && prob >= STAGE1_EVIDENCE_FLOOR {",
            "if local_mode == crate::local_wake_check::Mode::On {",
            "crate::local_wake_check::log_line(local_mode,",
        ] {
            assert!(body.contains(needle), "verify_candidate lost: {needle}");
        }
        let at = |n: &str| body.find(n).unwrap();
        assert!(at("read_wake_local_check") < at("if audio.len() < 8000"), "the on-device check runs before any speech check");
        let cmds = include_str!("commands.rs");
        assert!(cmds.contains("verifier.store_wake_takes(takes)"), "setup stores the takes");
        assert!(cmds.contains("pub wake_local_check: String,"), "the setting is in NexusSettings");
    }

    #[test]
    fn the_log_line_names_every_score() {
        let l = log_line(Mode::Shadow, 0.88, 10, Some(0.123), None, 0.5, Verdict::Unsure);
        assert_eq!(l, "[WAKE-LOCAL] mode=shadow prob=0.880 takes=10 word=0.123 voice=none need=0.500 verdict=unsure");
    }
}
