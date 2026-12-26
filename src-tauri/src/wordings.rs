//! One command, said in many ways: `tests/fixtures/wordings/wordings.txt` holds the sentences, grouped by the result
//! that is right for them.

use crate::intent_parser::{intent_to_label, parse_deterministic, ParsedIntent};
use crate::unmatched::{classify, Unmatched};

/// What the router does with a sentence, as one word: the action, the question it asks back, or `talk`.
pub(crate) fn result(said: &str) -> (String, String) {
    if let Some(q) = crate::device_grounding::classify(said) {
        return (format!("device:{q:?}"), String::new());
    }
    if crate::orchestrator::continues_the_last_sentence(crate::turn_continue::strip_wake_prefix(said)).is_some() {
        return ("continue".into(), String::new());
    }
    if let Some(p) = parse_deterministic(said) {
        let label = match &p.intent {
            ParsedIntent::NluResult { intent, slots, .. } if intent == crate::laptop::LABEL => match slots["ask"].as_str() {
                Some(ask @ ("volume" | "brightness")) => ask.to_string(),
                Some("mute") => "volume".to_string(),
                Some("minimize") => "window".to_string(),
                _ => "fact".to_string(),
            },
            ParsedIntent::NluResult { intent, .. } => intent.clone(),
            // tells when an agent is done and does nothing else: never to be mixed up with the plan that shuts down
            ParsedIntent::WatchThenPower { track_only: true, .. } => "only tells".to_string(),
            other => intent_to_label(other).to_string(),
        };
        return (label, format!("{:?}", p.intent));
    }
    if crate::memory::parse_remember(said).is_some() || crate::rephrase::to_remember(said).as_deref().and_then(crate::memory::parse_remember).is_some() {
        return ("remember".into(), String::new());
    }
    if let Some(key) = crate::rephrase::to_recall(said) {
        return ("recall".into(), key);
    }
    let label = match classify(said) {
        Unmatched::AskPower(k) | Unmatched::AskBarePower(k) => format!("ask {}", k.as_str()),
        Unmatched::AskEndOfDay => "ask shutdown".into(),
        Unmatched::AskWatch(_) => "ask watch".into(),
        Unmatched::NotUnderstood => "NOT UNDERSTOOD".into(),
        Unmatched::Talk => "talk".into(),
        other => format!("{other:?}"),
    };
    (label, String::new())
}

pub(crate) fn groups(text: &str) -> Vec<(Vec<&str>, &str)> {
    let mut wanted: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(h) = line.strip_prefix("## ") {
            wanted = h.split('|').collect();
        } else if !line.is_empty() && !line.starts_with('#') {
            out.push((wanted.clone(), line));
        }
    }
    out
}

fn right(wanted: &[&str], got: &str) -> bool {
    wanted.contains(&got) || (wanted == ["none"] && got == "talk")
}

/// Writes the result of every sentence of `NEXUS_WORDINGS` to `NEXUS_WORDINGS_OUT` (several files: `a;b`).
#[test]
#[ignore]
fn show() {
    let (files, outs) = (std::env::var("NEXUS_WORDINGS").expect("NEXUS_WORDINGS"), std::env::var("NEXUS_WORDINGS_OUT").expect("NEXUS_WORDINGS_OUT"));
    for (file, to) in files.split(';').zip(outs.split(';')) {
        let text = std::fs::read_to_string(file).expect("file");
        let mut out = String::new();
        for (wanted, said) in groups(&text) {
            let (got, detail) = result(said);
            out += &format!("{}\t{}\t{said}\t{got}\t{detail}\n", if right(&wanted, &got) { "ok" } else { "BAD" }, wanted.join("|"));
        }
        std::fs::write(to, out).expect("write");
    }
}

/// Every sentence of the list reaches its feature, and side talk reaches none.
#[test]
fn every_wording_reaches_its_feature() {
    // the wordings themselves, two sets written before their first run, and sentences that only mention a command word
    let files = [
        include_str!("../tests/fixtures/wordings/wordings.txt"),
        include_str!("../tests/fixtures/wordings/unseen.txt"),
        include_str!("../tests/fixtures/wordings/unseen-2.txt"),
        include_str!("../tests/fixtures/wordings/mentions.txt"),
    ];
    let wrong: Vec<String> = files
        .into_iter()
        .flat_map(groups)
        // a page of the Windows settings is opened only on Windows ("check for windows updates"); the CI also runs on Linux
        .filter(|(_, said)| cfg!(windows) || crate::windows_settings::spoken_request(said).is_none())
        .filter_map(|(wanted, said)| {
            let (got, _) = result(said);
            (!right(&wanted, &got)).then(|| format!("{said:?}: wanted {}, got {got}", wanted.join(" or ")))
        })
        .collect();
    assert!(wrong.is_empty(), "{} wordings go wrong:\n{}", wrong.len(), wrong.join("\n"));
}
