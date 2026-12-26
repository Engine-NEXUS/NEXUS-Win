//! "Type for me", however it was said or heard: the one place that decides whether a sentence asks for voice typing.
//!
//! Every such request starts Ghostwriter (`typing.rs`). Before this module only fourteen exact phrases did; the rest
//! went to the chat model, which can only talk and answered "I cannot type for you" (owner's log 2026-12-20: "Pipe for
//! me." and "Typed for me.", both "type for me" misheard).
//!
//! Only the WHOLE sentence counts. "Type hello" has words of its own to type and is not decided here, and neither is a
//! sentence that merely mentions typing.

use crate::sound_match::{phoneme_distance, phrase_phones};

/// Words left once the politeness around a request is gone: "Could you please type for me, sir?" -> type for me.
pub(crate) fn core_words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase().replace('\u{2019}', "'");
    let all: Vec<String> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let mut words: &[String] = &all;
    loop {
        let w: Vec<&str> = words.iter().map(String::as_str).collect();
        let front = match w.as_slice() {
            ["can" | "could" | "will" | "would", "you", _, ..] => 2,
            ["i", "want" | "need", "you", "to", _, ..] => 4,
            ["i'd", "like", "you", "to", _, ..] => 4,
            ["i", "want" | "need", "to", _, ..] => 3,
            ["help", "me", "to", _, ..] => 3,
            ["help", "me", _, ..] => 2,
            ["let", "me", _, ..] => 2,
            ["please" | "hey" | "okay" | "ok" | "just" | "now" | "so" | "and" | "nexus" | "let's", _, ..] => 1,
            _ => 0,
        };
        let back = match w.as_slice() {
            [_, .., "right", "now"] => 2,
            [_, .., "please" | "now" | "sir" | "thanks" | "nexus"] => 1,
            _ => 0,
        };
        if front == 0 && back == 0 {
            return words.to_vec();
        }
        words = &words[front..];
        words = &words[..words.len().saturating_sub(back)];
    }
}

/// The text of a "type ..." request: "type for me dear John" types "dear John". "Type for me and my brother" keeps its words.
pub(crate) fn text_to_type(after_type: &str) -> &str {
    static FOR_ME: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)^for me(?:\s*[,:]\s*|\s+please\b[\s,:]*|\s+)").expect("for me")
    });
    let text = after_type.trim();
    let rest = FOR_ME.find(text).map_or(text, |m| &text[m.end()..]);
    let joined = rest.len() < text.len() && rest.split_whitespace().next().is_none_or(|w| matches!(w.to_lowercase().as_str(), "and" | "or" | "is" | "it's" | "this" | "to"));
    if joined { text } else { rest }
}

/// Things that stand for "what I am about to say".
const PLACEHOLDERS: &[&str] = &[
    "it", "this", "that", "something", "some text", "a text", "text", "a message", "a few words", "here", "in here",
    "this down", "it down", "something down", "something here", "something in here", "this here", "it here",
];

/// What the user is about to say, said in full: "whatever I say", "everything I'm saying".
fn is_what_i_say(object: &str) -> bool {
    let w: Vec<&str> = object.split_whitespace().collect();
    let rest = match w.as_slice() {
        ["what" | "whatever" | "everything" | "anything" | "as", rest @ ..] => rest,
        ["all", "that", rest @ ..] => rest,
        _ => return false,
    };
    matches!(
        rest,
        ["i", "say" | "speak" | "dictate" | "said"]
            | ["i'm", "saying" | "speaking" | "dictating"]
            | ["i", "am", "saying" | "speaking" | "dictating"]
            | ["i", "tell", "you"]
            | ["that", "i", "say" | "speak"]
    )
}

/// Names of the mode itself.
const MODES: &[&str] = &[
    "typing", "typing mode", "voice typing", "voice typing mode", "dictation", "dictation mode", "voice dictation",
    "dictating", "ghostwriter", "ghostwriter mode", "ghost writer", "ghost writer mode", "ghostwriting", "ghost writing",
    "the typing", "hands free typing",
];

/// Openers that turn a mode on.
const ON: &[&str] = &[
    "start", "begin", "open", "enable", "activate", "launch", "turn on", "switch on", "go", "enter", "use", "initialize",
    "initialise", "start the", "open the", "enable the", "activate the", "turn on the", "switch on the", "use the", "start up",
];

fn strip_for_me(phrase: &str) -> Option<&str> {
    phrase.strip_suffix(" for me")
}

/// Is this whole sentence a request to type what comes next? Pure.
pub(crate) fn is_typing_request(text: &str) -> bool {
    let words = core_words(text);
    if words.is_empty() || words.len() > 11 {
        return false;
    }
    let phrase = words.join(" ");
    said_plainly(&phrase) || words.len() <= 8 && (heard_as_type_for_me(&words) || heard_as_ghostwriter(&words))
}

fn said_plainly(phrase: &str) -> bool {
    let for_me = strip_for_me(phrase);
    let body = for_me.unwrap_or(phrase);
    if MODES.contains(&body) {
        // "typing" alone is a word, not an order; "typing for me", "voice typing" and the names are
        return body != "typing" || for_me.is_some();
    }
    if let Some(mode) = body.strip_suffix(" on") {
        if MODES.contains(&mode) {
            return true;
        }
    }
    let after_on = ON.iter().filter_map(|on| body.strip_prefix(on)?.strip_prefix(' ')).any(|m| MODES.contains(&m));
    if after_on || body == "start writing" || body == "begin writing" {
        return true;
    }
    // "do the typing for me", "take dictation"
    if matches!(body, "do the typing" | "do my typing" | "do the typing part") && for_me.is_some() {
        return true;
    }
    if matches!(
        body,
        "be my typist" | "i'll speak and you type" | "i will speak and you type" | "i'll talk and you type" | "you type while i talk"
            | "you type while i speak" | "take a note of what i say" | "take a note of what i say and type it" | "take notes of what i say"
    ) {
        return true;
    }
    if matches!(body, "take dictation" | "take a dictation" | "take a letter" | "type line by line" | "type as i speak") {
        return true;
    }
    let mut parts = body.splitn(2, ' ');
    let mut verb = parts.next().unwrap_or("");
    let mut object = parts.next().unwrap_or("");
    if matches!(verb, "start" | "begin" | "keep") {
        let mut again = object.splitn(2, ' ');
        verb = match again.next().unwrap_or("") {
            "typing" => "type",
            "writing" => "write",
            "dictating" => "dictate",
            _ => return false,
        };
        object = again.next().unwrap_or("");
    }
    match verb {
        "type" | "dictate" => object.is_empty() || PLACEHOLDERS.contains(&object) || is_what_i_say(object),
        // "write something" may ask for an idea: writing counts only as "for me", "this down" or "what I say"
        "write" | "note" => {
            is_what_i_say(object.strip_prefix("down ").unwrap_or(object))
                || matches!(object, "this down" | "it down")
                || for_me.is_some() && (object.is_empty() || matches!(object, "it" | "this" | "that"))
        }
        _ => false,
    }
}

/// Real one-word requests that happen to sound close to "type": never taken for it.
const REAL_VERBS: &[&str] = &[
    "play", "pay", "try", "buy", "stop", "tap", "tell", "time", "tie", "find", "sign", "dial", "drive", "ride", "fight",
    "hide", "cry", "fly", "fry", "dry", "top", "tidy", "wait", "write", "keep", "copy", "deep", "skype",
];

/// "Pipe for me", "typed for me", "tight for me": one word and "for me", and the word sounds like "type".
fn heard_as_type_for_me(words: &[String]) -> bool {
    let word = match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [w, "for" | "four" | "from", "me"] => w.to_string(),
        [w, "forme" | "formy" | "forming"] => w.to_string(),
        ["the", w, "for", "me"] => w.to_string(),
        _ => return false,
    };
    if REAL_VERBS.contains(&word.as_str()) {
        return false;
    }
    let heard = phrase_phones(&word);
    ["type", "typed", "types"].iter().any(|t| phoneme_distance(&heard, &phrase_phones(t)) <= TYPE_LIMIT)
}

/// One sound swapped for another ("pipe", "tight"), never two.
const TYPE_LIMIT: f32 = 1.0;
/// "ghost rider" drops nothing but a spelling, "host writer" one sound, "goes writer" two close ones.
const WRITER_LIMIT: f32 = 1.5;

/// "Ghost rider", "open host writer": the name of the writer by its sound, with at most an opener around it.
fn heard_as_ghostwriter(words: &[String]) -> bool {
    let phrase = words.join(" ");
    let mut name = strip_for_me(&phrase).unwrap_or(&phrase);
    if let Some(n) = ON.iter().filter_map(|on| name.strip_prefix(on)?.strip_prefix(' ')).min_by_key(|n| n.len()) {
        name = n;
    }
    for tail in [" mode", " on"] {
        name = name.strip_suffix(tail).unwrap_or(name);
    }
    let heard = phrase_phones(name);
    phoneme_distance(&heard, &phrase_phones("ghost writer")) <= WRITER_LIMIT
}

/// The last look before a sentence nothing understood goes to the chat model, which cannot type: does it ask NEXUS
/// to type, in words no rule knows? "Can you do some typing for me in this box" does; a question about typing, or a
/// plan for later, does not. Pure.
pub(crate) fn looks_like_typing_request(text: &str) -> bool {
    let lower = text.to_lowercase();
    let all: Vec<&str> = lower.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).collect();
    if all.len() > 12 {
        return false;
    }
    let has = |list: &[&str]| all.iter().any(|w| list.contains(w));
    let asks = lower.contains("for me") || lower.contains("you to type") || lower.contains("help me type")
        || lower.contains("help me with typing") || lower.contains("help me with the typing");
    asks && (has(&["typing", "dictation", "dictate", "ghostwriter", "ghostwrite"]) || lower.contains("ghost writer")
            || has(&["type"]) && !has(&["a", "the", "that", "what", "which", "kind"]))
        && !matches!(all[0], "is" | "are" | "does" | "do" | "has" | "should")
        && !has(&[
            "what", "which", "why", "how", "who", "when", "where", "later", "tomorrow", "tonight", "yesterday", "was", "were",
            "did", "didn't", "don't", "not", "never", "stop", "test", "speed", "email", "poem", "essay", "code",
        ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn for_me_is_part_of_the_request_and_not_of_the_text() {
        for (after, typed) in [
            ("for me dear john thank you", "dear john thank you"), ("for me: Dear John, thank you", "Dear John, thank you"),
            ("for me please, hello", "hello"), (" hello there ", "hello there"), ("for me and my brother", "for me and my brother"),
            ("for me this is hard", "for me this is hard"), ("for men only", "for men only"), ("for me", "for me"),
        ] {
            assert_eq!(text_to_type(after), typed);
        }
        assert_eq!(crate::agent_request::as_written("Type for me: Dear John, thank you.", "dear john, thank you").as_deref(), Some("Dear John, thank you"));
    }

    #[test]
    fn every_ordinary_way_of_asking_is_a_typing_request() {
        for s in [
            "type for me", "Type for me.", "Can you type for me, please?", "could you type this for me", "type it for me",
            "type something for me", "type something", "type", "start typing", "start typing for me", "begin typing",
            "help me type", "help me type this", "I want to type", "i need you to type for me", "i'd like you to type something",
            "type whatever i say", "type what i'm saying", "type everything i say", "type everything I tell you",
            "write for me", "write this for me", "write this down", "write down what i say", "write what i say", "dictate",
            "dictate for me", "let me dictate", "I want to dictate", "take dictation", "take a dictation for me",
            "start dictation", "start dictating", "dictation mode", "turn on dictation", "enable voice typing", "voice typing",
            "open the ghostwriter", "ghostwriter", "ghostwriter please", "turn on ghost writer", "activate ghostwriter mode",
            "ghostwriter on", "start the ghost writer now", "do the typing for me", "typing for me", "okay nexus type for me",
            "type line by line", "start writing", "type in here", "type here please", "type a message",
        ] {
            assert!(is_typing_request(s), "{s:?}");
        }
    }

    /// The two from the owner's log, and the rest of their kind.
    #[test]
    fn a_misheard_type_for_me_is_still_a_typing_request() {
        for s in [
            "Pipe for me.", "Typed for me.", "tight for me", "types for me", "typed from me", "wipe for me", "pipe four me",
            "can you pipe for me", "hype for me", "tape for me",
        ] {
            assert!(is_typing_request(s), "{s:?}");
        }
        for s in [
            "ghost rider", "open ghost rider", "ghost writer", "host writer", "start host writer", "goes writer", "ghost righter",
            "open the ghost rider for me", "ghost rider mode",
        ] {
            assert!(is_typing_request(s), "{s:?}");
        }
    }

    #[test]
    fn ordinary_sentences_never_start_typing() {
        let mut taken = Vec::new();
        for s in [
            "play for me", "pay for me", "try for me", "time for me", "stop for me", "buy for me", "find for me", "wait for me",
            "open for me", "sing for me", "search for me", "good for me", "copy for me", "tap for me", "works for me",
            "can you type for me later today", "ghostwriter is a strange word", "what type is it", "what type of phone is this",
            "type hello", "type good morning sir", "type something about the meeting tomorrow", "write a poem for me",
            "talk for me", "take for me", "text for me", "turn for me", "skip for me", "save for me", "send for me",
            "read for me", "ping for me", "pick for me", "pause for me", "print for me", "fix for me", "light for me",
            "like for me", "life for me", "bike for me", "knife for me", "five for me", "bye for me", "right for me",
            "nice for me", "fine for me", "wake for me", "top for me",
            "write an email for me", "write something", "typing", "stop typing", "stop dictation", "ghost mode", "ghost",
            "open ghost mode", "host mode", "coast guard", "screen writer", "the writer", "open writer", "open word",
            "how fast do i type", "note that down for tomorrow", "write code for me", "start", "", "for me", "go home",
        ] {
            if is_typing_request(s) {
                taken.push(s);
            }
        }
        assert!(taken.is_empty(), "{taken:?}");
    }

    #[test]
    fn the_last_look_catches_requests_no_rule_knows_and_leaves_questions_alone() {
        for s in [
            "can you do some typing for me in this box", "please do a bit of dictation for me", "i would love you to type for me",
            "could you maybe type for me over here",
        ] {
            assert!(looks_like_typing_request(s), "{s:?}");
        }
        for s in [
            "what type of food is good for me", "which type is best for me", "can you type for me later today",
            "why can't you type for me", "why didn't you type for me", "find a typing test for me", "what is dictation",
            "is this type good for me", "don't type for me", "write an email for me", "how do i learn typing",
        ] {
            assert!(!looks_like_typing_request(s), "{s:?}");
        }
    }
}
