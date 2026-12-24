//! The one table of coding agents that can be given work: their names, their program, and how a task reaches them.
//!
//! Speech (`agent_request`), the starter (`start`), the background helper (`agent_watch`) and the Command Hub read it.
//! Being *connected* (the hook that reports a finish) is another matter: `agent_hooks`.
//!
//! What was tried, 2026-12-24, on Linux with a stand-in server: Claude Code 2.1.358 `claude "task"`, Codex 0.180.0
//! `codex "task"`, Gemini CLI 0.74.1 `gemini -i "task"` and OpenCode 1.19.6 `opencode --prompt "task"` send the task by
//! themselves, unchanged, with quotes, `&`, `%PATH%`, umlauts and a line break in it. Claude and Codex first ask whether
//! a folder that is new to them may be trusted. Antigravity's options come from its documentation and were not tried.

/// How to start an agent's program with a task as the LAST argument.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    /// Arguments in front of the task.
    pub fixed: &'static [&'static str],
    /// Added in front of `fixed` when the agent may change files without asking for each one (background only).
    pub edit: &'static [&'static str],
}

#[derive(Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub name: &'static str,
    /// Other correct spellings of the name.
    pub also: &'static [&'static str],
    pub label: &'static str,
    /// The command-line program. Empty: no command line that takes a task.
    pub programs: &'static [&'static str],
    /// In a window of its own, where the user can watch, answer and go on typing.
    pub window: Option<Args>,
    /// Without a window, when the helper cannot run.
    pub background: Option<Args>,
    /// The background helper (`agent_watch`) knows it.
    pub helper: bool,
    /// Arguments of its own "am I signed in?" question (exit code 0 = yes).
    pub signed_in: Option<&'static [&'static str]>,
}

const PASTE_ONLY: AgentRow = AgentRow {
    name: "", also: &[], label: "", programs: &[], window: None, background: None, helper: false, signed_in: None,
};

pub static AGENTS: &[AgentRow] = &[
    AgentRow {
        name: "claude", label: "Claude Code", programs: &["claude"], helper: true,
        window: Some(Args { fixed: &[], edit: &[] }),
        // without a mode a background run stops at its first file change (since 2.1.302)
        background: Some(Args { fixed: &["-p"], edit: &["--permission-mode", "acceptEdits"] }),
        signed_in: Some(&["auth", "status"]),
        ..PASTE_ONLY
    },
    AgentRow {
        name: "codex", label: "Codex", programs: &["codex"], helper: true,
        window: Some(Args { fixed: &[], edit: &[] }),
        background: Some(Args { fixed: &["exec", "--sandbox", "workspace-write"], edit: &[] }),
        signed_in: Some(&["login", "status"]),
        ..PASTE_ONLY
    },
    AgentRow {
        name: "antigravity", also: &["agy"], label: "Antigravity", programs: &["agy"],
        window: Some(Args { fixed: &["-i"], edit: &[] }),
        background: Some(Args { fixed: &["-p"], edit: &["--mode", "accept-edits"] }),
        ..PASTE_ONLY
    },
    AgentRow {
        name: "gemini", label: "Gemini CLI", programs: &["gemini"], helper: true,
        window: Some(Args { fixed: &["-i"], edit: &[] }),
        background: Some(Args { fixed: &["-p"], edit: &["--approval-mode", "auto_edit"] }),
        ..PASTE_ONLY
    },
    AgentRow {
        name: "opencode", label: "OpenCode", programs: &["opencode"], helper: true,
        window: Some(Args { fixed: &["--prompt"], edit: &[] }),
        ..PASTE_ONLY
    },
    AgentRow {
        name: "aider", label: "Aider", programs: &["aider"], helper: true,
        // `--message` does the task and ends: there is no "start with this task and stay open"
        background: Some(Args { fixed: &["--message"], edit: &[] }),
        ..PASTE_ONLY
    },
    AgentRow { name: "hermes", label: "Hermes", helper: true, ..PASTE_ONLY },
    AgentRow { name: "cursor", label: "Cursor", ..PASTE_ONLY },
    AgentRow { name: "windsurf", label: "Windsurf", ..PASTE_ONLY },
    AgentRow { name: "trae", label: "Trae", ..PASTE_ONLY },
];

/// The row whose name is exactly `word` (lowercase).
pub fn named(word: &str) -> Option<&'static AgentRow> {
    AGENTS.iter().find(|a| a.name == word || a.also.contains(&word))
}

/// The coding agents NEXUS can be told to give work to.
pub fn is_agent_name(word: &str) -> bool {
    named(word).is_some()
}

/// How a task reaches an agent on this computer, for the Command Hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskWay {
    /// Opens in a window and starts.
    Window,
    /// Runs without a window.
    Background,
    /// Only the clipboard.
    Paste,
    /// It could take tasks, but its command-line program is not on this computer.
    ProgramMissing,
}

pub fn task_way(name: &str, program_found: bool) -> TaskWay {
    match named(name) {
        Some(a) if !a.programs.is_empty() && !program_found => TaskWay::ProgramMissing,
        Some(a) if a.window.is_some() => TaskWay::Window,
        Some(a) if a.helper || a.background.is_some() => TaskWay::Background,
        _ => TaskWay::Paste,
    }
}

/// Options that switch off an agent's own checks. Nothing started from a spoken sentence may carry one.
pub const BYPASS_FLAGS: &[&str] = &[
    "--dangerously-skip-permissions",
    "--allow-dangerously-skip-permissions",
    "--dangerously-bypass-approvals-and-sandbox",
    "--dangerously-bypass-hook-trust",
    "--yolo",
    "--full-auto",
    "--auto",
    "--auto-approve",
    "--skip-trust",
    "--yes-always",
    "--no-sandbox",
    "-y",
    // values
    "bypassPermissions",
    "dontAsk",
    "danger-full-access",
    "never",
    "yolo",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_agent_is_started_with_its_checks_off() {
        for a in AGENTS {
            for args in a.window.iter().chain(a.background.iter()) {
                for arg in args.fixed.iter().chain(args.edit) {
                    assert!(!BYPASS_FLAGS.contains(arg), "{} {arg}", a.name);
                }
            }
            // in a window the agent asks for itself, so nothing is allowed for it beforehand
            assert!(a.window.as_ref().is_none_or(|w| w.edit.is_empty()), "{}", a.name);
        }
    }

    #[test]
    fn names_are_unique_and_programs_match_the_ways() {
        for (i, a) in AGENTS.iter().enumerate() {
            assert!(!a.name.is_empty() && !a.label.is_empty());
            assert!(AGENTS[..i].iter().all(|b| b.name != a.name && !b.also.contains(&a.name)), "{}", a.name);
            assert_eq!(a.window.is_some() || a.background.is_some(), !a.programs.is_empty(), "{}", a.name);
        }
        assert_eq!(named("agy").map(|a| a.name), Some("antigravity"));
        assert!(!is_agent_name("unsure") && !is_agent_name(""));
    }

    #[test]
    fn the_command_hub_says_how_a_task_arrives() {
        assert_eq!(task_way("claude", true), TaskWay::Window);
        assert_eq!(task_way("antigravity", false), TaskWay::ProgramMissing);
        assert_eq!(task_way("aider", true), TaskWay::Background);
        assert_eq!(task_way("cursor", false), TaskWay::Paste);
        assert_eq!(task_way("kiro", true), TaskWay::Paste);
    }
}
