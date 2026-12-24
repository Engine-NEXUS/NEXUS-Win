//! Act while the owner is still speaking (feature 250, phase P5). In "open Notepad and type hello", Notepad starts
//! opening the moment "open Notepad and" has been heard steadily, instead of after the whole sentence, the endpoint
//! and the final transcript. Off by default (`actWhileSpeaking`).
//!
//! The start rule is Valen-Team/open-skydive's stable-clause gate (`desktop/voice-flow.mjs`, Apache-2.0; see
//! THIRD_PARTY_NOTICES.md; logic re-implemented here, no code copied): a clause counts only when the speaker has moved
//! on past it ("then", or "and" followed by another action), only when it reads the same in two partial transcripts at
//! least 140 ms apart, and never when a hedge word ("if", "not", "actually", "wait", "or" ...) was said.
//!
//! NEXUS limits it further: only opening an app may start early (cheap and harmless if the sentence changes; the
//! opener refuses a repeat launch within 8 s), never with Voice Lock on (the owner check runs on the final capture),
//! never in a Ghost session or a meeting (live partials are off there anyway). When the final transcript arrives it
//! must start with the clause that already ran: then only the rest runs; otherwise the whole sentence runs normally.

use std::time::{Duration, Instant};

/// A clause must read the same for at least this long before it may start.
pub(crate) const STABLE_MS: u64 = 140;
/// A started clause is matched against a final transcript only this long.
const FINAL_WINDOW: Duration = Duration::from_secs(20);

const VETO: &[&str] = &[
    "if", "whether", "unless", "not", "don't", "dont", "instead", "actually", "wait", "stop", "cancel", "or", "maybe",
    "never", "no", "before", "after", "until",
];
const NEXT_VERBS: &[&str] = &[
    "open", "type", "click", "search", "play", "close", "go", "press", "write", "find", "switch", "show", "start", "send",
];

/// Lowercase, punctuation to spaces, wake word and politeness off the front.
pub(crate) fn normalize(text: &str) -> String {
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect();
    let mut words: Vec<&str> = t.split_whitespace().collect();
    while let Some(first) = words.first() {
        if ["nexus", "hey", "ok", "okay", "please"].contains(first) {
            words.remove(0);
        } else {
            break;
        }
    }
    words.join(" ")
}

/// The first clause and whether the speaker has clearly moved past it. Pure.
pub(crate) fn first_clause(text: &str) -> Option<(String, bool)> {
    let t = normalize(text);
    if t.is_empty() {
        return None;
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    for i in 1..words.len() {
        let w = words[i];
        let next = words.get(i + 1).copied();
        let boundary = match w {
            "then" => true,
            "and" if next == Some("then") => true,
            "and" => next.is_some_and(|n| NEXT_VERBS.contains(&n)),
            _ => false,
        };
        if boundary {
            return Some((words[..i].join(" "), true));
        }
    }
    Some((t, false))
}

/// The words after the first clause and its connector ("type hello" from "open notepad and then type hello").
pub(crate) fn rest_after_first(text: &str) -> String {
    let t = normalize(text);
    let Some((clause, true)) = first_clause(&t) else { return String::new() };
    let after = t[clause.len()..].trim_start();
    let after = after.strip_prefix("and then ").or_else(|| after.strip_prefix("then ")).or_else(|| after.strip_prefix("and "));
    tail_as_said(text, after.unwrap_or("").split_whitespace().count())
}

/// The last `words` normalized words of `text` as they were written, so text to type keeps its capitals and commas.
fn tail_as_said(text: &str, words: usize) -> String {
    let (mut left, mut from) = (words, text.len());
    for token in text.split_whitespace().rev() {
        if left == 0 {
            break;
        }
        left = left.saturating_sub(token.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).count());
        from = token.as_ptr() as usize - text.as_ptr() as usize;
    }
    // the speech engine ends a sentence with a full stop; nobody asked for that to be typed
    text[from..].trim().trim_end_matches(['.', '!', ',']).trim_end().to_string()
}

/// "open notepad and type hello" -> ("notepad", "type hello"): a request that opens an app and then does something else.
/// Pure. The caller still has to rule out an app whose own name contains "and" plus a verb.
pub(crate) fn open_then(text: &str) -> Option<(String, String)> {
    if text.contains('?') {
        return None;
    }
    let (clause, true) = first_clause(text)? else { return None };
    let target = early_open_target(&clause)?;
    let rest = rest_after_first(text);
    (!rest.is_empty()).then_some((target, rest))
}

/// The words to type when `rest` is "type <words>".
pub(crate) fn text_to_type(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let words = rest.get(..5).filter(|p| p.eq_ignore_ascii_case("type ")).map(|_| rest[5..].trim())?;
    (!words.is_empty()).then(|| words.to_string())
}

fn vetoed(text: &str) -> bool {
    let t = normalize(text);
    text.contains('?') || t.split_whitespace().any(|w| VETO.contains(&w))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Started {
    pub clause: String,
    pub at: Instant,
    /// What the early action reported, said if nothing else is left to run.
    pub message: Option<String>,
}

/// One turn's partials, then the final transcript.
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    gen: u64,
    candidate: Option<(String, Instant)>,
    pub started: Option<Started>,
    blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FinalPlan {
    /// Nothing started early: run the transcript as it is.
    Unchanged,
    /// The early clause already ran; run only this rest.
    Rest(String),
    /// The early clause already ran and was the whole request: say this.
    AlreadyDone(String),
    /// The final transcript does not start with the clause that ran: run the whole transcript.
    Diverged,
}

impl Tracker {
    /// A partial transcript of turn `gen` at `now`. Returns the clause to start now, at most once per turn.
    /// `safe` decides whether a clause may start early at all.
    pub fn on_partial(&mut self, gen: u64, text: &str, now: Instant, safe: impl Fn(&str) -> bool) -> Option<String> {
        if gen != self.gen {
            *self = Tracker { gen, ..Tracker::default() };
        }
        if self.started.is_some() || self.blocked {
            return None;
        }
        if vetoed(text) {
            self.blocked = true; // a hedge anywhere in the sentence: let the whole thing finish first
            return None;
        }
        let (clause, complete) = first_clause(text)?;
        if !complete {
            self.candidate = None;
            return None;
        }
        match &self.candidate {
            Some((c, since)) if *c == clause => {
                if now.duration_since(*since) >= Duration::from_millis(STABLE_MS) && safe(&clause) {
                    self.started = Some(Started { clause: clause.clone(), at: now, message: None });
                    return Some(clause);
                }
                None
            }
            _ => {
                self.candidate = Some((clause, now));
                None
            }
        }
    }

    /// The final transcript. Consumes what was started.
    pub fn on_final(&mut self, transcript: &str, now: Instant) -> FinalPlan {
        let Some(started) = self.started.take() else { return FinalPlan::Unchanged };
        self.candidate = None;
        if now.duration_since(started.at) > FINAL_WINDOW {
            return FinalPlan::Unchanged;
        }
        let (first, _) = first_clause(transcript).unwrap_or_default();
        // "open Claude and fix the login bug" is one task: "fix the login bug" alone would have lost its agent
        if first != started.clause || crate::agent_request::parse(transcript).is_some() {
            return FinalPlan::Diverged;
        }
        let rest = rest_after_first(transcript);
        if rest.is_empty() {
            FinalPlan::AlreadyDone(started.message.unwrap_or_else(|| "Done, sir.".into()))
        } else {
            FinalPlan::Rest(rest)
        }
    }
}

/// The app the last early start opened, until the rest of that sentence has run.
static OPENED: parking_lot::Mutex<Option<String>> = parking_lot::const_mutex(None);

/// The app that has to be in front before the rest of the sentence may type. Consumed.
pub(crate) fn take_opened_target() -> Option<String> {
    OPENED.lock().take()
}

static TRACKER: once_cell::sync::Lazy<parking_lot::Mutex<Tracker>> =
    once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(Tracker::default()));

/// The app a clause would open, if starting it early is allowed. Pure apart from the parser.
pub(crate) fn early_open_target(clause: &str) -> Option<String> {
    match crate::intent_parser::parse_deterministic(clause)?.intent {
        crate::intent_parser::ParsedIntent::OpenApp { target }
            if !target.trim().is_empty() && !crate::live::safety::is_target_blocked(&target) =>
        {
            Some(target)
        }
        _ => None,
    }
}

/// Called with every live partial transcript (`stt_stream`). Starts the first clause when the rules allow.
pub(crate) fn on_partial<R: tauri::Runtime>(app: &tauri::AppHandle<R>, gen: u64, text: &str) {
    use tauri::Manager;
    let Ok(dir) = app.path().app_data_dir() else { return };
    if !crate::memcore::flag(&dir, "actWhileSpeaking", false)
        || crate::ghost::session_active()
        || crate::commands::read_speaker_verification(app)
    {
        return;
    }
    let Some(clause) = TRACKER.lock().on_partial(gen, text, Instant::now(), |c| early_open_target(c).is_some()) else {
        return;
    };
    let Some(target) = early_open_target(&clause) else { return };
    tracing::info!("[EARLY] starting \"{clause}\" while the owner is still speaking");
    crate::ghost_timing::log("early_start", serde_json::json!({ "clause": clause }));
    std::thread::spawn(move || {
        let message = match crate::command_executor::resolve_and_open_app(&target) {
            Ok(r) => r.message,
            Err(e) => e,
        };
        if let Some(s) = TRACKER.lock().started.as_mut() {
            s.message = Some(message);
        }
    });
}

/// Called with the final transcript before it is routed (`orchestrator::process_transcript_inner`).
pub(crate) fn take_for_final(transcript: &str) -> FinalPlan {
    let mut tracker = TRACKER.lock();
    let clause = tracker.started.as_ref().map(|s| s.clause.clone());
    let plan = tracker.on_final(transcript, Instant::now());
    drop(tracker);
    *OPENED.lock() = match plan {
        FinalPlan::Rest(_) => clause.and_then(|c| early_open_target(&c)),
        _ => None, // a new turn: never hold back its typing for an older sentence
    };
    if plan != FinalPlan::Unchanged {
        tracing::info!("[EARLY] final transcript: {plan:?}");
        crate::ghost_timing::log("early_final", serde_json::json!({ "plan": format!("{plan:?}") }));
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }
    fn ms(base: Instant, n: u64) -> Instant {
        base + Duration::from_millis(n)
    }
    fn always(_: &str) -> bool {
        true
    }

    #[test]
    fn a_clause_counts_only_once_the_speaker_has_moved_past_it() {
        assert_eq!(first_clause("Nexus, open notepad"), Some(("open notepad".into(), false)));
        assert_eq!(first_clause("open notepad and type hello"), Some(("open notepad".into(), true)));
        assert_eq!(first_clause("open notepad and then type"), Some(("open notepad".into(), true)));
        assert_eq!(first_clause("open notepad, then"), Some(("open notepad".into(), true)));
        assert_eq!(first_clause("open salt and pepper"), Some(("open salt and pepper".into(), false)), "'and' + a noun is part of the name");
        assert_eq!(rest_after_first("Open Notepad and then type hello."), "type hello");
        assert_eq!(rest_after_first("open notepad"), "");
    }

    #[test]
    fn a_steady_clause_starts_once_after_140_ms() {
        let mut tr = Tracker::default();
        let b = t0();
        assert_eq!(tr.on_partial(1, "open notepad", b, always), None, "not past it yet");
        assert_eq!(tr.on_partial(1, "open notepad and type", ms(b, 300), always), None, "first sight");
        assert_eq!(tr.on_partial(1, "open notepad and type hel", ms(b, 380), always), None, "only 80 ms steady");
        assert_eq!(tr.on_partial(1, "open notepad and type hello", ms(b, 450), always), Some("open notepad".into()));
        assert_eq!(tr.on_partial(1, "open notepad and type hello world", ms(b, 900), always), None, "once per turn");
    }

    #[test]
    fn a_changing_clause_restarts_the_clock() {
        let mut tr = Tracker::default();
        let b = t0();
        tr.on_partial(1, "open note and type", b, always);
        assert_eq!(tr.on_partial(1, "open notepad and type", ms(b, 200), always), None, "the clause changed");
        assert_eq!(tr.on_partial(1, "open notepad and type hi", ms(b, 360), always), Some("open notepad".into()));
    }

    #[test]
    fn a_hedge_anywhere_blocks_the_whole_turn() {
        let b = t0();
        for text in ["open notepad and if it's slow then", "open notepad or wait", "open notepad and actually type"] {
            let mut tr = Tracker::default();
            tr.on_partial(1, text, b, always);
            assert_eq!(tr.on_partial(1, text, ms(b, 300), always), None, "{text}");
        }
        let mut tr = Tracker::default();
        tr.on_partial(1, "open notepad and wait", b, always);
        assert_eq!(tr.on_partial(1, "open notepad and type hello", ms(b, 300), always), None, "a veto sticks for the turn");
    }

    #[test]
    fn an_unsafe_clause_never_starts_and_a_new_turn_resets() {
        let b = t0();
        let mut tr = Tracker::default();
        tr.on_partial(1, "delete the file and then type", b, |_| false);
        assert_eq!(tr.on_partial(1, "delete the file and then type", ms(b, 300), |_| false), None);
        tr.on_partial(2, "open notepad and type", ms(b, 400), always);
        assert_eq!(tr.on_partial(2, "open notepad and type x", ms(b, 600), always), Some("open notepad".into()));
    }

    #[test]
    fn the_final_transcript_runs_only_what_is_left() {
        let b = t0();
        let mut tr = Tracker::default();
        tr.on_partial(1, "open notepad and type", b, always);
        tr.on_partial(1, "open notepad and type hello", ms(b, 200), always);
        assert_eq!(tr.on_final("Nexus, open Notepad and type hello.", ms(b, 900)), FinalPlan::Rest("type hello".into()));
        assert_eq!(tr.on_final("open notepad and type hello", ms(b, 950)), FinalPlan::Unchanged, "consumed once");
    }

    #[test]
    fn a_final_that_changed_runs_whole_and_one_with_nothing_left_is_already_done() {
        let b = t0();
        let mut tr = Tracker::default();
        tr.on_partial(1, "open notepad and type", b, always);
        tr.on_partial(1, "open notepad and type", ms(b, 200), always);
        assert_eq!(tr.on_final("open notes and type hello", ms(b, 900)), FinalPlan::Diverged);
        // the agent opened early, but its task is run as a whole
        tr.started = Some(Started { clause: "open claude".into(), at: b, message: None });
        assert_eq!(tr.on_final("open claude and fix the login bug", ms(b, 900)), FinalPlan::Diverged);

        let mut tr = Tracker::default();
        tr.on_partial(1, "open notepad then", b, always);
        tr.on_partial(1, "open notepad then", ms(b, 200), always);
        tr.started.as_mut().unwrap().message = Some("Opened Notepad, sir.".into());
        assert_eq!(tr.on_final("open notepad", ms(b, 900)), FinalPlan::AlreadyDone("Opened Notepad, sir.".into()));
    }

    #[test]
    fn opening_an_app_and_then_doing_something_is_two_steps() {
        assert_eq!(open_then("Open Notepad and type hello."), Some(("notepad".into(), "type hello".into())));
        assert_eq!(open_then("nexus, open notepad, then type Hello, Lucky"), Some(("notepad".into(), "type Hello, Lucky".into())));
        assert_eq!(open_then("open character map and then type forty-two"), Some(("character map".into(), "type forty-two".into())));
        for one in ["open notepad", "open salt and pepper", "close notepad and type hello", "should i open notepad and type hello?",
            "he said open notepad and then left", "open 1password and type hello"] {
            assert_eq!(open_then(one), None, "{one}");
        }
        assert_eq!(text_to_type("Type Hello there").as_deref(), Some("Hello there"));
        for no in ["type", "type ", "typewriter", "press enter", "", "é"] {
            assert_eq!(text_to_type(no), None, "{no}");
        }
    }

    #[test]
    fn a_stale_start_is_forgotten() {
        let b = t0();
        let mut tr = Tracker::default();
        tr.on_partial(1, "open notepad and type", b, always);
        tr.on_partial(1, "open notepad and type", ms(b, 200), always);
        assert_eq!(tr.on_final("open notepad and type", ms(b, 30_000)), FinalPlan::Unchanged);
    }

    #[test]
    fn only_opening_an_ordinary_app_may_start_early() {
        assert_eq!(early_open_target("open notepad").as_deref(), Some("notepad"));
        assert!(early_open_target("open 1password").is_none(), "protected apps never start early");
        assert!(early_open_target("close notepad").is_none());
        assert!(early_open_target("send mum hello").is_none());
    }
}
