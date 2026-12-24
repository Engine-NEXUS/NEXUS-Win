//! What NEXUS says when a "shut down when the agent finishes" plan is made (plan 266, phase 3).
//!
//! The whole chain is checked at that moment, not at three in the morning: power commands allowed, the agent known, its
//! hook installed, unattended shutdown allowed. The first thing that would stop the shutdown is named, and asked about
//! when a yes can repair it. The first words always say what will happen: "I'll shut down ...", "I won't shut down: ..."
//! or a question. Pure; `orchestrator` collects the facts and opens the question.

use crate::agent_hooks::Agent;
use crate::power_plan::{action_words, WatchPowerMode};
use crate::watch_power::{subject, WatchPlan};

/// What is known about one agent of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentFacts {
    pub agent: Agent,
    pub hooked: bool,
    /// Its hook has reported at least once, ever.
    pub reported: bool,
    /// It is working on something as far as NEXUS can see.
    pub working: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The setting "Power commands".
    pub power_commands: bool,
    /// What counts for this plan (`StoredPlan::mode`).
    pub mode: WatchPowerMode,
    /// The agents of the plan that NEXUS knows.
    pub agents: Vec<AgentFacts>,
    /// The hook was installed a moment ago and its note was already said.
    pub just_hooked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// The plan is armed (or runs as practice).
    Watch,
    /// A yes allows this one plan (`power_plan::allow_once`).
    AskAllow,
    /// A yes installs the hook ("claude", or "all").
    AskHook(String),
    /// Nothing will be powered off; the plan stays as "tell me".
    OnlyTell,
    /// There is nothing to watch: drop the plan.
    Drop,
}

pub fn opening(plan: &WatchPlan, f: &Facts) -> (String, Next) {
    let who = subject(plan);
    let does = action_words(plan.kind);
    let several = plan.all || plan.agents.len() >= 2;
    let finishes = if several { "finish" } else { "finishes" };

    if !f.power_commands {
        return (
            format!("I won't {does}: power commands are switched off in my settings, sir. I'll only tell you when {who} {finishes}."),
            Next::OnlyTell,
        );
    }
    if f.agents.is_empty() {
        let named = plan.named_agents();
        return match named.first() {
            _ if plan.all => (format!("I won't {does}: I don't see any coding agent on this laptop, sir."), Next::Drop),
            Some(name) => (format!("I won't {does}: I can't tell when {name} stops, sir. I can watch {}.", Agent::spoken_list()), Next::Drop),
            None => (
                format!("I won't {does} yet: I couldn't tell which agent you mean, sir. Say it again with its name, for example: when Claude finishes, shut down the laptop."),
                Next::Drop,
            ),
        };
    }
    // a hook is what tells a finish from a pause; "went quiet" alone never powers anything off
    if f.agents.iter().all(|a| a.agent.observe_only()) {
        return (
            format!("I won't {does}: {who} can't tell me when it stops, sir. I'll only tell you when it goes quiet."),
            Next::OnlyTell,
        );
    }
    let missing: Vec<&AgentFacts> = f.agents.iter().filter(|a| !a.hooked && !a.agent.observe_only()).collect();
    if plan.all && f.agents.iter().all(|a| !a.hooked) {
        return (format!("I won't {does} yet: none of your agents is connected, so I can't tell when they stop, sir. Shall I connect them?"), Next::AskHook("all".into()));
    }
    if let (false, Some(a)) = (plan.all, missing.first()) {
        let label = a.agent.label();
        return (
            format!("I won't {does} yet: {label} isn't connected, so I can't tell when it stops, sir. Shall I add my hook to its settings, with a backup?"),
            Next::AskHook(a.agent.name().to_string()),
        );
    }

    let mut notes = String::new();
    if plan.all && !missing.is_empty() {
        let labels: Vec<&str> = missing.iter().map(|a| a.agent.label()).collect();
        notes.push_str(&format!(" I can't follow {}, so I won't wait for {}.", labels.join(" and "), if labels.len() == 1 { "it" } else { "them" }));
    }
    if !plan.all {
        if let Some(a) = f.agents.iter().find(|a| !a.reported && !a.agent.observe_only()).filter(|_| !f.just_hooked) {
            notes.push_str(&format!(" But {} has never reported to me, and without that I won't notice that it stopped. {}", a.agent.label(), a.agent.restart_note()));
        } else if !f.agents.iter().any(|a| a.working || !a.reported) {
            notes.push_str(&format!(" I don't see {who} working right now, so I'll wait for the next finish."));
        }
    }
    let condition = if plan.require_clean { ", but only without errors or open questions" } else { "" };
    match f.mode {
        WatchPowerMode::Dry => (
            format!("This is practice, sir: when {who} {finishes} I'll say what I would do, and your laptop stays on. Say allow unattended shutdown to make it real.{notes}"),
            Next::Watch,
        ),
        // the question comes last, so the answer follows it
        WatchPowerMode::Off => (
            format!("Unattended shutdown is off, sir.{notes} Shall I {does} this once when {who} {finishes}{condition}?"),
            Next::AskAllow,
        ),
        WatchPowerMode::On => {
            let hours = crate::watch_runner::human_duration(crate::watch_runner::limit_ms(plan.deadline_mins));
            (
                format!("I'll {does} when {who} {finishes}, sir{condition}.{notes} I'll wait up to {hours}, and count down 30 seconds first. Say cancel the shutdown plan to drop it."),
                Next::Watch,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::power_cmd::PowerKind;

    fn plan() -> WatchPlan {
        WatchPlan::single(Some("claude".into()), PowerKind::Shutdown, false, None)
    }
    fn agent(agent: Agent) -> AgentFacts {
        AgentFacts { agent, hooked: true, reported: true, working: true }
    }
    fn facts(mode: WatchPowerMode) -> Facts {
        Facts { power_commands: true, mode, agents: vec![agent(Agent::Claude)], just_hooked: false }
    }

    #[test]
    fn the_first_words_say_what_will_happen() {
        let (said, next) = opening(&plan(), &facts(WatchPowerMode::On));
        assert!(said.starts_with("I'll shut down your laptop when Claude Code finishes, sir."), "{said}");
        assert!(said.contains("3 hours") && said.contains("30 seconds") && next == Next::Watch, "{said}");
        assert!(!said.contains("I don't see"), "{said}");

        let (said, next) = opening(&plan(), &facts(WatchPowerMode::Off));
        assert_eq!(said, "Unattended shutdown is off, sir. Shall I shut down your laptop this once when Claude Code finishes?");
        assert_eq!(next, Next::AskAllow);

        let (said, next) = opening(&plan(), &facts(WatchPowerMode::Dry));
        assert!(said.starts_with("This is practice") && said.contains("stays on") && next == Next::Watch, "{said}");
    }

    #[test]
    fn the_condition_and_the_time_limit_are_read_back() {
        let p = WatchPlan { require_clean: true, deadline_mins: Some(45), ..plan() };
        let (said, _) = opening(&p, &facts(WatchPowerMode::On));
        assert!(said.contains("only without errors") && said.contains("45 minutes"), "{said}");
        let (said, _) = opening(&p, &facts(WatchPowerMode::Off));
        assert!(said.ends_with("only without errors or open questions?"), "{said}");
    }

    #[test]
    fn the_first_broken_link_is_named_before_the_permission_is_asked() {
        // no hook: that comes first, because a permission alone would not help
        let mut f = facts(WatchPowerMode::Off);
        f.agents[0].hooked = false;
        let (said, next) = opening(&plan(), &f);
        assert!(said.starts_with("I won't shut down your laptop yet: Claude Code isn't connected"), "{said}");
        assert_eq!(next, Next::AskHook("claude".into()));
        // two agents: the missing one is named
        let two = WatchPlan { agent: None, agents: vec!["claude".into(), "codex".into()], ..plan() };
        f.agents = vec![agent(Agent::Claude), AgentFacts { hooked: false, ..agent(Agent::Codex) }];
        assert_eq!(opening(&two, &f).1, Next::AskHook("codex".into()));
        // power commands off
        let (said, next) = opening(&plan(), &Facts { power_commands: false, ..facts(WatchPowerMode::On) });
        assert!(said.starts_with("I won't shut down") && next == Next::OnlyTell, "{said}");
        // an agent without a hook never powers anything off
        let trae = WatchPlan { agent: Some("trae".into()), ..plan() };
        let (said, next) = opening(&trae, &Facts { agents: vec![AgentFacts { hooked: false, ..agent(Agent::Trae) }], ..facts(WatchPowerMode::On) });
        assert!(said.starts_with("I won't shut down") && next == Next::OnlyTell, "{said}");
        // nobody to watch
        let (said, next) = opening(&WatchPlan { agent: None, ..plan() }, &Facts { agents: vec![], ..facts(WatchPowerMode::On) });
        assert!(said.contains("which agent") && next == Next::Drop, "{said}");
    }

    #[test]
    fn a_silent_hook_and_an_idle_agent_are_mentioned() {
        let mut f = facts(WatchPowerMode::On);
        f.agents = vec![AgentFacts { reported: false, working: false, ..agent(Agent::Codex) }];
        let codex = WatchPlan { agent: Some("codex".into()), ..plan() };
        let (said, _) = opening(&codex, &f);
        assert!(said.contains("never reported") && said.contains("/hooks"), "{said}");
        f.just_hooked = true;
        assert!(!opening(&codex, &f).0.contains("/hooks"), "said a moment ago");
        let mut f = facts(WatchPowerMode::On);
        f.agents[0].working = false;
        assert!(opening(&plan(), &f).0.contains("next finish"));
    }

    #[test]
    fn all_agents_need_at_least_one_that_can_report() {
        let all = WatchPlan { agent: None, all: true, ..plan() };
        let mut f = facts(WatchPowerMode::On);
        f.agents = vec![AgentFacts { hooked: false, ..agent(Agent::Claude) }];
        assert_eq!(opening(&all, &f).1, Next::AskHook("all".into()));
        f.agents.push(agent(Agent::Codex));
        let (said, next) = opening(&all, &f);
        assert!(said.starts_with("I'll shut down your laptop when all your agents finish") && said.contains("I can't follow Claude Code"), "{said}");
        assert_eq!(next, Next::Watch);
    }
}
