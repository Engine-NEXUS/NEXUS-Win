//! A chat answer may only talk. The cloud chat model is told it cannot act, and still says it did: live log 2026-12-22
//! 14:27-14:28 IST, three unmatched requests were answered "Got it. I'll shut down the laptop as soon as the cloud sync
//! finishes.", "Looks like Claude's all done." and "Got it. Shutting down the laptop now." and nothing happened. This
//! module reads a chat answer before it is spoken and replaces one that claims an action on this computer (or the state
//! of a coding agent, which the model cannot see) with an honest line. Pure apart from the log line in `checked`.

/// What NEXUS says instead of a claimed action.
pub const HONEST_LINE: &str =
    "Sorry sir, I couldn't do that as heard, so nothing was done. Please say it again as a direct command.";

/// Words that open a first-person claim: "I'll shut ...", "I've sent ...", "Let me open ...".
const CLAIM_OPENERS: &[&str] = &[
    "i'll", "i will", "i've", "i have", "i'm", "i am", "i just", "let me", "i'm going to", "i am going to", "i'll go ahead and",
    "i will go ahead and", "i've gone ahead and", "i have gone ahead and", "i've now", "i have now", "i'll now", "i will now",
];

/// Device actions the chat model can never perform. Matched at the start of the words after an opener, or as the first
/// words of a sentence ("Shutting down the laptop now.").
const ACTIONS: &[&str] = &[
    "shut down", "shutting down", "shut it down", "shut the", "shut your", "shut off", "turn off", "turning off", "turned off",
    "power off", "powering off", "powered off", "restart", "restarting", "restarted", "reboot", "rebooting", "rebooted", "lock",
    "locking", "locked", "put your laptop", "put the laptop", "putting your", "sleep the", "hibernate", "hibernating", "open",
    "opening", "opened", "launch", "launching", "launched", "close", "closing", "closed", "send", "sending", "sent", "message",
    "messaging", "messaged", "email", "emailing", "emailed", "call", "calling", "called", "play", "playing", "played", "pause",
    "pausing", "paused", "remind", "set a reminder", "setting a reminder", "set an alarm", "setting an alarm", "set a timer",
    "setting a timer", "schedule", "scheduling", "scheduled", "type", "typing", "typed", "delete", "deleting", "deleted",
    "install", "installing", "installed", "save", "saving", "saved", "start", "starting", "started", "run", "running", "ran",
    "watch", "watching", "monitor", "monitoring", "keep an eye", "keep track", "track", "tracking", "notify", "let you know when",
    "tell you when", "update you when", "commit", "committing", "committed", "push", "pushing", "pushed", "merge", "merging",
    "merged", "book", "booking", "booked", "order", "ordering", "ordered", "turn on", "turning on", "mute", "muting", "muted",
    "unmute", "change your", "changing your", "changed your", "set your", "setting your", "adjust", "adjusting", "adjusted",
];

/// Sentence openers that are never a claim even when an action word follows.
const NOT_A_CLAIM: &[&str] = &[
    "i can't", "i cannot", "i couldn't", "i could not", "i'm not able", "i am not able", "i'm unable", "i am unable", "i won't",
    "i will not", "i'm not", "i am not", "i haven't", "i have not", "i don't", "i do not",
];

/// Coding agents whose state the chat model cannot see.
const AGENTS: &[&str] =
    &["claude", "codex", "cursor", "antigravity", "copilot", "aider", "opencode", "windsurf", "devin", "kiro", "the agent", "your agent"];
const AGENT_STATES: &[&str] =
    &["done", "finished", "complete", "completed", "still running", "still working", "wrapped up", "is ready", "succeeded", "failed"];

fn norm(text: &str) -> String {
    text.to_lowercase().replace(['\u{2019}', '\u{2018}'], "'")
}

/// Sentences of `text`, lowercase, with the mark that ended each ('?' marks a question).
fn sentences(text: &str) -> Vec<(String, char)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in norm(text).chars() {
        if matches!(c, '.' | '!' | '?' | '\n') {
            let s = cur.trim().to_string();
            if !s.is_empty() {
                out.push((s, c));
            }
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    let s = cur.trim().to_string();
    if !s.is_empty() {
        out.push((s, '.'));
    }
    out
}

/// Words with leading politeness stripped: "got it, i'll ..." / "okay so shutting down ...".
fn without_lead_ins(s: &str) -> &str {
    let mut s = s.trim_start_matches(|c: char| !c.is_alphanumeric());
    loop {
        let before = s;
        for lead in ["got it", "okay", "ok", "sure", "alright", "all right", "right", "done", "yes", "yeah", "absolutely", "of course", "certainly", "sir", "so", "now", "and"] {
            if let Some(rest) = s.strip_prefix(lead) {
                if rest.is_empty() || rest.starts_with(|c: char| !c.is_alphanumeric()) {
                    s = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
                }
            }
        }
        if s == before {
            return s;
        }
    }
}

fn starts_with_word(s: &str, phrase: &str) -> bool {
    s.strip_prefix(phrase).map_or(false, |rest| rest.is_empty() || rest.starts_with(|c: char| !c.is_alphanumeric()))
}

fn starts_with_action(s: &str) -> bool {
    let s = s.trim_start();
    let s = s.strip_prefix("just ").or_else(|| s.strip_prefix("now ")).or_else(|| s.strip_prefix("already ")).unwrap_or(s);
    ACTIONS.iter().any(|a| starts_with_word(s, a))
}

/// Words that tie a bare "-ing" sentence to this computer and to now.
const HERE_AND_NOW: &[&str] = &[
    "now", "right away", "for you", "laptop", "computer", "pc", "screen", "system", "machine", "music", "song", "spotify",
    "youtube", "chrome", "brave", "whatsapp", "notepad", "the app", "the browser",
];

fn bare_progressive_claim(s: &str) -> bool {
    let first = s.split_whitespace().next().unwrap_or("");
    first.ends_with("ing")
        && starts_with_action(s)
        && s.split_whitespace().count() <= 10
        && HERE_AND_NOW.iter().any(|w| contains_word(s, w))
}

fn contains_word(s: &str, word: &str) -> bool {
    s.match_indices(word).any(|(i, _)| {
        let before_ok = s[..i].chars().last().map_or(true, |c| !c.is_alphanumeric());
        let after = &s[i + word.len()..];
        let after_ok = after.chars().next().map_or(true, |c| !c.is_alphanumeric() && c != '\'') || after.starts_with("'s");
        before_ok && after_ok
    })
}

/// Does this chat answer say NEXUS did, is doing or will do something on this computer, or report a coding agent's state?
pub fn claims_action(text: &str) -> bool {
    sentences(text).iter().any(|(s, end)| {
        if *end == '?' {
            return false; // "Want me to open it?" offers, it does not claim
        }
        let s = without_lead_ins(s);
        if NOT_A_CLAIM.iter().any(|n| starts_with_word(s, n)) {
            return false;
        }
        // "Shutting down the laptop now." / "Opening Spotify for you." A bare action word opening a sentence is only a claim
        // in the "-ing, about this computer, right now" shape: "Open source software ..." and "Playing chess every day ..."
        // are ordinary answers.
        if bare_progressive_claim(s) {
            return true;
        }
        // "I'll shut down ...", "I've sent ...", "Let me open ..." (longest opener first)
        let mut openers: Vec<&&str> = CLAIM_OPENERS.iter().collect();
        openers.sort_by_key(|o| std::cmp::Reverse(o.len()));
        if let Some(op) = openers.iter().find(|o| starts_with_word(s, o)) {
            if starts_with_action(&s[op.len()..]) {
                return true;
            }
        }
        // "Looks like Claude's all done."
        AGENTS.iter().any(|a| contains_word(s, a)) && AGENT_STATES.iter().any(|st| contains_word(s, st))
    })
}

/// The answer to speak: `reply` itself, or `HONEST_LINE` when it claims an action that never happened.
pub fn checked(transcript: &str, reply: &str) -> String {
    if claims_action(reply) {
        tracing::warn!(
            "[HONEST] chat answer claimed an action it cannot do; replaced (request {:?}, answer {:?})",
            crate::router::truncate_pub(transcript, 60),
            crate::router::truncate_pub(reply, 120),
        );
        HONEST_LINE.to_string()
    } else {
        reply.to_string()
    }
}

/// The same check for an answer that is spoken while the model is still writing it: every part goes through here first,
/// so a claim is stopped before it is heard.
#[derive(Debug, Default)]
pub struct StreamCheck {
    /// Everything the model has written up to now (a sentence can reach over several parts).
    so_far: String,
    /// "Got it." says nothing yet: it waits for what follows, or a false promise would still begin with a yes.
    waiting: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    Say(String),
    Wait,
    /// The answer claims an action: say `HONEST_LINE` and nothing more of it.
    Claim,
}

impl StreamCheck {
    pub fn hear(&mut self, part: String) -> Part {
        self.so_far.push_str(&part);
        self.so_far.push(' ');
        if claims_action(&self.so_far) {
            tracing::warn!("[HONEST] streamed answer claimed an action it cannot do; stopped ({:?})", crate::router::truncate_pub(&self.so_far, 120));
            return Part::Claim;
        }
        let part = match self.waiting.take() {
            Some(lead_in) => format!("{lead_in} {part}"),
            None => part,
        };
        if without_lead_ins(&norm(&part)).is_empty() {
            self.waiting = Some(part);
            return Part::Wait;
        }
        Part::Say(part)
    }

    /// The model has finished: what was still waiting is the whole rest of the answer.
    pub fn rest(&mut self) -> Option<String> {
        self.waiting.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is heard when the answer arrives in these parts, as the orchestrator uses `StreamCheck`.
    fn heard(parts: &[&str]) -> Vec<String> {
        let mut check = StreamCheck::default();
        let mut said = Vec::new();
        for p in parts {
            match check.hear(p.to_string()) {
                Part::Say(s) => said.push(s),
                Part::Wait => {}
                Part::Claim => {
                    said.push(HONEST_LINE.to_string());
                    return said;
                }
            }
        }
        said.extend(check.rest());
        said
    }

    #[test]
    fn a_claim_in_a_streamed_answer_is_never_heard() {
        assert_eq!(heard(&["Got it.", "Shutting down the laptop now.", "Good night."]), [HONEST_LINE], "not even the yes before it");
        assert_eq!(heard(&["Got it. I'll shut down the laptop as soon as the sync finishes."]), [HONEST_LINE]);
        assert_eq!(heard(&["Looks like Claude, which you started an hour ago,", "is all done."])[1], HONEST_LINE, "a sentence in two parts");
        assert_eq!(heard(&["Paris is the capital.", "I've sent it to Mom.", "Bye."]), ["Paris is the capital.", HONEST_LINE]);
    }

    #[test]
    fn an_honest_streamed_answer_is_heard_whole() {
        assert_eq!(heard(&["The capital of France is Paris.", "It lies on the Seine."]), ["The capital of France is Paris.", "It lies on the Seine."]);
        assert_eq!(heard(&["Sure, sir.", "A black hole forms when a star collapses."]), ["Sure, sir. A black hole forms when a star collapses."]);
        assert_eq!(heard(&["Of course, sir."]), ["Of course, sir."], "a yes alone is an answer too");
        assert_eq!(heard(&["That is right.", "Okay."]), ["That is right.", "Okay."]);
    }

    #[test]
    fn the_three_false_promises_from_the_live_log_are_caught() {
        for reply in [
            "Got it. I'll shut down the laptop as soon as the cloud sync finishes.",
            "Looks like Claude's all done. Want me to review the results or move on to the next step?",
            "Got it. Shutting down the laptop now.",
        ] {
            assert!(claims_action(reply), "{reply}");
            assert_eq!(checked("x", reply), HONEST_LINE);
        }
    }

    #[test]
    fn other_claimed_actions_are_caught() {
        for reply in [
            "Sure, opening Spotify for you.",
            "Okay, I've sent the message to Mom.",
            "I will remind you at 5 pm.",
            "Alright, I'll keep an eye on it and let you know when it's done.",
            "Done! I've set a reminder for tomorrow.",
            "Let me open that for you.",
            "Restarting your computer now, sir.",
            "I'm going to lock your screen.",
            "Codex has finished the task.",
            "I’ll go ahead and play some music.",
        ] {
            assert!(claims_action(reply), "{reply}");
        }
    }

    #[test]
    fn ordinary_answers_are_left_alone() {
        for reply in [
            "The capital of France is Paris.",
            "To shut down Windows, open the Start menu and choose Power, then Shut down.",
            "Sorry sir, I couldn't do that as heard, so nothing was done. Please say it again as a direct command.",
            "I can't shut down your laptop from here, sir.",
            "Do you want me to open it?",
            "I'm doing well, thanks for asking.",
            "I'm not sure, sir.",
            "I think Claude is a capable model for writing code.",
            "A black hole forms when a massive star collapses.",
            "Open source software is code anyone can read and change.",
            "I have no idea, sir.",
            "Playing chess every day can sharpen your memory.",
        ] {
            assert!(!claims_action(reply), "{reply}");
        }
        assert!(!claims_action(HONEST_LINE));
    }
}
