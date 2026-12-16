//! Interruption counters (docs/features/195 phase C0): measure barge-in before changing it.
//!
//! One `[BARGE]` line per interruption attempt, printed when its outcome is known:
//! `[BARGE] resume | onset->decision 812ms | heard 9/24 words | session onset 3 stop 1 route 1 resume 1 dropped 0`.
//!
//! - `onset`: the echo gate fired while NEXUS was speaking (`wakeword_oww.rs`).
//! - outcome: `stop` (pure stop word), `route` (a reply / new request cut NEXUS off), `resume` (echo, filler or
//!   background talk — NEXUS carried on: a false cut), `dropped` (no transcript, STT error or non-owner voice).
//! - `heard`: how many words of the reply had been played when the onset fired (from `speech_sync`).
//!
//! Glue is non-blocking (`try_lock`); the counters are process-wide for this run of NEXUS.

use std::sync::Mutex;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stop,
    Route,
    Resume,
    Dropped,
}

impl Outcome {
    fn label(self) -> &'static str {
        match self {
            Outcome::Stop => "stop",
            Outcome::Route => "route",
            Outcome::Resume => "resume",
            Outcome::Dropped => "dropped",
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Totals {
    pub onset: u32,
    pub stop: u32,
    pub route: u32,
    pub resume: u32,
    pub dropped: u32,
}

#[derive(Default)]
struct State {
    totals: Totals,
    /// The open attempt: when the onset fired and how much of the reply had been heard.
    open: Option<(Instant, Option<(usize, usize)>)>,
    /// The words of the reply that had been played when the last onset fired (kept until the next onset).
    heard_text: Option<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// A barge capture plus its transcription finishes well inside this (capture cap 10 s + STT).
const STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

/// The echo gate fired while NEXUS was speaking.
pub fn note_onset() {
    let heard = crate::speech_sync::heard_words();
    let heard_text = crate::speech_sync::heard_text();
    if let Ok(mut g) = STATE.try_lock() {
        let s = g.get_or_insert_with(State::default);
        s.totals.onset += 1;
        s.open = Some((Instant::now(), heard));
        s.heard_text = heard_text;
    }
}

/// What the owner had heard of the reply when they started talking over it, for keeping only that in memory.
pub fn heard_at_onset() -> Option<String> {
    STATE.try_lock().ok().and_then(|g| g.as_ref().and_then(|s| s.heard_text.clone()))
}

/// The open attempt ended with `outcome`. Prints the `[BARGE]` line. A call without an open attempt is ignored
/// (the barge path is the only caller, but a capture can end twice on some error paths).
pub fn note_outcome(outcome: Outcome) {
    let line = STATE.try_lock().ok().and_then(|mut g| {
        let s = g.get_or_insert_with(State::default);
        let (at, heard) = s.open.take()?;
        // An attempt whose capture never reported back is not the one this outcome belongs to.
        if at.elapsed() > STALE_AFTER {
            return None;
        }
        bump(&mut s.totals, outcome);
        Some(format_line(outcome, at.elapsed().as_millis(), heard, &s.totals))
    });
    if let Some(line) = line {
        println!("{line}"); // [BARGE] is whitelisted in scripts/run.ps1
    }
}

pub(crate) fn bump(t: &mut Totals, outcome: Outcome) {
    match outcome {
        Outcome::Stop => t.stop += 1,
        Outcome::Route => t.route += 1,
        Outcome::Resume => t.resume += 1,
        Outcome::Dropped => t.dropped += 1,
    }
}

pub(crate) fn format_line(outcome: Outcome, decision_ms: u128, heard: Option<(usize, usize)>, t: &Totals) -> String {
    let heard = match heard {
        Some((h, total)) => format!("heard {h}/{total} words"),
        None => "heard unknown".to_string(),
    };
    format!(
        "[BARGE] {} | onset->decision {}ms | {} | session onset {} stop {} route {} resume {} dropped {}",
        outcome.label(),
        decision_ms,
        heard,
        t.onset,
        t.stop,
        t.route,
        t.resume,
        t.dropped
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_the_outcome_timing_heard_words_and_totals() {
        let mut t = Totals { onset: 3, ..Default::default() };
        bump(&mut t, Outcome::Resume);
        bump(&mut t, Outcome::Stop);
        let line = format_line(Outcome::Stop, 812, Some((9, 24)), &t);
        assert_eq!(
            line,
            "[BARGE] stop | onset->decision 812ms | heard 9/24 words | session onset 3 stop 1 route 0 resume 1 dropped 0"
        );
    }

    #[test]
    fn unknown_heard_words_say_so() {
        let line = format_line(Outcome::Dropped, 5, None, &Totals::default());
        assert!(line.contains("heard unknown"), "{line}");
        assert!(line.starts_with("[BARGE] dropped"), "{line}");
    }

    #[test]
    fn each_outcome_counts_in_its_own_bucket() {
        let mut t = Totals::default();
        for o in [Outcome::Stop, Outcome::Route, Outcome::Route, Outcome::Resume, Outcome::Dropped] {
            bump(&mut t, o);
        }
        assert_eq!(t, Totals { onset: 0, stop: 1, route: 2, resume: 1, dropped: 1 });
    }
}
