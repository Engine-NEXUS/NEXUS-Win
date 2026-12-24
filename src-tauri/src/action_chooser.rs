//! The chooser: a cloud model picks ONE action from `actions.json` for a request no grammar understood.
//!
//! It only WRITES DOWN what it would have done (`[CHOOSER]` in the log, and `missed_intents.jsonl` with the source
//! "chooser"); nothing is started, and the answer the user hears does not wait for it. Acting on it comes only after it
//! has been measured on sentences it has never seen (docs/features/266, step 2.7). Off by default (`actionChooser`), never
//! in privacy mode, never for a voice that is not the owner's.

use crate::action_catalog::{actions, Action, Risk, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Longer than this and it would be too late to act on: noted in the log.
const IN_TIME: Duration = Duration::from_millis(1200);
const GIVE_UP: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Action { id: String, values: BTreeMap<String, String>, risk: Risk },
    /// A question or small talk.
    None,
    /// Not on the list, a value that was never said, or no answer that can be read.
    Unclear(&'static str),
}

/// The fixed part of the request: the rules and the list.
fn system_prompt() -> String {
    let mut p = String::from(
        "You map one spoken sentence to one action of a desktop assistant. Speech recognition may have misheard words.\n\
         Answer with JSON only: {\"action\": \"<id>\", \"values\": {\"<name>\": \"<value>\"}}.\n\
         Use only an id from the list. Use \"none\" for a question or small talk, \"unclear\" if two actions fit or a needed value is missing.\n\
         A value is copied word for word from the sentence, or is one of the listed choices. Never invent a value.\nActions:\n",
    );
    for a in actions() {
        let values: Vec<String> = a
            .values
            .iter()
            .map(|(name, v)| match v {
                Value::OneOf(list) => format!("{name}={}", list.join("|")),
                Value::Words(_) => name.clone(),
            })
            .collect();
        p.push_str(&format!("- {}: {}. Values: {}. Example: {}\n", a.id, a.does, if values.is_empty() { "none".into() } else { values.join(", ") }, a.examples[0]));
    }
    p
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Read the model's answer against the list and the sentence. Anything that is not exactly allowed is `Unclear`. Pure.
pub(crate) fn read_answer(sentence: &str, answer: &str) -> Choice {
    let (Some(from), Some(to)) = (answer.find('{'), answer.rfind('}')) else { return Choice::Unclear("no answer") };
    let Some(json) = answer.get(from..=to).and_then(|a| serde_json::from_str::<serde_json::Value>(a).ok()) else {
        return Choice::Unclear("no answer");
    };
    let id = json["action"].as_str().unwrap_or("");
    match id {
        "none" => return Choice::None,
        "unclear" => return Choice::Unclear("the model was not sure"),
        _ => {}
    }
    let Some(action) = actions().iter().find(|a| a.id == id) else { return Choice::Unclear("not on the list") };
    match checked_values(action, sentence, &json["values"]) {
        Ok(values) => Choice::Action { id: action.id.clone(), values, risk: action.risk },
        Err(why) => Choice::Unclear(why),
    }
}

fn checked_values(action: &Action, sentence: &str, given: &serde_json::Value) -> Result<BTreeMap<String, String>, &'static str> {
    let said = words(sentence);
    let mut out = BTreeMap::new();
    for (name, value) in given.as_object().into_iter().flatten() {
        let Some(allowed) = action.values.get(name) else { return Err("a value the action does not have") };
        let text = match value {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        let fits = match allowed {
            Value::OneOf(list) => list.contains(&text.to_lowercase()),
            // the words of the value, together and in order, somewhere in the sentence
            Value::Words(_) => {
                let w = words(&text);
                !w.is_empty() && said.windows(w.len()).any(|s| s == w.as_slice())
            }
        };
        if !fits {
            return Err("a value that was not said");
        }
        out.insert(name.clone(), text);
    }
    if out.len() < action.values.len() {
        return Err("a value is missing");
    }
    Ok(out)
}

/// One line for the log: what would have been done.
fn describe(choice: &Choice) -> String {
    match choice {
        Choice::None => "talk, no action".into(),
        Choice::Unclear(why) => format!("unclear: {why}"),
        Choice::Action { id, values, risk } => {
            let how = match risk {
                Risk::Harmless => "would do",
                Risk::Changes => "would say and do",
                Risk::Ask => "would ask about",
            };
            let values: Vec<String> = values.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!("{how} {id} {}", values.join(" ")).trim_end().to_string()
        }
    }
}

/// Ask the model about `transcript` in the background and write its choice down. Starts nothing.
pub(crate) fn observe<R: tauri::Runtime>(app: &tauri::AppHandle<R>, transcript: &str) {
    use tauri::Manager;
    let on = app.path().app_data_dir().is_ok_and(|d| crate::memcore::flag(&d, "actionChooser", false));
    if !on || crate::commands::read_local_stt_only(app) {
        return;
    }
    let keys = crate::router::read_provider_keys(app);
    let sentence = crate::pii_filter::sanitize(transcript);
    tauri::async_runtime::spawn(async move {
        let started = Instant::now();
        let system = system_prompt();
        let ask = crate::router::route_with_system(&system, &sentence, 400, &keys, crate::router::shared_client());
        let choice = match tokio::time::timeout(GIVE_UP, ask).await {
            Ok(Some(answer)) => read_answer(&sentence, &answer.text),
            _ => Choice::Unclear("no answer"),
        };
        let took = started.elapsed();
        let late = if took > IN_TIME { ", too late to act on" } else { "" };
        let line = format!("{} ({} ms{late})", describe(&choice), took.as_millis());
        tracing::info!("[CHOOSER] {line}");
        crate::missed_intent_logger::log_missed_intent(&sentence, "chooser", &line);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_action_of_the_list_with_words_that_were_said_is_a_choice() {
        let got = read_answer("have cloth repair the login page", r#"{"action":"coding_agent_task","values":{"agent":"cloth","task":"repair the login page"}}"#);
        let Choice::Action { id, values, risk } = got else { panic!("{got:?}") };
        assert_eq!((id.as_str(), risk, values["task"].as_str()), ("coding_agent_task", Risk::Changes, "repair the login page"));
        for (sentence, answer, why) in [
            ("kill everything", r#"{"action":"format_disk","values":{}}"#, "not on the list"),
            ("open it", r#"{"action":"open_app","values":{"app":"chrome"}}"#, "a value that was not said"),
            ("open it", r#"{"action":"open_app","values":{}}"#, "a value is missing"),
            ("end the laptop", r#"{"action":"power_action","values":{"kind":"explode"}}"#, "a value that was not said"),
            ("open chrome", r#"{"action":"open_app","values":{"app":"chrome","force":"yes"}}"#, "a value the action does not have"),
            ("hm", r#"{"action":"unclear"}"#, "the model was not sure"),
            ("hm", "Sure! I will open Chrome.", "no answer"),
            ("hm", "}{", "no answer"),
        ] {
            assert_eq!(read_answer(sentence, answer), Choice::Unclear(why), "{answer}");
        }
        assert_eq!(read_answer("how are you", "```json\n{\"action\":\"none\"}\n```"), Choice::None);
    }

    #[test]
    fn what_is_hard_to_undo_would_always_be_asked_about() {
        let c = read_answer("end the laptop", r#"{"action":"power_action","values":{"kind":"shutdown"}}"#);
        assert_eq!(describe(&c), "would ask about power_action kind=shutdown");
        assert_eq!(describe(&read_answer("bring chrome up", r#"{"action":"open_app","values":{"app":"chrome"}}"#)), "would do open_app app=chrome");
    }

    #[test]
    fn the_prompt_lists_every_action_and_stays_small() {
        let p = system_prompt();
        assert!(actions().iter().all(|a| p.contains(&format!("- {}:", a.id))));
        assert!(p.len() < 9_000, "{} characters", p.len());
    }

    /// It is a log until it has been measured: nothing here may start, open or shut down anything.
    #[test]
    fn it_only_writes_down_what_it_would_do() {
        let src = include_str!("action_chooser.rs").split("#[cfg(test)]").next().unwrap();
        for doing in ["process_transcript", "offer::set", "start_power", "resolve_and_open_app", "ParsedIntent"] {
            assert!(!src.contains(doing), "{doing}");
        }
    }
}
