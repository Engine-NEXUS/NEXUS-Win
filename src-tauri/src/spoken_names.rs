//! How speech-to-text writes the names of coding agents, and "off" as "of": the ONE place that repairs them.
//!
//! Until 2026-12-23 every feature repaired names by itself: "ask cloth to fix it" reached Claude, "after cloth has
//! completed, shut down the laptop" went to the chat model. Giving a task (`agent_request`), watching
//! (`watch_power`) and connecting (`agent_hooks`) all use this module now.
//!
//! "Cloud", "cloth" and "plot" are ordinary words, so nothing here rewrites a whole sentence blindly: a sound-alike is
//! read as an agent only where the sentence has room for an agent's name. "Buy cloth" and "upload it to the cloud"
//! stay as they are. Pure.

/// Speech-to-text rarely writes "Claude" (live 2026-12-07: claw, clod, cloth, plod, law, lot). Instead of one entry
/// per mishearing this matches the SOUND: an optional c/g/k/p, then "l", an a/o vowel, and a d/t/th/w ending.
/// Returns how sure we are: Some(true) for a consonant cluster ("cl.."/"pl.."), Some(false) for a bare "l.." or "gl..".
fn sounds_like_claude(word: &str) -> Option<bool> {
    static SOUND: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"^[cgkp]?l(?:au|aw|ou|oa|a|o)(?:r?d|th|t|w|ud|wd|wed)?e?$").expect("claude sound pattern")
    });
    if !SOUND.is_match(word) {
        return None;
    }
    Some(matches!(word.as_bytes().first(), Some(b'c' | b'k' | b'p')))
}

/// What "Codex" is written as. A list, not a sound rule: "codes" and "code" are too common to be guessed.
const CODEX_SOUNDS: &[&str] = &[
    "codecs", "codec", "codeks", "codecks", "codex's", "kodex", "kodak", "kodaks", "kodak's", "codics", "cadets", "codax",
];

/// The agent a misheard `word` stands for, and whether the sound alone is enough (`false` = only with other evidence).
/// A correctly written name is not a mishearing: None.
pub(crate) fn heard_as_agent(word: &str) -> Option<(&'static str, bool)> {
    if word != "claude" {
        if let Some(sure) = sounds_like_claude(word) {
            return Some(("claude", sure));
        }
    }
    CODEX_SOUNDS.contains(&word).then_some(("codex", true))
}

/// Agent names that are written as two words or with a hyphen, as one word. `text` is lowercase.
pub(crate) fn join_names(text: &str) -> String {
    let mut t = format!(" {} ", text.replace("anti-gravity", "antigravity"));
    for (split, joined) in [
        (" anti gravity", " antigravity"),
        (" auntie gravity", " antigravity"),
        (" code x ", " codex "),
        (" co dex ", " codex "),
        (" kilo code ", " kilo "),
        (" github copilot ", " copilot "),
        (" devin cli ", " devin "),
        (" devin desktop ", " windsurf "),
    ] {
        t = t.replace(split, joined);
    }
    t.trim().to_string()
}

/// Words that follow an agent's name in a watch sentence: "after Claude has completed", "when Claude finishes".
const AGENT_FOLLOWERS: &[&str] = &[
    "has", "have", "is", "are", "was", "finishes", "finished", "completes", "completed", "agent", "code", "gets", "does",
    "stops", "stopped", "ends", "wraps", "done", "session", "task",
];
/// Words after which a watch sentence names what it waits for.
const BEFORE_FINISHING: &[&str] = &["after", "when", "once", "if", "until", "till", "whenever"];
const WATCHING: &[&str] = &["watch", "track", "monitor", "for", "over", "supervise", "babysit", "follow"];

/// The agent's name in a watch sentence ("after cloud has completed", "wait for codecs to finish"), as it is spelled.
/// `text` is lowercase, without punctuation. "The cloud sync finishes" and "up to the cloud" stay as they are.
pub(crate) fn in_watch_sentence(text: &str) -> String {
    let joined = join_names(text).replace(" open code ", " opencode ");
    let words: Vec<&str> = joined.split(' ').collect();
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied();
        let before = i.checked_sub(1).map(|p| out[p]);
        let finishing = next.is_some_and(|n| AGENT_FOLLOWERS.contains(&n));
        let after_an_agent = before == Some("and") && i >= 2 && crate::coder::is_agent_name(out[i - 2]);
        let agent = match *w {
            "cloud's" => Some("claude's"),
            // live log 2026-12-22 14:27: "after cloud has completed its work", also as "the cloud has completed"
            "cloud" if finishing => Some("claude"),
            w => heard_as_agent(w).filter(|(_, sure)| *sure).map(|(agent, _)| agent).filter(|_| {
                (finishing && (before.is_some_and(|b| BEFORE_FINISHING.contains(&b)) || after_an_agent))
                    || (before.is_some_and(|b| WATCHING.contains(&b))
                        && (finishing || next.is_none_or(|n| matches!(n, "to" | "and" | "until" | "till" | "then"))))
            }),
        };
        out.push(agent.unwrap_or(w));
    }
    out.join(" ")
}

/// Words before "power of the laptop" that make it a thing ("the power of the laptop"), not a command.
const NOUN_BEFORE: &[&str] = &[
    "the", "a", "an", "its", "this", "that", "full", "battery", "computing", "processing", "raw", "more", "less", "much", "what", "check",
];
const COMPUTERS: &[&str] = &["laptop", "computer", "pc", "system", "machine", "device", "notebook"];

/// "Power of the laptop", "turn of my laptop" and "turn the laptop of": speech-to-text wrote "of" for "off". Only with
/// the computer itself as the object. `text` is lowercase.
pub(crate) fn of_as_off(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |i: usize| words.get(i).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).unwrap_or("");
    let switches = |i: usize| {
        matches!(bare(i), "power" | "turn" | "switch" | "shut") && !(i > 0 && NOUN_BEFORE.contains(&bare(i - 1)))
    };
    let determiner = |i: usize| matches!(bare(i), "the" | "my" | "this" | "your");
    // the computer named from word `i` on, and the word after it
    let computer_from = |i: usize| {
        let at = if determiner(i) { i + 1 } else { i };
        COMPUTERS.contains(&bare(at)).then_some(at + 1)
    };
    let mut out: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    for i in 0..words.len() {
        if !switches(i) {
            continue;
        }
        if bare(i + 1) == "of" && computer_from(i + 2).is_some() {
            out[i + 1] = "off".to_string();
        } else if let Some(end) = computer_from(i + 1).filter(|&end| bare(end) == "of" && end + 1 == words.len()) {
            out[end] = words[end].replacen("of", "off", 1);
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_alike_is_an_agent_only_where_a_watch_sentence_has_room_for_one() {
        for (said, heard) in [
            ("after cloud has completed its work", "after claude has completed its work"),
            ("after cloth has completed shut down the laptop", "after claude has completed shut down the laptop"),
            ("when plot is finished shut down the laptop", "when claude is finished shut down the laptop"),
            ("after codecs has completed shut down", "after codex has completed shut down"),
            ("wait for cloth to finish and then shut down", "wait for claude to finish and then shut down"),
            ("track codecs and shut down the laptop", "track codex and shut down the laptop"),
            ("shut down the laptop after cloth completes", "shut down the laptop after claude completes"),
            ("when claude and codecs are done shut down", "when claude and codex are done shut down"),
            ("when anti gravity is done", "when antigravity is done"),
            ("when code x is done", "when codex is done"),
            ("when open code is done", "when opencode is done"),
        ] {
            assert_eq!(in_watch_sentence(said), heard);
        }
        for same in [
            "back up to the cloud when claude finishes", "shut down my laptop when the cloud sync finishes", "buy cloth",
            "upload it to the cloud and tell me when it is done", "after the plot twist is done shut down my laptop",
            "wait for a lot of files to finish", "after lord of the rings is done shut down my laptop",
        ] {
            assert_eq!(in_watch_sentence(same), same);
        }
    }

    #[test]
    fn everyday_words_and_names_are_no_agent() {
        for word in ["john", "codex", "lisa", "alex", "claude", "code", "codes", "cursor", "closed", "clock"] {
            assert!(heard_as_agent(word).is_none(), "{word}");
        }
        assert_eq!(heard_as_agent("cloth"), Some(("claude", true)));
        assert_eq!(heard_as_agent("law"), Some(("claude", false)));
        assert_eq!(heard_as_agent("codecs"), Some(("codex", true)));
    }

    #[test]
    fn of_is_read_as_off_only_for_the_computer() {
        for (said, heard) in [
            ("power of the laptop", "power off the laptop"),
            ("turn of my laptop.", "turn off my laptop."),
            ("please switch of the pc now", "please switch off the pc now"),
            ("turn the laptop of", "turn the laptop off"),
            ("when claude is done power of the laptop", "when claude is done power off the laptop"),
        ] {
            assert_eq!(of_as_off(said), heard);
        }
        for same in [
            "what is the power of the laptop", "check the power of the laptop", "the turn of the century", "turn of the page",
            "power of attorney", "turn the laptop of my brother on",
        ] {
            assert_eq!(of_as_off(same), same);
        }
    }
}
