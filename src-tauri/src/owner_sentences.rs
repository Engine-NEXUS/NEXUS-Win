//! The owner's sentences, as said and as speech-to-text wrote them, with the wanted result for each (first measured on
//! 2026-12-23, docs/research/understanding-and-actions-2026-12-23/08-sentence-probe-results.md: 31 of these 93 ended in
//! the chat model). Add a sentence here when one is heard that should have worked.

use crate::intent_parser::{parse_deterministic, ParsedIntent};
use crate::unmatched::{classify, Unmatched};

const SENTENCES: &[(&str, &str)] = &[
    ("shut down the laptop", "power shutdown"),
    ("sit down the laptop", "ask shutdown"),
    ("sit down the laptop.", "ask shutdown"),
    ("sit down my laptop", "ask shutdown"),
    ("sit on the laptop", "ask shutdown"),
    ("shirt down the laptop", "ask shutdown"),
    ("shut on the laptop", "ask shutdown"),
    ("shut the laptop", "ask shutdown"),
    ("shutdown laptop", "power shutdown"),
    ("chat down the laptop", "ask shutdown"),
    ("shot down the laptop", "power shutdown"),
    ("power off the laptop", "power shutdown"),
    ("power of the laptop", "power shutdown"),
    ("power up the laptop", "not understood"),
    ("power off my laptop", "power shutdown"),
    ("please power off the laptop now", "power shutdown"),
    ("can you power off the laptop", "power shutdown"),
    ("turn off my laptop", "power shutdown"),
    ("turn of my laptop", "power shutdown"),
    ("switch off the laptop", "power shutdown"),
    ("switch off the system", "power shutdown"),
    ("switch off the pc", "power shutdown"),
    ("close the laptop", "ask shutdown"),
    ("kill the laptop", "ask shutdown"),
    ("put the laptop to sleep", "power sleep"),
    ("laptop off", "ask shutdown"),
    ("laptop band karo", "ask shutdown"),
    ("restart the computer", "power restart"),
    ("reboot", "ask restart"),
    ("type for me", "type"),
    ("tied for me", "type"),
    ("typed for me", "type"),
    ("type this for me", "type"),
    ("type it for me", "type"),
    ("write for me", "type"),
    ("write it for me", "type"),
    ("write this down for me", "type"),
    ("do that for me", "ask what"),
    ("do it for me", "ask what"),
    ("start typing", "type"),
    ("start ghostwriter", "type"),
    ("ghostwriter", "type"),
    ("take dictation", "type"),
    ("i want you to type", "type"),
    ("type what i say", "type"),
    ("please type for me nexus", "type"),
    ("can you type for me", "type"),
    ("after claude has completed shut down the laptop", "watch claude shutdown"),
    ("after codex has completed, shut down the laptop", "watch codex shutdown"),
    ("after cloth has completed, shut down the laptop", "watch claude shutdown"),
    ("when cloth is finished, shut down the laptop", "watch claude shutdown"),
    ("when plot is finished, shut down the laptop", "watch claude shutdown"),
    ("after codecs has completed, shut down the laptop", "watch codex shutdown"),
    ("once claude is done turn off the laptop", "watch claude shutdown"),
    ("once claude is done power off the laptop", "watch claude shutdown"),
    ("when claude finishes sit down the laptop", "ask watch claude"),
    ("if claude is completed power off my laptop", "watch claude shutdown"),
    ("shut down the laptop after claude completes", "watch claude shutdown"),
    ("shut down the laptop when codex is done", "watch codex shutdown"),
    ("after antigravity has completed shut down the laptop", "watch antigravity shutdown"),
    ("after claude completes the task shut down", "watch claude shutdown"),
    ("wait for claude to finish and then shut down", "watch claude shutdown"),
    ("track claude and shut down the laptop", "watch claude shutdown"),
    ("give claude this task fix the login bug", "task claude: fix the login bug"),
    ("give claude this task, fix the login bug.", "task claude: fix the login bug"),
    ("give codex this task, write the tests", "task codex: write the tests"),
    ("give antigravity this task, update the readme", "task antigravity: update the readme"),
    ("give cloth this task, fix the login bug", "task claude: fix the login bug"),
    ("give codecs this task, write the tests", "task codex: write the tests"),
    ("give anti-gravity this task update the readme", "task antigravity: update the readme"),
    ("give this task to claude fix the login bug", "task claude: fix the login bug"),
    ("give claude a task", "task claude: "),
    ("assign claude to fix the login bug", "task claude: fix the login bug"),
    ("have claude fix the login bug", "task claude: fix the login bug"),
    ("get claude to fix the login bug", "task claude: fix the login bug"),
    ("let claude fix the login bug", "task claude: fix the login bug"),
    ("make codex write the tests", "task codex: write the tests"),
    ("ask claude to fix the login bug", "task claude: fix the login bug"),
    ("ask codex to write the tests", "task codex: write the tests"),
    ("ask antigravity to update the readme", "task antigravity: update the readme"),
    ("tell claude to fix the login bug", "task claude: fix the login bug"),
    ("tell claude fix the login bug", "task claude: fix the login bug"),
    ("send this to claude fix the login bug", "task claude: fix the login bug"),
    ("use codex to write the tests", "task codex: write the tests"),
    ("open claude and fix the login bug", "task claude: fix the login bug"),
    ("open claude and tell it to fix the login bug", "task claude: fix the login bug"),
    ("start codex on the login bug", "task codex: work on the login bug"),
    ("open claude", "open claude"),
    ("open codex", "open codex"),
    ("open antigravity", "open antigravity"),
    ("connect claude", "hook connect claude"),
    ("connect codex", "hook connect codex"),
    ("hook up all agents", "hook connect all"),
];

/// Said near the commands above, but no command: they must not start, open, type or shut down anything.
const NO_COMMAND: &[&str] = &[
    "give me a minute", "tell priya to call me", "let me think about it", "buy cloth", "upload it to the cloud", "what is the power of the laptop",
    "the plot is finished", "i will do that for you", "why did claude stop", "let me fix the login bug myself", "make me laugh",
];

fn result(said: &str) -> String {
    let Some(parsed) = parse_deterministic(said) else {
        return match classify(said) {
            Unmatched::AskPower(k) | Unmatched::AskBarePower(k) => format!("ask {}", k.as_str()),
            Unmatched::AskWatch(p) => format!("ask watch {}", p.agent.unwrap_or_default()),
            Unmatched::AskWhat => "ask what".into(),
            Unmatched::NotUnderstood => "not understood".into(),
            other => format!("{other:?}"),
        };
    };
    match parsed.intent {
        ParsedIntent::PowerAction { kind } => format!("power {kind}"),
        ParsedIntent::StartDictation => "type".into(),
        ParsedIntent::WatchThenPower { agent, kind, track_only: false, .. } => format!("watch {} {kind}", agent.unwrap_or_default()),
        ParsedIntent::CodingAgentTask { agent, prompt } => format!("task {agent}: {prompt}"),
        ParsedIntent::AgentHookCommand { hook_action, agent } => format!("hook {hook_action} {agent}"),
        ParsedIntent::OpenApp { target } => format!("open {target}"),
        other => format!("{other:?}"),
    }
}

#[test]
fn every_sentence_of_the_owner_has_the_wanted_result() {
    let wrong: Vec<String> = SENTENCES
        .iter()
        .filter_map(|(said, wanted)| {
            let got = result(said);
            (got != *wanted).then(|| format!("{said:?}: {got:?}, wanted {wanted:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {} wrong:\n{}", wrong.len(), SENTENCES.len(), wrong.join("\n"));
}

#[test]
fn a_sentence_that_only_sounds_like_a_command_starts_nothing() {
    for said in NO_COMMAND {
        // "I didn't catch that as a command" is honest too: "upload it to the cloud" is a request
        assert!(matches!(result(said).as_str(), "Talk" | "not understood"), "{said}: {}", result(said));
    }
}
