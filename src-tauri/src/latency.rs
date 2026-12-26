//! Per-turn latency clock (docs/features/134 P0): where do the ~2.6 s between "the user stopped talking"
//! and "NEXUS makes a sound" go? One `[LAT]` line per spoken turn:
//! `[LAT] endwait 320ms | stt 322ms | hop 12ms | parse 289ms | answer 614ms | tts 1278ms | total 2503ms`.
//!
//! `hop` is the trip of the finished text to the screen and back (it includes the wait for the rest of a sentence that
//! ended unfinished). A wake prints its own `[LAT-WAKE]` line.
//!
//! Hooks (all one-liners): capture stop -> `begin()`, transcript ready -> `mark(Transcript)`, transcript back from the
//! screen -> `mark(Received)`, intent known ->
//! `mark(Parsed)`, a Result event leaves the orchestrator -> `mark(Answer)`, the first audio is queued for
//! playback -> `first_audio()`. The audio callback calls `begin()`, so nothing here may block: every access
//! uses `try_lock` and silently skips a sample instead of waiting.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Transcript,
    /// The turn came back from the screen for routing.
    Received,
    Parsed,
    Answer,
}

#[derive(Default, Clone, Debug)]
pub(crate) struct Turn {
    pub speech_end: Option<Instant>,
    /// When the capture ended (after the silence wait).
    pub stopped: Option<Instant>,
    /// The `[LAT-ACT]` line was printed.
    pub acted: bool,
    pub transcript: Option<Instant>,
    pub received: Option<Instant>,
    pub parsed: Option<Instant>,
    pub answer: Option<Instant>,
    /// Time spent assembling the memory context for a cloud request (it sits inside the answer stage).
    pub mem: Option<Duration>,
    /// The answer was streamed into speech (feature 195 C1): "answer" is then the first spoken clause.
    pub streamed: bool,
}

static TURN: Mutex<Option<Turn>> = Mutex::new(None);

/// A turn older than this when the first audio arrives is not a reply to it (proactive speech, a stale mark).
const MAX_TURN_AGE: Duration = Duration::from_secs(60);

/// The capture ended, `since_speech` after the user stopped speaking.
pub fn begin(since_speech: Duration) {
    if let Ok(mut g) = TURN.try_lock() {
        let now = Instant::now();
        *g = Some(Turn {
            speech_end: Some(now.checked_sub(since_speech).unwrap_or(now)),
            stopped: Some(now),
            ..Default::default()
        });
    }
}

/// A local command has taken effect (`kind` is a fixed word, never what was said): print the `[LAT-ACT]` line once.
/// `confirmed` says whether the effect was seen (for an app: its window in front).
pub fn action_done(kind: &str, confirmed: bool) {
    let line = TURN.try_lock().ok().and_then(|mut g| {
        let t = g.as_mut()?;
        if t.acted {
            return None;
        }
        t.acted = true;
        format_action_line(t, kind, confirmed, Instant::now())
    });
    if let Some(line) = line {
        println!("{line}");
    }
}

/// `[LAT-ACT] open_app confirmed | endwait 400ms | stt 300ms | parse 40ms | act 600ms | total 1340ms`
pub(crate) fn format_action_line(t: &Turn, kind: &str, confirmed: bool, now: Instant) -> Option<String> {
    let start = t.speech_end?;
    if now.saturating_duration_since(start) > MAX_TURN_AGE {
        return None;
    }
    let mut parts = vec![format!("{kind} {}", if confirmed { "confirmed" } else { "unconfirmed" })];
    let mut prev = start;
    for (label, at) in [("endwait", t.stopped), ("stt", t.transcript), ("hop", t.received), ("parse", t.parsed)] {
        if let Some(at) = at {
            parts.push(format!("{label} {}ms", ms(prev, at)));
            prev = at;
        }
    }
    parts.push(format!("act {}ms", ms(prev, now)));
    parts.push(format!("total {}ms", ms(start, now)));
    Some(format!("[LAT-ACT] {}", parts.join(" | ")))
}

/// A line of speech starts: how long opening the speaker and getting the stage ready took, both counted from the moment
/// they were begun, and how long audio that was ready had to wait for them (`held`: what the listener loses).
/// `path` is a fixed word: `early` (begun while the voice was being made), `after`, or `stored` (a ready-made line).
pub fn voice_started(path: &str, output: Duration, stage: Duration, held: Duration) {
    println!("{}", format_voice_line(path, output, stage, held)); // read by scripts/summarize-latency.mjs
}

pub(crate) fn format_voice_line(path: &str, output: Duration, stage: Duration, held: Duration) -> String {
    format!("[LAT-OUT] {path} | output {}ms | stage {}ms | held {}ms", output.as_millis(), stage.as_millis(), held.as_millis())
}

/// The wake word was accepted and listening starts, `ms` after it was detected. `path` is a fixed word.
pub fn wake_ready(ms: u64, path: &str) {
    println!("[LAT-WAKE] {path} | total {ms}ms");
}

/// Record the first time `stage` is reached in the current turn.
pub fn mark(stage: Stage) {
    if let Ok(mut g) = TURN.try_lock() {
        if let Some(t) = g.as_mut() {
            let slot = match stage {
                Stage::Transcript => &mut t.transcript,
                Stage::Received => &mut t.received,
                Stage::Parsed => &mut t.parsed,
                Stage::Answer => &mut t.answer,
            };
            if slot.is_none() {
                *slot = Some(Instant::now());
            }
        }
    }
}

/// Add the time spent building the memory context for this turn's cloud request. Accumulates if the
/// context is built more than once (follow-up turns); never blocks.
pub fn record_mem(spent: Duration) {
    if let Ok(mut g) = TURN.try_lock() {
        if let Some(t) = g.as_mut() {
            t.mem = Some(t.mem.unwrap_or_default() + spent);
        }
    }
}

/// The answer is being streamed into speech: its first clause marks the answer stage.
pub fn note_streamed() {
    if let Ok(mut g) = TURN.try_lock() {
        if let Some(t) = g.as_mut() {
            t.streamed = true;
        }
    }
}

/// Did this turn get as far as words? Pure.
fn was_answered(t: &Turn) -> bool {
    t.transcript.is_some() || t.received.is_some()
}

/// The first audio of the reply is being played: print the line and close the turn (later chunks are no-ops).
pub fn first_audio() {
    crate::screen_quick::note_first_audio();
    let taken = TURN.try_lock().ok().and_then(|mut g| g.take());
    // A capture that was cancelled leaves its start behind; the next notice NEXUS speaks is no reply to it (log
    // 2026-12-26: "answer 24735ms" was "Claude Code has finished").
    if let Some(t) = taken.filter(was_answered) {
        if let Some(line) = format_line(&t, Instant::now()) {
            println!("{line}"); // a leading [LAT] tag is whitelisted in scripts/run.ps1
        }
    }
}

/// How long ago the user stopped speaking (None when no turn is open). For the `[SCREEN]` line.
pub fn since_speech_end() -> Option<Duration> {
    let g = TURN.try_lock().ok()?;
    let t = g.as_ref()?.speech_end?;
    let d = t.elapsed();
    (d <= MAX_TURN_AGE).then_some(d)
}

fn ms(a: Instant, b: Instant) -> u128 {
    b.saturating_duration_since(a).as_millis()
}

/// Build the `[LAT]` line. Each stage shows the time since the previous stage that was reached; stages that
/// never happened (a local command has no cloud answer) are skipped. `None` for a stale or empty turn.
pub(crate) fn format_line(t: &Turn, now: Instant) -> Option<String> {
    let start = t.speech_end?;
    if now.saturating_duration_since(start) > MAX_TURN_AGE {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut prev = start;
    for (label, at) in [
        ("endwait", t.stopped),
        ("stt", t.transcript),
        ("hop", t.received),
        ("parse", t.parsed),
        ("answer", t.answer),
    ] {
        if let Some(at) = at {
            parts.push(format!("{label} {}ms", ms(prev, at)));
            prev = at;
        }
    }
    parts.push(format!("tts {}ms", ms(prev, now)));
    parts.push(format!("total {}ms", ms(start, now)));
    if let Some(m) = t.mem {
        // Informational: already inside "answer", so it is not part of the delta chain above.
        parts.push(format!("mem {}ms", m.as_millis()));
    }
    if t.streamed {
        parts.push("streamed".to_string());
    }
    Some(format!("[LAT] {}", parts.join(" | ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    #[test]
    fn a_cloud_turn_shows_every_stage_as_a_delta_and_the_total() {
        let b = Instant::now();
        let t = Turn {
            speech_end: Some(b),
            transcript: Some(at(b, 322)),
            parsed: Some(at(b, 611)),
            answer: Some(at(b, 1225)),
            ..Default::default()
        };
        let line = format_line(&t, at(b, 2503)).unwrap();
        assert_eq!(line, "[LAT] stt 322ms | parse 289ms | answer 614ms | tts 1278ms | total 2503ms");
    }

    #[test]
    fn a_started_voice_says_how_long_its_audio_waited() {
        let ms = Duration::from_millis;
        assert_eq!(format_voice_line("early", ms(42), ms(61), ms(3)), "[LAT-OUT] early | output 42ms | stage 61ms | held 3ms");
    }

    #[test]
    fn the_trip_to_the_screen_is_its_own_stage() {
        let b = Instant::now();
        let t = Turn {
            speech_end: Some(b),
            stopped: Some(at(b, 240)),
            transcript: Some(at(b, 540)),
            received: Some(at(b, 565)),
            parsed: Some(at(b, 580)),
            ..Default::default()
        };
        assert_eq!(
            format_line(&t, at(b, 700)).unwrap(),
            "[LAT] endwait 240ms | stt 300ms | hop 25ms | parse 15ms | tts 120ms | total 700ms"
        );
        assert_eq!(
            format_action_line(&t, "open_app", true, at(b, 900)).unwrap(),
            "[LAT-ACT] open_app confirmed | endwait 240ms | stt 300ms | hop 25ms | parse 15ms | act 320ms | total 900ms"
        );
    }

    #[test]
    fn a_cancelled_capture_is_no_turn() {
        let b = Instant::now();
        assert!(!was_answered(&Turn { speech_end: Some(b), stopped: Some(b), answer: Some(b), ..Default::default() }));
        assert!(was_answered(&Turn { speech_end: Some(b), transcript: Some(b), ..Default::default() }));
        assert!(was_answered(&Turn { speech_end: Some(b), received: Some(b), ..Default::default() }), "a typed command");
    }

    #[test]
    fn a_local_command_without_a_cloud_answer_skips_that_stage() {
        let b = Instant::now();
        let t = Turn { speech_end: Some(b), transcript: Some(at(b, 300)), parsed: Some(at(b, 340)), ..Default::default() };
        let line = format_line(&t, at(b, 380)).unwrap();
        assert_eq!(line, "[LAT] stt 300ms | parse 40ms | tts 40ms | total 380ms");
    }

    #[test]
    fn memory_time_is_reported_separately_and_only_when_recorded() {
        let b = Instant::now();
        let mut t = Turn { speech_end: Some(b), transcript: Some(at(b, 300)), answer: Some(at(b, 900)), ..Default::default() };
        assert!(!format_line(&t, at(b, 1500)).unwrap().contains("mem"));
        t.mem = Some(Duration::from_millis(7));
        let line = format_line(&t, at(b, 1500)).unwrap();
        assert!(line.ends_with("| total 1500ms | mem 7ms"), "{line}");
    }

    #[test]
    fn an_action_line_counts_from_the_end_of_speech_including_the_silence_wait() {
        let b = Instant::now();
        let t = Turn {
            speech_end: Some(b),
            stopped: Some(at(b, 400)),
            transcript: Some(at(b, 700)),
            parsed: Some(at(b, 740)),
            ..Default::default()
        };
        assert_eq!(
            format_action_line(&t, "open_app", true, at(b, 1340)).unwrap(),
            "[LAT-ACT] open_app confirmed | endwait 400ms | stt 300ms | parse 40ms | act 600ms | total 1340ms"
        );
        assert!(format_action_line(&t, "command", false, at(b, 800)).unwrap().starts_with("[LAT-ACT] command unconfirmed |"));
        assert!(format_action_line(&t, "command", true, at(b, 61_000)).is_none());
    }

    #[test]
    fn a_streamed_answer_is_tagged_at_the_end() {
        let b = Instant::now();
        let mut t = Turn { speech_end: Some(b), answer: Some(at(b, 700)), ..Default::default() };
        assert!(!format_line(&t, at(b, 900)).unwrap().contains("streamed"));
        t.streamed = true;
        assert!(format_line(&t, at(b, 900)).unwrap().ends_with("| total 900ms | streamed"));
    }

    #[test]
    fn a_stale_or_empty_turn_prints_nothing() {
        let b = Instant::now();
        assert!(format_line(&Turn::default(), at(b, 10)).is_none());
        let t = Turn { speech_end: Some(b), ..Default::default() };
        assert!(format_line(&t, at(b, 61_000)).is_none(), "proactive speech long after the last turn is not a reply");
    }
}
