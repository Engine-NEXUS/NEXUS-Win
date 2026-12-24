//! "Give Claude this task: fix the login bug" and the many other ways to hand work to a coding agent.
//!
//! Until 2026-12-23 only "ask", "tell" and "run with" worked; give, assign, have, get, let, make, send, use and "open
//! Claude and fix ..." went to the chat model or looked for an app called "claude and fix the login bug".
//!
//! An agent has to be named, and what follows has to be work. "Give me a minute", "tell Priya to call" and "let me
//! think" name no agent; "make the cursor bigger" and "open Claude on the left" are no work. Pure.

use crate::spoken_names::{heard_as_agent, join_names};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// As `coder::is_agent_name` spells it, or "unsure" when only the sound of an unclear word suggests one.
    pub agent: String,
    /// Empty: the agent was named but not what it should do.
    pub task: String,
}

fn request(agent: &str, task: impl Into<String>) -> Option<Request> {
    Some(Request { agent: agent.to_string(), task: task.into() })
}

/// First words of a task that say "work" by themselves.
const WORK: &[&str] = &[
    "fix", "write", "update", "refactor", "implement", "build", "create", "add", "review", "debug", "test", "explain", "document",
    "improve", "optimize", "optimise", "migrate", "rewrite", "generate", "analyse", "analyze", "investigate", "deploy", "solve",
    "design", "develop", "code", "plan", "research", "summarise", "summarize", "upgrade", "resolve", "translate", "redesign",
    "fixing", "writing", "updating", "building", "creating", "adding", "reviewing", "testing",
];
/// First words that are work only when the rest is about code: "let Claude run", "make Claude do it".
const MAYBE_WORK: &[&str] = &[
    "run", "check", "make", "do", "work", "look", "read", "finish", "complete", "change", "find", "delete", "move", "remove", "rename",
    "convert", "merge", "commit", "push", "clean", "list", "handle", "continue", "go", "set", "install", "start", "take", "replace",
    "use", "open", "working",
];

/// Words that make a sentence plainly about code.
pub(crate) fn about_code(task: &str) -> bool {
    static CODE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"\b(?:files?|project|code|repo|repository|folder|bugs?|tests?|readme)\b").expect("code words")
    });
    CODE.is_match(task)
}

/// The wider list, used only once an agent has been named correctly.
fn about_building(task: &str) -> bool {
    static BUILDING: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(
            r"\b(?:login|api|website|function|class|module|component|button|database|frontend|backend|server|scripts?|docs|documentation|errors?|build|branch|features?|issues?|pr|pull request|ticket|layout|css|page|app|ui|dependencies|types?|header|footer|navbar|sidebar|menu|form|styles?|styling)\b",
        )
        .expect("building words")
    });
    about_code(task) || BUILDING.is_match(task)
}

/// "Look into the memory leak", "take care of the login page": work, however the thing is called.
fn takes_on(task: &str) -> bool {
    ["look into ", "take care of ", "take a look at ", "deal with "].iter().any(|p| task.starts_with(p))
}

/// "Work on this", "take care of it": a task the user points at instead of saying it.
fn is_pointing(task: &str) -> bool {
    static POINTS: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"^(?:work on|do|handle|finish|fix|take care of|take a look at|look at|look into|deal with|take over) (?:this|it|that|these)(?: one| task| for me)?$")
            .expect("pointing at a task")
    });
    POINTS.is_match(task)
}

fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !(c.is_alphanumeric() || c == '\''))
}

/// The words from `i` on, without the punctuation around them.
fn rest_of(words: &[&str], i: usize) -> String {
    words.get(i..).unwrap_or(&[]).join(" ").trim_matches(|c: char| matches!(c, ' ' | ',' | '.' | ':' | ';' | '!' | '?' | '-')).to_string()
}

/// The agent named at `i`.
struct Named {
    agent: &'static str,
    /// Written correctly; otherwise it only sounds like one and the sentence has to be clearly about code.
    exact: bool,
    /// The sound alone is enough ("cloth"); "law" and "lot" are not.
    sure: bool,
    with_article: bool,
    word: String,
    /// The name was followed by a comma or colon.
    pause: bool,
    next: usize,
}

fn agent_at(words: &[&str], i: usize) -> Option<Named> {
    let with_article = bare(words.get(i)?) == "the";
    let at = if with_article { i + 1 } else { i };
    let written = *words.get(at)?;
    let mut next = at + 1;
    let (agent, exact, sure) = if bare(written) == "open" && words.get(at + 1).is_some_and(|w| bare(w) == "code") {
        next += 1;
        ("opencode", true, true)
    } else if let Some(row) = crate::coder::registry::named(bare(written)) {
        (row.name, true, true)
    } else {
        let (agent, sure) = heard_as_agent(bare(written))?;
        (agent, false, sure)
    };
    if matches!(agent, "claude" | "codex" | "gemini") && words.get(next).is_some_and(|w| matches!(bare(w), "code" | "cli" | "agent")) {
        next += 1;
    }
    let pause = words[next - 1].ends_with([',', ':', ';', '.']);
    Some(Named { agent, exact, sure, with_article, word: bare(written).to_string(), pause, next })
}

impl Named {
    /// Is `task` work for this agent, without a word like "task" in the sentence?
    fn takes(&self, task: &str) -> bool {
        let mut words = task.split_whitespace().map(bare);
        let first = words.next().unwrap_or("");
        if words.next().is_none() {
            return false;
        }
        let strong = WORK.contains(&first) || (self.exact && takes_on(task));
        if !strong && !MAYBE_WORK.contains(&first) {
            return false;
        }
        if !self.exact {
            // "use the cloud to store files", "make cloth ...": the everyday word unless everything else says code
            return self.sure && !self.with_article && strong && about_code(task);
        }
        // the mouse cursor, and names that are also a website or an ordinary name
        let ambiguous = matches!(self.agent, "cursor" | "gemini" | "hermes" | "trae");
        if strong && !ambiguous { true } else { about_building(task) }
    }

    /// With the word "task" in the sentence: a sound-alike is enough.
    fn is_given_a_task(&self, task: &str) -> bool {
        self.exact || self.sure || about_code(task)
    }
}

/// "This task", "a small job", "the following prompt" at `i`: the index after it. "Cloud" stays cloud without one.
fn task_noun(words: &[&str], mut i: usize) -> Option<usize> {
    const BEFORE: &[&str] = &[
        "this", "a", "an", "the", "my", "that", "another", "new", "next", "following", "one", "more", "small", "quick", "these", "some",
        "coding",
    ];
    const NOUNS: &[&str] = &["task", "tasks", "job", "work", "prompt", "instruction", "instructions", "assignment", "todo"];
    let start = i;
    while words.get(i).is_some_and(|w| BEFORE.contains(&bare(w))) {
        i += 1;
    }
    (i - start <= 3 && words.get(i).is_some_and(|w| NOUNS.contains(&bare(w)))).then_some(i + 1)
}

/// Drop the words that tie the task to what came before: "to", "of", "and tell it to".
fn unlinked(words: &[&str], mut i: usize) -> String {
    let word = |i: usize| words.get(i).map_or("", |w| bare(w));
    if matches!(word(i), "and" | "then") {
        i += 1;
        if matches!(word(i), "tell" | "ask" | "have" | "make" | "let" | "get") && matches!(word(i + 1), "it" | "him" | "her" | "them") {
            i += 2;
        }
    }
    if matches!(word(i), "to" | "of" | "which" | "that") && words.len() > i + 1 {
        i += 1;
        if word(i) == "is" {
            i += 1;
        }
        if word(i) == "to" {
            i += 1;
        }
    }
    rest_of(words, i)
}

fn work_on(thing: &str) -> String {
    format!("work on {thing}")
}

fn starts_with_a_thing(words: &[&str], i: usize) -> bool {
    words.get(i).is_some_and(|w| matches!(bare(w), "the" | "this" | "that" | "my" | "our" | "these" | "those"))
}

/// "Give Claude this task ...", "give this task to Claude ...", "assign the login bug to Codex".
fn given(words: &[&str], verb: &str) -> Option<Request> {
    if let Some(a) = agent_at(words, 1) {
        if let Some(after) = task_noun(words, a.next) {
            let task = unlinked(words, after);
            return a.is_given_a_task(&task).then(|| request(a.agent, task)).flatten();
        }
        let this = words.get(a.next).is_some_and(|w| bare(w) == "this");
        let task = unlinked(words, if this { a.next + 1 } else { a.next });
        if a.takes(&task) && (this || verb == "assign") {
            return request(a.agent, task);
        }
        // "assign Claude to the header bug"
        if a.exact && verb == "assign" && starts_with_a_thing(words, a.next + 1) && about_building(&task) {
            return request(a.agent, work_on(&task));
        }
        let thing = rest_of(words, a.next);
        if a.exact && verb != "send" && starts_with_a_thing(words, a.next) && about_building(&thing) {
            return request(a.agent, work_on(&thing));
        }
        return None;
    }
    // "... to <agent>"
    let to = words.iter().position(|w| bare(w) == "to")?;
    let a = agent_at(words, to + 1)?;
    let task = unlinked(words, a.next);
    // "hand this over to Claude", "pass this task on to Codex", "hand over the login bug to Claude"
    let aside = |i: usize| matches!(bare(words[i]), "over" | "on" | "off" | "along");
    let (from, to) = (if aside(1) && to > 2 { 2 } else { 1 }, if to > 2 && aside(to - 1) { to - 1 } else { to });
    if task_noun(words, from) == Some(to) {
        return a.is_given_a_task(&task).then(|| request(a.agent, task)).flatten();
    }
    if a.word == "cloud" || (!a.exact && (!a.sure || a.with_article)) {
        return None; // "send this to the cloud"
    }
    let thing = rest_of(&words[..to], from);
    if matches!(thing.as_str(), "this" | "it" | "that") {
        if a.takes(&task) {
            return request(a.agent, task);
        }
        return (a.exact && task.is_empty()).then(|| request(a.agent, "")).flatten();
    }
    (a.exact && task.is_empty() && verb != "send" && verb != "pass" && about_building(&thing))
        .then(|| request(a.agent, work_on(&thing)))
        .flatten()
}

/// "Have / let / make / get / use Claude (to) fix ...", "I want Codex to write ...".
fn made_to(words: &[&str], from: usize) -> Option<Request> {
    let a = agent_at(words, from)?;
    let to = words.get(a.next).is_some_and(|w| bare(w) == "to");
    let task = rest_of(words, if to { a.next + 1 } else { a.next });
    if a.exact && is_pointing(&task) {
        return request(a.agent, "");
    }
    a.takes(&task).then(|| request(a.agent, task)).flatten()
}

/// "Claude, fix the login bug", "Claude should fix the sidebar", "Claude fix the login bug". Without a pause or a "should"
/// a thing has to follow the verb, or "Claude code review is great" would be an order.
fn addressed(words: &[&str]) -> Option<Request> {
    let a = agent_at(words, 0).filter(|a| a.exact && !a.with_article && !matches!(a.agent, "cursor" | "gemini" | "hermes" | "trae"))?;
    let word = |i: usize| words.get(i).map_or("", |w| bare(w));
    let polite = match (word(a.next), word(a.next + 1)) {
        ("should" | "must" | "please", _) => 1,
        ("needs" | "has", "to") | ("can" | "could" | "would" | "will", "you") => 2,
        _ => 0,
    };
    let from = a.next + polite;
    let task = rest_of(words, from);
    if !WORK.contains(&word(from)) && !takes_on(&task) || word(from).ends_with("ing") {
        return None;
    }
    let told = a.pause || polite > 0 || starts_with_a_thing(words, from + 1) || matches!(word(from + 1), "a" | "an" | "all");
    if told && is_pointing(&task) {
        return request(a.agent, "");
    }
    (told && a.takes(&task)).then(|| request(a.agent, task)).flatten()
}

/// "Start Codex on the login bug", "put Claude to work on the tests". "Open Claude on the left" is about a window.
fn put_on(words: &[&str]) -> Option<Request> {
    let a = agent_at(words, 1).filter(|a| a.exact)?;
    let mut i = a.next;
    if words.get(i).is_some_and(|w| bare(w) == "to") {
        i += 1;
    }
    if words.get(i).is_some_and(|w| matches!(bare(w), "work" | "working")) {
        i += 1;
    }
    let thing = rest_of(words, i + 1);
    let a_place = thing.split_whitespace().any(|w| {
        matches!(bare(w), "left" | "right" | "screen" | "monitor" | "desktop" | "browser" | "startup" | "boot" | "web" | "website" | "laptop")
    });
    (words.get(i).is_some_and(|w| bare(w) == "on") && !a_place && about_building(&thing)).then(|| request(a.agent, work_on(&thing))).flatten()
}

/// "Open Claude and fix ...", "open Claude and tell it to ...", "start Codex and give it this task ...".
fn opened(words: &[&str]) -> Option<Request> {
    let a = agent_at(words, 1)?;
    let word = |i: usize| words.get(i).map_or("", |w| bare(w));
    let mut i = a.next;
    let mut joined = a.pause;
    while matches!(word(i), "and" | "then" | "to") {
        joined = true;
        i += 1;
    }
    if !joined {
        return None;
    }
    let to_it = matches!(word(i + 1), "it" | "him" | "her" | "them") || agent_at(words, i + 1).is_some_and(|b| b.agent == a.agent);
    if matches!(word(i), "tell" | "ask" | "have" | "make" | "get" | "let") && to_it && (a.exact || (a.sure && !a.with_article)) {
        let task = unlinked(words, agent_at(words, i + 1).map_or(i + 2, |b| b.next));
        return (!task.is_empty()).then(|| request(a.agent, task)).flatten();
    }
    if matches!(word(i), "give" | "hand") && to_it && (a.exact || a.sure) {
        let task = unlinked(words, task_noun(words, agent_at(words, i + 1).map_or(i + 2, |b| b.next))?);
        return request(a.agent, task);
    }
    let task = rest_of(words, i);
    a.takes(&task).then(|| request(a.agent, task)).flatten()
}

/// "Ask / tell / run with X (to) ...": the oldest wording. Anything may follow an agent's correct name.
fn asked(words: &[&str], verb: &str, from: usize) -> Option<Request> {
    let Some(a) = agent_at(words, from) else {
        // "ask SOMEWORD to <something about code>" where the word is no agent we know: probably a mishearing, so NEXUS
        // asks instead of letting the chat model answer.
        let at = if words.get(from).is_some_and(|w| bare(w) == "the") { from + 1 } else { from };
        let word = bare(words.get(at)?);
        let a_person = matches!(word, "him" | "her" | "them" | "me" | "us" | "it" | "you");
        let task = asked_task(words, at + 1);
        return (verb == "ask" && !a_person && word.chars().all(|c| c.is_ascii_alphabetic()) && about_code(&task))
            .then(|| request("unsure", task))
            .flatten();
    };
    let task = asked_task(words, a.next);
    if a.exact || a.sure || about_code(&task) {
        return request(a.agent, task);
    }
    None
}

fn asked_task(words: &[&str], i: usize) -> String {
    let linked = words.get(i).is_some_and(|w| matches!(bare(w), "to" | "of"));
    rest_of(words, if linked { i + 1 } else { i })
}

/// Words people put in front ("so, let's ask Claude to ..."): how many to drop.
fn lead_in(words: &[&str]) -> usize {
    let mut i = 0;
    loop {
        let word = |k: usize| words.get(i + k).map_or("", |w| bare(w));
        i += match (word(0), word(1), word(2), word(3)) {
            ("let", "us", ..) => 2,
            ("can" | "could" | "would" | "will", "you" | "u", ..) => 2,
            ("i", "want" | "need", "you", "to") => 4,
            ("i", "want" | "need", "to", _) => 3,
            ("i'd", "like", "you", "to") => 4,
            ("go", "ahead", "and", _) => 3,
            ("in", "the", "background", _) => 3,
            ("so" | "now" | "okay" | "ok" | "and" | "let's" | "lets" | "please" | "nexus" | "hey" | "just" | "then", ..) => 1,
            _ => return i,
        };
    }
}

/// The agent and the task, when the whole sentence hands work to a coding agent. The task keeps the capital letters it
/// was written with ("fix the Login page").
pub(crate) fn parse(text: &str) -> Option<Request> {
    let mut r = parse_lower(text)?;
    if let Some(same) = as_written(text, &r.task) {
        r.task = same;
    }
    Some(r)
}

/// The last place in `text` where `task` stands, as it was written there.
pub(crate) fn as_written(text: &str, task: &str) -> Option<String> {
    let lower = text.to_lowercase();
    // with letters that change their length in lower case the positions would not match
    let at = lower.rfind(task).filter(|_| !task.is_empty() && lower.len() == text.len())?;
    text.get(at..at + task.len()).map(str::to_string)
}

fn parse_lower(text: &str) -> Option<Request> {
    let text = join_names(&text.trim().to_lowercase().replace('\u{2019}', "'"));
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = &words[lead_in(&words)..];
    let word = |i: usize| words.get(i).map_or("", |w| bare(w));
    match word(0) {
        verb @ ("ask" | "tell") => asked(words, verb, 1),
        "run" if word(1) == "with" => asked(words, "run with", 2),
        verb @ ("give" | "hand" | "assign" | "send" | "pass" | "delegate") => given(words, verb),
        "have" | "let" | "make" | "use" => made_to(words, 1),
        "get" => made_to(words, 1).or_else(|| put_on(words)),
        "put" | "set" => put_on(words),
        "i" if matches!(word(1), "want" | "need") => made_to(words, 2),
        "start" => opened(words).or_else(|| put_on(words)),
        "open" | "launch" | "run" => opened(words),
        _ => addressed(words),
    }
}

/// Is `text` an answer to "What should Claude do?" rather than the next command for NEXUS? Work is, however it is
/// worded; a shutdown never is.
pub(crate) fn is_a_task(text: &str, nexus_does: impl Fn(&str) -> bool) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() || crate::watch_power::words_before_power(&lower).is_some() || parse_lower(&lower).is_some() {
        return false;
    }
    let first = lower.split_whitespace().next().map_or("", bare);
    let first = first.split('\'').next().unwrap_or("");
    if matches!(first, "what" | "who" | "when" | "where" | "how" | "which" | "is" | "are" | "do" | "does" | "did") && !about_building(&lower) {
        return false; // a question for NEXUS
    }
    WORK.contains(&first) || (MAYBE_WORK.contains(&first) && about_building(&lower)) || !nexus_does(text)
}

/// "Give Claude this task: fix the login bug, and when it is done shut down the laptop": a task and a shutdown in one
/// sentence. Neither half may be dropped without a word, and the shutdown may never be handed to the agent as part of
/// its task, so the caller says that these are two requests. The task alone, or "give Claude this task and shut down
/// when it finishes" (a watch sentence), is not meant.
pub(crate) fn with_a_shutdown(text: &str) -> Option<String> {
    const BETWEEN: &[&str] = &[
        "and", "then", "when", "once", "after", "if", "it", "it's", "is", "are", "has", "that", "this", "done", "finished", "finishes",
        "completed", "completes", "complete", "claude", "codex", "please", "also", "to",
    ];
    let r = parse(text).filter(|r| r.agent != "unsure")?;
    let before = crate::watch_power::words_before_power(&r.task)?;
    before.iter().any(|w| !BETWEEN.contains(&w.as_str())).then_some(r.agent)
}

/// Does a sentence that was cut at "then" still belong to the agent as a whole ("ask Claude to fix the bug and then run
/// the tests")? Not when a later part is something NEXUS does itself, above all a shutdown: that must never be handed
/// to an agent as part of its task.
pub(crate) fn whole_sentence_is_the_task(parts: &[String], nexus_does: impl Fn(&str) -> bool) -> bool {
    parts.len() > 1 && parts[1..].iter().all(|p| !nexus_does(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Option<(String, String)> {
        parse(text).map(|r| (r.agent, r.task))
    }
    fn is(agent: &str, task: &str) -> Option<(String, String)> {
        Some((agent.to_string(), task.to_string()))
    }

    #[test]
    fn a_task_reaches_the_agent_in_any_wording() {
        for text in [
            "give claude this task fix the login bug", "give claude this task, fix the login bug.", "Give Claude this task: fix the login bug",
            "give claude this, fix the login bug", "give claude the task of fix the login bug", "give this task to claude fix the login bug",
            "give this task to claude and tell it to fix the login bug", "hand claude a new task: fix the login bug",
            "assign claude to fix the login bug", "assign claude this job, fix the login bug", "have claude fix the login bug",
            "get claude to fix the login bug", "let claude fix the login bug", "make claude fix the login bug", "use claude to fix the login bug",
            "send this to claude fix the login bug", "send this task to claude: fix the login bug", "pass claude this prompt fix the login bug",
            "i want claude to fix the login bug", "can you have claude code fix the login bug", "nexus, please let claude fix the login bug",
            "open claude and fix the login bug", "open claude and tell it to fix the login bug", "open claude, fix the login bug",
            "launch claude and give it this task fix the login bug", "start claude and then ask claude to fix the login bug",
            "ask claude to fix the login bug", "tell claude fix the login bug", "run with claude fix the login bug",
            "give cloth this task, fix the login bug", "give cloud a task fix the login bug", "let clod fix the login bug",
        ] {
            assert_eq!(said(text), is("claude", "fix the login bug"), "{text}");
        }
        assert_eq!(said("give codecs this task, write the tests"), is("codex", "write the tests"));
        assert_eq!(said("make codex write the tests"), is("codex", "write the tests"));
        assert_eq!(said("give anti-gravity this task update the readme"), is("antigravity", "update the readme"));
        assert_eq!(said("give anti gravity this task update the readme"), is("antigravity", "update the readme"));
        assert_eq!(said("give open code this task fix the tests"), is("opencode", "fix the tests"));
        assert_eq!(said("use codex to run the tests"), is("codex", "run the tests"));
        assert_eq!(said("start codex on the login bug"), is("codex", "work on the login bug"));
        assert_eq!(said("put claude to work on the failing tests"), is("claude", "work on the failing tests"));
        assert_eq!(said("assign the login bug to codex"), is("codex", "work on the login bug"));
        assert_eq!(said("have cursor fix the login page"), is("cursor", "fix the login page"));
        for text in ["Claude, fix the login bug.", "Claude fix the login bug", "claude should fix the login bug", "Nexus, Claude, please fix the login bug"] {
            assert_eq!(said(text), is("claude", "fix the login bug"), "{text}");
        }
        assert_eq!(said("have codex look into the memory leak"), is("codex", "look into the memory leak"));
        assert_eq!(said("assign claude to the header bug"), is("claude", "work on the header bug"));
        assert_eq!(said("hand over the login bug to codex"), is("codex", "work on the login bug"));
        assert_eq!(said("pass this task on to codex and tell it to write the tests"), is("codex", "write the tests"));
    }

    #[test]
    fn the_task_keeps_its_capital_letters() {
        assert_eq!(said("Give Claude this task: rename README to Readme in LoginPage"), is("claude", "rename README to Readme in LoginPage"));
        assert_eq!(said("Assign the Login bug to Codex"), is("codex", "work on the login bug"));
        assert_eq!(said("In the background, ask Claude to fix the Login bug"), is("claude", "fix the Login bug"));
    }

    #[test]
    fn an_agent_without_a_task_is_asked_what_to_do() {
        for text in ["give claude a task", "give this task to claude", "send this to claude", "ask claude", "ask plod.",
            "Hand this over to Claude.", "pass this task on to claude", "send it over to claude", "let claude work on this", "have claude do it",
            "let claude take care of this", "claude, fix this", "tell the claw to"] {
            assert_eq!(said(text), is("claude", ""), "{text}");
        }
    }

    #[test]
    fn sentences_that_hand_no_work_to_an_agent_are_left_alone() {
        for text in [
            "give me a minute", "give me a task", "give mom this task", "tell priya to call me", "let me think", "let me fix the login bug",
            "let us go", "make the cursor bigger", "make cursor bigger", "use the cursor to select the text", "open claude",
            "open claude on the left", "open claude on my second monitor", "open claude and type hello", "open claude and close chrome",
            "start claude on startup", "open claude in the browser", "have claude finished", "has claude finished", "let claude run", "let claude finish",
            "send this to the cloud", "send this to cloud", "upload the project to the cloud", "use the cloud to store files", "use cloud to store files",
            "make cloth bags", "buy cloth", "send claude a message", "make a plan", "use a file", "get cloth to clean the screen",
            "open the cloud storage", "start the build", "run the tests", "set claude as default", "have a look", "give up", "make gemini my default",
            "open gemini and create an image of a cat", "", "give", "open code and fix it",
            "claude", "claude code review is great", "claude is slow", "claude build failed", "claude, what time is it", "cursor, fix the page",
            "the claude test", "claude can fix bugs", "cloud build the app", "pass the salt on to me", "hand over the keys to the cloud",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    #[test]
    fn misheard_claude_after_ask_is_still_repaired() {
        for word in ["claude", "claud", "clawd", "claw", "clod", "cloth", "cloud", "clot", "plod", "law", "lot", "lord", "load"] {
            assert_eq!(said(&format!("ask {word} to list the files")), is("claude", "list the files"), "{word}");
        }
        assert_eq!(said("let's ask lot of list files in this project"), is("claude", "list files in this project"));
        assert_eq!(said("so, let's ask the claw to list the files in this project"), is("claude", "list the files in this project"));
        assert_eq!(said("ask law to explain the new tax rules"), None);
        assert_eq!(said("ask mum to buy milk"), None);
        assert_eq!(said("ask mum about the cloth"), None);
        assert_eq!(said("ask clyde to list the files in this project"), is("unsure", "list the files in this project"));
        assert_eq!(said("ask clyde to dinner"), None);
        assert_eq!(said("ask them to check the code"), None);
    }

    #[test]
    fn a_task_and_a_shutdown_in_one_sentence_are_two_requests() {
        for t in [
            "give claude this task fix the login bug and when it is done shut down the laptop", "ask claude to fix the bug and then shut down the laptop",
            "ask claude to fix the bug and shut down my laptop", "let claude fix the login bug and then shut down",
        ] {
            assert_eq!(with_a_shutdown(t).as_deref(), Some("claude"), "{t}");
        }
        for t in [
            "ask claude to fix the login bug", "give claude this task and shut down the laptop when it finishes", "ask claude to fix the shut down dialog",
            "after claude has completed shut down the laptop", "shut down the laptop", "ask claude to restart the server",
        ] {
            assert_eq!(with_a_shutdown(t), None, "{t}");
        }
    }

    #[test]
    fn a_shutdown_after_the_task_is_never_part_of_the_task() {
        let parts = |s: &[&str]| s.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let nexus = |p: &str| p.contains("shut down");
        assert!(whole_sentence_is_the_task(&parts(&["ask claude to fix the bug", "run the tests"]), nexus));
        assert!(!whole_sentence_is_the_task(&parts(&["ask claude to fix the bug", "shut down the laptop"]), nexus));
        assert!(!whole_sentence_is_the_task(&parts(&["ask claude to fix the bug"]), nexus));
    }
}
