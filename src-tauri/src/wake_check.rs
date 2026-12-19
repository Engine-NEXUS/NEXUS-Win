//! The "smart" wake check (`"wakeVerifyMode": "smart"`): when may a call that the wake model detected be thrown away?
//!
//! The older check asks speech-to-text to write the 2.5 s of audio and drops the call unless the name is in the text. One
//! short word with no sentence around it is often written wrong (measured 2026-12-05: "Nexus" came back as "But so" and
//! "Nixon"), and without a cloud key the local engine is too slow to answer at all, so voice wake never worked.
//!
//! The idea here: a deliberate call is a **short word with quiet before it**; a television or a conversation is not. So
//! * a call that stands alone is only dropped on clear evidence (a longer sentence, or an everyday word),
//! * a slow, missing or failing speech engine never silences a call that stands alone,
//! * audio full of talk is judged as strictly as before.
//!
//! Pure: no I/O, so every rule is a unit test. Not measured on a recorded test set yet; the `[WAKE-CHECK]` log line is
//! there to count real outcomes.

/// 20 ms at 16 kHz.
const FRAME: usize = 320;
/// A lone "Nexus" or "Hey Nexus" fits; a sentence does not.
pub const MAX_CALL_MS: u32 = 1200;
/// Quiet needed before the word.
pub const MIN_QUIET_BEFORE_MS: u32 = 800;
/// Wake model score needed to overrule a transcript that does not contain the name.
pub const OVERRULE_PROB: f32 = 0.72;
/// Lowest score a real detection has; below it there is no acoustic evidence (the barge-in candidates).
pub const DETECTION_PROB: f32 = 0.68;
/// A transcript this short may be the name written wrong; a longer one is somebody saying something else.
const MAX_MISHEARD_WORDS: usize = 2;
/// Letter changes allowed between the words and "nexus". Three let "Exactly" through (0.86) as readily as a real call
/// written "Henrikus" (0.87), so it stays at two and a few real calls need a second try.
const MAX_NAME_DISTANCE: usize = 2;

/// Short things people say, or that speech-to-text writes for noise. They never overrule.
const EVERYDAY: &[&str] = &[
    "next", "texas", "text", "test", "yes", "no", "okay", "ok", "yeah", "hello", "hi", "hey", "thanks", "thank", "you",
    "bye", "stop", "what", "so", "sir", "please", "nice", "necklace",
];

/// How the sound before the detection is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub speech_ms: u32,
    pub quiet_before_ms: u32,
}

impl Shape {
    /// One short utterance with quiet before it.
    pub fn stands_alone(&self) -> bool {
        self.speech_ms > 0 && self.speech_ms <= MAX_CALL_MS && self.quiet_before_ms >= MIN_QUIET_BEFORE_MS
    }
}

/// Measure the 16 kHz audio that ends at the detection. The speech threshold follows both the room's floor and the
/// loudest part, so a quiet microphone and a loud one are judged the same way.
pub fn shape(audio: &[f32]) -> Shape {
    let rms: Vec<f32> = audio
        .chunks_exact(FRAME)
        .map(|f| (f.iter().map(|s| s * s).sum::<f32>() / FRAME as f32).sqrt())
        .collect();
    let none = Shape { speech_ms: 0, quiet_before_ms: 0 };
    if rms.is_empty() {
        return none;
    }
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let floor = sorted[sorted.len() / 5];
    let loud = sorted[sorted.len() - 1];
    let threshold = (floor * 4.0).max(loud * 0.15).max(0.002);
    let (Some(first), Some(last)) = (rms.iter().position(|r| *r > threshold), rms.iter().rposition(|r| *r > threshold))
    else {
        return none;
    };
    let ms = |frames: usize| (frames * 20) as u32;
    Shape { speech_ms: ms(last - first + 1), quiet_before_ms: ms(first) }
}

/// Before any speech-to-text: wake at once?
///
/// Only when there is no fast engine to ask. With one, even a very sure call is asked: live use on 2026-12-06 showed
/// 19 calls woken unasked at a score of 0.90 or more, and the one-second check costs about a quarter of a second.
///
/// Nothing checks the words on this path, so it follows the same rule as a call whose check timed out
/// (`wakeword_oww::fire_unchecked`): a confident score and a quiet room. Below that the candidate goes on to the slow
/// local check instead (live log 2026-12-17: a room sound at 0.869 woke NEXUS with no words checked).
pub fn fire_without_asking(shape: Shape, prob: f32, engine_is_fast: bool, quiet: bool) -> bool {
    shape.stands_alone() && prob.is_finite() && !engine_is_fast && quiet && prob >= SURE_WITHOUT_CHECK_PROB
}

/// Score a call needs to wake NEXUS when no speech-to-text checked its words. Same value as
/// `wakeword_oww::VERIFY_FAIL_OPEN_PROB_FLOOR` (a test keeps them equal).
pub const SURE_WITHOUT_CHECK_PROB: f32 = 0.90;

/// Speech-to-text answered and the name is not in the text. Wake anyway?
///
/// The words must SOUND like the name. The first version accepted any one or two words, and 16 times in one day that
/// woke NEXUS on "Alexa?", "Exactly", "Good night", "See?" and empty noise.
pub fn overrule(shape: Shape, prob: f32, transcript: &str) -> bool {
    if !shape.stands_alone() || !(prob >= OVERRULE_PROB) {
        return false;
    }
    let words: Vec<String> = transcript
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    if words.is_empty() || words.len() > MAX_MISHEARD_WORDS {
        return false;
    }
    if words.iter().all(|w| EVERYDAY.contains(&w.as_str())) {
        return false;
    }
    name_distance(&words) <= MAX_NAME_DISTANCE
}

/// How far the nearest-sounding stretch of these words is from "nexus", in letter changes (0 = it is there). Each word is
/// tried, and each pair joined ("can exist" is "canexist"). Pure.
pub fn name_distance(words: &[String]) -> usize {
    let mut texts: Vec<String> = words.iter().map(|w| w.chars().filter(|c| c.is_ascii_alphabetic()).collect()).collect();
    for pair in words.windows(2) {
        texts.push(pair.iter().flat_map(|w| w.chars()).filter(|c| c.is_ascii_alphabetic()).collect());
    }
    texts.iter().filter(|t| !t.is_empty()).map(|t| best_substring_distance(t, "nexus")).min().unwrap_or(usize::MAX)
}

/// Edit distance between `pattern` and the closest substring of `text` (a free start and end in `text`). Pure.
fn best_substring_distance(text: &str, pattern: &str) -> usize {
    let (t, p): (Vec<char>, Vec<char>) = (text.chars().collect(), pattern.chars().collect());
    let mut prev: Vec<usize> = vec![0; t.len() + 1];
    for i in 1..=p.len() {
        let mut cur = vec![i; t.len() + 1];
        for j in 1..=t.len() {
            let cost = usize::from(p[i - 1] != t[j - 1]);
            cur[j] = (prev[j - 1] + cost).min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        prev = cur;
    }
    prev.into_iter().min().unwrap_or(usize::MAX)
}

/// Speech-to-text did not answer. Wake anyway?
pub fn fire_without_answer(shape: Shape, prob: f32) -> bool {
    shape.stands_alone() && prob >= DETECTION_PROB
}

// ---- "Try again" rule (the way Hey Siri treats a second attempt) ----
//
// One "Nixon" is not enough to wake: on 6 December a lone "Hey Nixon." (0.73) and "Nixon." (0.77) were false wakes. But in
// the owner's live test (2026-12-14, 20 calls) the misses were a call written "Hey Nixon!" (0.78) or a speech check that
// timed out, and the owner said it again at once. Apple's detector keeps a near miss for a few seconds and lets the
// repeat through more easily. Two name-like near misses in a row from a TV are rare; one is common.

/// How long a near miss keeps the door open for the second try.
pub const REPEAT_WINDOW_MS: u64 = 6000;
/// Letter changes from "nexus" that still count as "close to the name" for the near miss and its repeat. Three would let
/// "Exactly" in, so it stays at the overrule's two, plus the known readings below.
const NEAR_MISS_DISTANCE: usize = MAX_NAME_DISTANCE;
/// How speech-to-text has written the owner's "Nexus" that is further than two letters away (seen 2026-12-05, -12, -14).
const KNOWN_CALL_READINGS: &[&str] = &["nixon", "nixons", "nickson"];
/// Longest transcript (in words) that can be a misheard call ("Hey, Nixon." is 2).
const NEAR_MISS_MAX_WORDS: usize = 3;

fn words_of(transcript: &str) -> Vec<String> {
    transcript.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A short transcript that sounds close to the name ("Hey Nixon!", "Nexis", "the nexes"), but not everyday words only.
/// Pure.
pub fn sounds_like_a_call(transcript: &str) -> bool {
    let words = words_of(transcript);
    if words.is_empty() || words.len() > NEAR_MISS_MAX_WORDS || words.iter().all(|w| EVERYDAY.contains(&w.as_str())) {
        return false;
    }
    let named: Vec<String> = words.into_iter().filter(|w| !EVERYDAY.contains(&w.as_str())).collect();
    named.iter().any(|w| KNOWN_CALL_READINGS.contains(&w.as_str())) || name_distance(&named) <= NEAR_MISS_DISTANCE
}

/// Does this rejected candidate open the "try again" window? `transcript` is `None` when the speech check failed (timed
/// out, errored). A failure counts only for a call that stands alone; a transcript only when it sounds like the name.
pub fn opens_repeat_window(shape: Shape, prob: f32, transcript: Option<&str>) -> bool {
    if !(prob >= DETECTION_PROB) {
        return false;
    }
    match transcript {
        None => shape.stands_alone(),
        Some(t) => sounds_like_a_call(t),
    }
}

/// The second try: a real detection inside the window, whose transcript also sounds like the name or did not come back.
/// `since_near_miss_ms` is `None` when there was no near miss. Pure.
pub fn repeat_wakes(since_near_miss_ms: Option<u64>, prob: f32, transcript: Option<&str>) -> bool {
    let Some(age) = since_near_miss_ms else { return false };
    if age > REPEAT_WINDOW_MS || !(prob >= DETECTION_PROB) {
        return false;
    }
    match transcript {
        None => true,
        Some(t) => sounds_like_a_call(t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Room floor with bursts of a tone at the given places (milliseconds), 2.5 s long like the real window.
    fn audio(floor: f32, level: f32, words: &[(u32, u32)]) -> Vec<f32> {
        (0..40_000)
            .map(|i| {
                let ms = i as u32 / 16;
                let amp = if words.iter().any(|(a, b)| ms >= *a && ms < *b) { level } else { floor };
                if i % 2 == 0 { amp } else { -amp }
            })
            .collect()
    }
    const CALL: Shape = Shape { speech_ms: 600, quiet_before_ms: 1700 };
    const TALK: Shape = Shape { speech_ms: 2400, quiet_before_ms: 0 };

    #[test]
    fn a_lone_word_after_quiet_stands_alone_on_a_quiet_or_a_loud_microphone() {
        for (floor, level) in [(0.00002, 0.008), (0.0005, 0.05), (0.004, 0.5)] {
            let s = shape(&audio(floor, level, &[(1700, 2300)]));
            assert!(s.stands_alone(), "{floor} {level} {s:?}");
            assert_eq!((s.speech_ms, s.quiet_before_ms), (600, 1700));
        }
    }

    #[test]
    fn a_small_click_far_quieter_than_the_call_does_not_count_as_talk() {
        let mut a = audio(0.00002, 0.3, &[(1700, 2300)]);
        for s in &mut a[16 * 300..16 * 340] {
            *s *= 500.0; // about 0.01: well above the room, far below the voice
        }
        assert!(shape(&a).stands_alone(), "{:?}", shape(&a));
    }

    #[test]
    fn talk_a_late_sentence_and_silence_do_not_stand_alone() {
        // television: words all through the window
        let tv = shape(&audio(0.001, 0.1, &[(0, 500), (700, 1400), (1600, 2500)]));
        assert!(!tv.stands_alone(), "{tv:?}");
        // something said just before the word
        let after_talk = shape(&audio(0.001, 0.1, &[(200, 700), (1700, 2300)]));
        assert!(!after_talk.stands_alone(), "{after_talk:?}");
        // a long utterance after quiet
        assert!(!shape(&audio(0.001, 0.1, &[(900, 2500)])).stands_alone());
        // a short one that starts too soon
        assert!(!shape(&audio(0.001, 0.1, &[(500, 1100)])).stands_alone());
        assert!(!shape(&audio(0.001, 0.001, &[])).stands_alone(), "an even hum has no word in it");
        assert!(!shape(&[]).stands_alone());
    }

    #[test]
    fn what_the_speech_check_wrote_for_real_calls_still_wakes() {
        // seen in the log of 5 and 6 December, all said as "Nexus"
        for (said, prob) in [("Henixes.", 0.748), ("The Enexes.", 0.757), ("Inexistence.", 0.896), ("Can exist?", 0.807), ("Nexis.", 0.73)] {
            assert!(overrule(CALL, prob, said), "{said} {prob}");
        }
    }

    #[test]
    fn what_woke_it_by_mistake_on_6_december_no_longer_does() {
        for (said, prob) in [
            ("Alexa?", 0.831), ("Alexa?", 0.763), ("Exactly.", 0.858), ("Good night.", 0.731), ("See?", 0.734),
            ("English audio.", 0.754), ("", 0.842), ("But so,", 0.737), ("Hey Nixon.", 0.726), ("Nixon.", 0.767),
            // three letters away: could be a real call written badly, but is as near as "Exactly", so it needs a retry
            ("Henrikus.", 0.865),
        ] {
            assert!(!overrule(CALL, prob, said), "{said:?} {prob}");
        }
    }

    #[test]
    fn one_nixon_still_does_not_wake_but_it_opens_the_try_again_window() {
        // 6 December false wakes stay refused on their own
        assert!(!overrule(CALL, 0.726, "Hey Nixon."));
        assert!(!repeat_wakes(None, 0.787, Some("Hey, Nixon.")), "no earlier near miss");
        // 14 December live test: "Hey Nixon!" (0.776) then the owner said it again
        assert!(opens_repeat_window(CALL, 0.776, Some("Hey Nixon!")));
        assert!(repeat_wakes(Some(2_600), 0.896, Some("Hey Nixon")));
        assert!(repeat_wakes(Some(4_500), 0.915, None), "the second try timed out: still wakes");
        assert!(repeat_wakes(Some(3_000), 0.80, Some("Nexis")));
    }

    #[test]
    fn the_try_again_window_needs_a_call_like_near_miss_and_closes() {
        for t in ["Can't say", "Okay, sure.", "But I may accept it.", "Hey", "Thank you.", "", "What title is it?", "Exactly"] {
            assert!(!sounds_like_a_call(t), "{t:?}");
            assert!(!opens_repeat_window(CALL, 0.9, Some(t)), "{t:?}");
        }
        for t in ["Hey Nixon!", "Nixon.", "Nexis", "the nexes", "Hey, Nexus"] {
            assert!(sounds_like_a_call(t), "{t:?}");
        }
        assert!(!opens_repeat_window(CALL, 0.60, Some("Nixon")), "below a real detection");
        assert!(opens_repeat_window(CALL, 0.80, None), "a lone call whose check timed out");
        assert!(!opens_repeat_window(TALK, 0.95, None), "a timeout during talk opens nothing");
        assert!(!repeat_wakes(Some(REPEAT_WINDOW_MS + 1), 0.95, Some("Nixon")), "window closed");
        assert!(!repeat_wakes(Some(1_000), 0.95, Some("I'm going to go.")), "the second candidate is talk");
        assert!(!repeat_wakes(Some(1_000), 0.50, None), "no real detection");
        assert!(!repeat_wakes(Some(1_000), f32::NAN, None));
    }

    #[test]
    fn the_name_distance_counts_letter_changes_in_the_closest_stretch() {
        let w = |s: &str| s.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        assert_eq!(name_distance(&w("nexus")), 0);
        assert_eq!(name_distance(&w("the nexes")), 1);
        assert_eq!(name_distance(&w("henixes")), 2);
        assert_eq!(name_distance(&w("can exist")), 1, "joined it holds nexis");
        assert_eq!(name_distance(&w("henrikus")), 3);
        assert_eq!(name_distance(&w("exactly")), 3);
        assert!(name_distance(&w("good night")) > 3);
        assert!(name_distance(&w("alexa")) >= 3);
        assert_eq!(name_distance(&[]), usize::MAX);
    }

    #[test]
    fn sentences_everyday_words_weak_scores_and_busy_audio_are_still_refused() {
        for text in ["But first, the news", "What is happening to each other?", "next", "Thank you.", "Okay.", "Hey you", ""] {
            assert!(!overrule(CALL, 0.95, text), "{text}");
        }
        assert!(!overrule(CALL, 0.70, "Henixes."), "below the overrule score");
        assert!(!overrule(TALK, 0.99, "Henixes."), "talk all around it");
        assert!(!overrule(CALL, f32::NAN, "Henixes."));
    }

    #[test]
    fn without_a_fast_engine_a_lone_call_wakes_and_talk_does_not() {
        assert!(fire_without_asking(CALL, 0.92, false, true), "no cloud key: a sure lone call in a quiet room wakes");
        assert!(!fire_without_asking(CALL, 0.70, false, true), "below the floor: ask the slow local engine instead");
        assert!(!fire_without_asking(CALL, 0.869, false, true), "the 2026-12-17 room sound");
        assert!(!fire_without_asking(CALL, 0.99, false, false), "room full of speech: never unchecked");
        assert!(!fire_without_asking(CALL, 0.70, true, true), "a fast engine is asked");
        assert!(!fire_without_asking(CALL, 0.99, true, true), "with a fast engine even a very sure call is asked");
        assert!(!fire_without_asking(TALK, 0.99, true, true));
        assert!(!fire_without_asking(TALK, 0.99, false, true));
        assert!(!fire_without_asking(CALL, 0.0, false, true), "no wake model evidence");
        assert!(!fire_without_asking(CALL, f32::NAN, false, true));
        assert!(fire_without_asking(CALL, SURE_WITHOUT_CHECK_PROB, false, true), "boundary");
    }

    #[test]
    fn an_engine_that_does_not_answer_cannot_silence_a_lone_call() {
        assert!(fire_without_answer(CALL, 0.724));
        assert!(!fire_without_answer(TALK, 0.97));
        assert!(!fire_without_answer(CALL, 0.0));
    }
}
