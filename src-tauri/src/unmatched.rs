//! What happens to a sentence no command grammar understood: which question NEXUS asks, or whether it says honestly
//! that it did not understand, or whether it is something to talk about (the chat model).
//!
//! A request must never end in a talk: "power off the laptop" once got an explanation of how to do it by hand, because
//! the last step was a model that can only talk. Pure; `orchestrator.rs` acts on the answer in this order.

use crate::power_cmd::{self, PowerKind};
use crate::watch_power::WatchPlan;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unmatched {
    /// "How do I shut down my laptop?": the steps card.
    HowTo,
    /// "Shut down the laptop in ten minutes": say that it cannot be timed.
    TimedPower,
    /// Probably a misheard shutdown, or the lid ("shut the laptop"): ask.
    AskPower(PowerKind),
    /// "That's it for today": ask.
    AskEndOfDay,
    /// A bare "shut down" / "restart": ask.
    AskBarePower(PowerKind),
    /// "When Claude finishes, sit down the laptop": ask before the plan is set.
    AskWatch(WatchPlan),
    /// "Ask Claude to fix the bug and then shut down the laptop" (`agent`): two requests, so say how to give them.
    TaskAndShutdown(String),
    /// "Do that for me" with no question open: ask what.
    AskWhat,
    /// A request, but none NEXUS knows: say so. Never explain how to do it by hand.
    NotUnderstood,
    /// A question or small talk.
    Talk,
}

pub(crate) fn classify(text: &str) -> Unmatched {
    if crate::howto::static_card(text).is_some() {
        return Unmatched::HowTo;
    }
    if let Some(agent) = crate::agent_request::with_a_shutdown(text) {
        return Unmatched::TaskAndShutdown(agent);
    }
    if power_cmd::is_timed(text) {
        return Unmatched::TimedPower;
    }
    if let Some(kind) = power_cmd::parse_unclear(text) {
        return Unmatched::AskPower(kind);
    }
    if power_cmd::parse_casual(text).is_some() {
        return Unmatched::AskEndOfDay;
    }
    if let Some(kind) = power_cmd::parse_weak(text) {
        return Unmatched::AskBarePower(kind);
    }
    if let Some(plan) = crate::watch_power::parse_guess(text) {
        return Unmatched::AskWatch(plan);
    }
    if is_do_that(text) {
        return Unmatched::AskWhat;
    }
    if is_request(text) {
        return Unmatched::NotUnderstood;
    }
    Unmatched::Talk
}

/// "Do that for me", "can you do it": a request without a content of its own. After a question NEXUS asked it is a yes
/// (`memcore::offer`); otherwise nobody knows what is meant, so it never starts anything by itself.
fn is_do_that(text: &str) -> bool {
    let words = crate::typing_request::core_words(text);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    matches!(words.as_slice(), ["do", "that" | "it" | "this"] | ["do", "that" | "it" | "this", "for", "me"])
}

/// What NEXUS says to a request it did not understand.
pub(crate) const NOT_UNDERSTOOD: &str = "I didn't catch that as a command, sir. Please say it again.";

/// What NEXUS says to a shutdown at a set time.
pub(crate) const NOT_TIMED: &str = "I can't do that at a set time, sir, so nothing is planned. I can do it now, or when an agent has finished.";

/// What NEXUS says to a task and a shutdown in one sentence.
pub(crate) fn two_requests_line(agent: &str) -> String {
    let name = crate::agent_hooks::Agent::from_name(agent).map_or(agent, |a| a.label());
    format!("Those are two requests, sir, so I haven't done either. Give {name} the task first, then say: shut down the laptop when {name} is done.")
}

/// Does this sentence order something done on this computer? Only openings a talk never has: "give me three ideas",
/// "write a poem", "turn this into French" and "make a joke" belong to the chat model.
pub(crate) fn is_request(text: &str) -> bool {
    if crate::device_grounding::looks_like_unparsed_command(text) {
        return true;
    }
    static ORDER: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(concat!(
            r"^(?:(?:power|turn|switch)\s+(?:on|off|of|up|down)\b",
            r"|(?:power|turn|switch|shut|put)\s+(?:the|my|this)\s+(?:laptop|computer|pc|system|machine|screen|wifi|bluetooth|volume)\b",
            r"|(?:connect|disconnect|mute|unmute|lock|unlock|reboot|minimi[sz]e|maximi[sz]e|scroll|uninstall|assign)\s+\S",
            r"|hook\s+up\b",
            // a task for a name nobody knows: "give clyde this task ..."
            r"|(?:give|hand|send|pass)\s+(?:\w+\s+(?:this|a|the)\s+(?:task|job)|(?:this|the)\s+(?:task|job)\s+to\s+\w+)\b",
            // "after bob has completed, shut down the laptop"
            r"|(?:after|when|once)\s.*\b(?:shut\s*down|shut\s+off|turn\s+off|power\s+off|switch\s+off|restart|reboot)\s+(?:the|my)\s+(?:laptop|computer|pc|system)\b)",
        ))
        .expect("order pattern")
    });
    if text.trim_end().ends_with('?') && !text.to_lowercase().contains(" you ") {
        return false; // "turn off the laptop or keep it on?"
    }
    let words = crate::typing_request::core_words(text).join(" ");
    let for_me = ["give me ", "hand me ", "send me ", "give us "].iter().any(|p| words.starts_with(p));
    !for_me && ORDER.is_match(&words)
}

/// The question asked for `AskWatch`.
pub(crate) fn watch_question(plan: &WatchPlan) -> String {
    let when = if plan.all || plan.agents.len() >= 2 { "have finished" } else { "has finished" };
    format!("Did you want me to shut down your laptop once {} {when}, sir?", crate::watch_power::subject(plan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_nobody_understood_is_never_explained() {
        for t in [
            "power up the laptop", "turn on the lights", "can you turn off the lights?", "connect the printer", "give clyde this task fix the login bug",
            "open the thing", "please mute the zoom call", "after bob has completed, shut down the laptop", "assign bob to the ticket",
        ] {
            assert_eq!(classify(t), Unmatched::NotUnderstood, "{t}");
        }
    }

    #[test]
    fn questions_and_talk_stay_talk() {
        for t in [
            "what is the capital of france", "give me three ideas", "give me a task for today", "write me a poem", "turn this sentence into french", "tell me a joke",
            "make a plan for my week", "why does claude finish so slowly", "after lunch i feel tired", "what does power off mean",
            "do you like music", "do that again tomorrow and see", "how do birds fly", "thanks", "i want to learn rust",
        ] {
            assert_eq!(classify(t), Unmatched::Talk, "{t}");
        }
    }

    #[test]
    fn a_task_and_a_shutdown_are_neither_run_nor_half_run() {
        for t in ["ask claude to fix the bug and shut down my laptop", "give claude this task, fix the login bug, and when it is done shut down the laptop"] {
            assert!(crate::intent_parser::parse_deterministic(t).is_none(), "{t}");
            assert_eq!(classify(t), Unmatched::TaskAndShutdown("claude".into()), "{t}");
        }
        // what NEXUS tells the owner to say really works
        let line = two_requests_line("claude");
        let advice = line.split("then say: ").nth(1).unwrap();
        assert!(crate::watch_power::parse(advice).is_some(), "{advice}");
    }

    #[test]
    fn a_shutdown_at_a_time_is_neither_an_app_nor_done_at_once() {
        for t in ["shut down the laptop in ten minutes", "Turn off my computer in half an hour.", "restart the pc at 11 pm", "shut down in 5 minutes", "power off the laptop later"] {
            assert!(crate::intent_parser::parse_deterministic(t).is_none(), "{t}: {:?}", crate::intent_parser::parse_deterministic(t).map(|r| r.intent));
            assert_eq!(classify(t), Unmatched::TimedPower, "{t}");
        }
        for t in ["remind me in ten minutes", "turn off the lights at ten", "what happens in ten minutes", "shut down the laptop"] {
            assert_ne!(classify(t), Unmatched::TimedPower, "{t}");
        }
        assert!(!crate::power_cmd::names_the_computer("pc manager") && !crate::power_cmd::names_the_computer("chrome"));
    }

    #[test]
    fn do_that_for_me_asks_and_never_starts_typing() {
        for t in ["do that for me", "do it for me", "can you do that for me please", "Do this for me.", "do it"] {
            assert_eq!(classify(t), Unmatched::AskWhat, "{t}");
            assert!(crate::intent_parser::parse_deterministic(t).is_none(), "{t}");
        }
        // while NEXUS waits for an answer the same words are a yes
        use crate::memcore::offer::{classify as answer, Reply};
        assert_eq!(answer("do that for me"), Reply::Yes);
        assert_eq!(answer("do it for me"), Reply::Yes);
    }

    #[test]
    fn the_question_names_the_agent_it_waits_for() {
        let plan = crate::watch_power::parse_guess("when claude finishes sit down the laptop").unwrap();
        assert!(watch_question(&plan).contains("Claude"), "{}", watch_question(&plan));
        assert_eq!(classify("when claude finishes sit down the laptop"), Unmatched::AskWatch(plan));
        for t in ["When everything is finished, shut down the laptop.", "shut down the laptop when they are done", "once they're both finished turn off my computer"] {
            assert!(crate::intent_parser::parse_deterministic(t).is_none(), "{t}");
            assert!(matches!(classify(t), Unmatched::AskWatch(p) if p.all && !p.track_only), "{t}: {:?}", classify(t));
        }
    }
}
