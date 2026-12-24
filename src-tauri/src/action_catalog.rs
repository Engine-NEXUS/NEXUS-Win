//! `actions.json`: what NEXUS can do, one entry for each of the most used actions, with example sentences, the values
//! it needs and how risky it is. One list for the chooser (`action_chooser`) and for the test below, which keeps every
//! example a sentence the grammars really understand, so the list cannot drift away from the program.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Risk {
    /// Nothing is lost if it was not meant.
    Harmless,
    /// Changes something that can be changed back: say it first.
    Changes,
    /// Hard to undo, or it leaves this computer: always ask.
    Ask,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum Value {
    /// One of these.
    OneOf(Vec<String>),
    /// Words of the sentence itself ("words").
    Words(String),
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Action {
    /// The label `intent_parser::intent_to_label` gives the action.
    pub id: String,
    pub does: String,
    pub risk: Risk,
    pub values: BTreeMap<String, Value>,
    pub examples: Vec<String>,
}

#[derive(Deserialize)]
struct File {
    actions: Vec<Action>,
}

pub(crate) fn actions() -> &'static [Action] {
    static ACTIONS: once_cell::sync::Lazy<Vec<Action>> = once_cell::sync::Lazy::new(|| {
        serde_json::from_str::<File>(include_str!("actions.json")).expect("actions.json is tested").actions
    });
    &ACTIONS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_example_is_understood_as_the_action_it_stands_for() {
        let mut wrong = Vec::new();
        for a in actions() {
            assert!(!a.does.is_empty() && !a.examples.is_empty(), "{}", a.id);
            for e in &a.examples {
                let heard = crate::intent_parser::parse_deterministic(e).map(|r| crate::intent_parser::intent_to_label(&r.intent));
                if heard != Some(a.id.as_str()) {
                    wrong.push(format!("{e:?}: {heard:?}, not {}", a.id));
                }
            }
            for (name, v) in &a.values {
                if let Value::Words(w) = v {
                    assert_eq!(w, "words", "{}.{name}", a.id);
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn the_list_has_the_forty_actions_once_each_and_the_dangerous_ones_ask() {
        let mut ids: Vec<&str> = actions().iter().map(|a| a.id.as_str()).collect();
        assert!(ids.len() >= 40, "{}", ids.len());
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), actions().len(), "an action is listed twice");
        for id in ["power_action", "watch_then_power", "merge_pr", "send_whatsapp_message", "file_action"] {
            assert_eq!(actions().iter().find(|a| a.id == id).map(|a| a.risk), Some(Risk::Ask), "{id}");
        }
    }
}
