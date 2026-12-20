//! Long, halting dictation made fit for the speech engine.
//!
//! While the talk key is held the user may stop and think for as long as they like. Sent as it is, such a recording
//! goes wrong twice: the engine invents words in long silences, and the average loudness of a sentence with a minute of
//! thinking around it is so low that the whole recording was dropped as "quiet". So long silences are shortened, and
//! a long recording is cut, at its quietest moments, into pieces that are transcribed one by one and joined.

const RATE: usize = 16_000;
/// 20 ms.
const FRAME: usize = 320;
/// Only a silence at least this long is shortened...
const LONG_SILENCE: usize = 60; // 1.2 s
/// ...to this much, half of it at each end, so no word loses its first or last sound.
const KEPT_SILENCE: usize = 30; // 0.6 s
/// A piece is cut somewhere between these two lengths.
const PIECE_MIN: usize = 25 * RATE / FRAME;
const PIECE_MAX: usize = 45 * RATE / FRAME;
/// Width of the moment whose quietness is compared when looking for the place to cut (200 ms).
const CUT_WIDTH: usize = 10;

fn loudness(frame: &[i16]) -> f32 {
    let sum: f64 = frame.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
    (sum / frame.len().max(1) as f64).sqrt() as f32
}

/// Below this a frame is silence for THIS recording: near its own background noise and far below its own speech.
fn silence_level(levels: &[f32]) -> f32 {
    let mut sorted = levels.to_vec();
    sorted.sort_by(f32::total_cmp);
    let at = |share: f32| sorted[((sorted.len() - 1) as f32 * share) as usize];
    let (background, speech) = (at(0.1), at(0.98));
    (background * 2.5).min(speech * 0.1).max(0.0005)
}

/// The recording as pieces for the speech engine, in order. Anything short and fluent comes back as it was. Pure.
pub(crate) fn pieces(samples: &[i16]) -> Vec<Vec<i16>> {
    let levels: Vec<f32> = samples.chunks(FRAME).map(loudness).collect();
    if levels.len() <= LONG_SILENCE {
        return vec![samples.to_vec()];
    }
    let silent = silence_level(&levels);
    // the frames to keep
    let mut keep: Vec<usize> = Vec::with_capacity(levels.len());
    let mut i = 0;
    while i < levels.len() {
        let mut end = i;
        while end < levels.len() && levels[end] <= silent {
            end += 1;
        }
        if end - i >= LONG_SILENCE {
            keep.extend(i..i + KEPT_SILENCE / 2);
            keep.extend(end - KEPT_SILENCE / 2..end);
        } else {
            keep.extend(i..end);
        }
        if end < levels.len() {
            keep.push(end);
        }
        i = end + 1;
    }
    let mut out = Vec::new();
    let mut from = 0;
    while keep.len() - from > PIECE_MAX {
        let quietness = |at: usize| keep[at - CUT_WIDTH / 2..at + CUT_WIDTH / 2].iter().map(|&f| levels[f]).sum::<f32>();
        let cut = (from + PIECE_MIN..from + PIECE_MAX)
            .min_by(|&a, &b| quietness(a).total_cmp(&quietness(b)))
            .unwrap_or(from + PIECE_MAX);
        out.push(gather(samples, &keep[from..cut]));
        from = cut;
    }
    out.push(gather(samples, &keep[from..]));
    out
}

fn gather(samples: &[i16], frames: &[usize]) -> Vec<i16> {
    frames.iter().flat_map(|&f| &samples[f * FRAME..((f + 1) * FRAME).min(samples.len())]).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ms` of a tone at `level` (0..1), with a little noise so nothing is digitally silent.
    fn sound(ms: usize, level: f32) -> Vec<i16> {
        (0..ms * 16)
            .map(|n| {
                let noise = ((n * 7919) % 101) as f32 / 101.0 - 0.5;
                (((n as f32 * 0.25).sin() * level + noise * 0.002) * 32767.0) as i16
            })
            .collect()
    }
    fn join(parts: &[Vec<i16>]) -> Vec<i16> {
        parts.concat()
    }
    fn loud_frames(s: &[i16]) -> usize {
        s.chunks(FRAME).filter(|f| loudness(f) > 0.05).count()
    }

    #[test]
    fn a_short_fluent_recording_is_untouched() {
        let one = join(&[sound(1500, 0.2), sound(400, 0.0), sound(2000, 0.2)]);
        assert_eq!(pieces(&one), vec![one.clone()]);
        assert_eq!(pieces(&[]), vec![Vec::<i16>::new()]);
        let blip = sound(300, 0.2);
        assert_eq!(pieces(&blip), vec![blip.clone()]);
    }

    #[test]
    fn a_long_think_is_shortened_and_no_speech_is_lost() {
        let halting = join(&[sound(2000, 0.2), sound(40_000, 0.0), sound(3000, 0.2)]);
        let out = pieces(&halting);
        assert_eq!(out.len(), 1);
        assert!(out[0].len() < 7 * RATE, "{} ms left", out[0].len() / 16);
        assert_eq!(loud_frames(&out[0]), loud_frames(&halting), "every spoken frame is still there");
    }

    /// The owner pausing for a minute must not make the sentence "quiet".
    #[test]
    fn a_sentence_with_a_minute_of_silence_passes_the_loudness_gate() {
        let s = join(&[sound(1000, 0.03), sound(60_000, 0.0), sound(1000, 0.03)]);
        assert_eq!(crate::stt::check_audio_pre_gate(&s), crate::stt::AudioPreGate::LowEnergy, "what used to happen");
        for p in pieces(&s) {
            assert_eq!(crate::stt::check_audio_pre_gate(&p), crate::stt::AudioPreGate::Pass);
        }
    }

    #[test]
    fn a_long_recording_is_cut_in_its_pauses() {
        let mut parts = Vec::new();
        for _ in 0..40 {
            parts.push(sound(4500, 0.2));
            parts.push(sound(500, 0.0));
        }
        let talk = join(&parts); // 200 s
        let out = pieces(&talk);
        assert!(out.len() >= 5, "{}", out.len());
        assert_eq!(join(&out), talk, "nothing lost, nothing doubled, in order");
        for p in &out {
            assert!(p.len() <= PIECE_MAX * FRAME);
        }
        for p in &out[..out.len() - 1] {
            assert!(loudness(&p[p.len() - 1600..]) < 0.02, "the cut is inside a pause");
        }
    }

    #[test]
    fn speech_without_a_single_pause_is_still_cut_and_complete() {
        let talk = sound(130_000, 0.2);
        let out = pieces(&talk);
        assert!(out.len() >= 3);
        assert_eq!(join(&out), talk);
    }

    #[test]
    fn a_soft_voice_after_a_loud_one_is_kept() {
        let s = join(&[sound(3000, 0.4), sound(300, 0.0), sound(3000, 0.06), sound(300, 0.0), sound(2000, 0.4)]);
        assert_eq!(join(&pieces(&s)), s);
    }
}
