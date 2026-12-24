//! The project blueprint shown in the sidebar for "plan and create ...". It is NOT put around a task for an agent: that
//! gets the user's own words (`agent_task`).

use super::grounding::ProjectContext;

/// Build a rigorous, fully-specified engineering prompt for autonomous coding agents.
pub fn build_autonomous_prompt(
    task_goal: &str,
    project_context: Option<&ProjectContext>,
) -> String {
    let project_info = match project_context {
        Some(ctx) => format!(
            "Target Project: {} ({:?})\nProject Type: {:?}\nDev Command: {}\n",
            ctx.name, ctx.path, ctx.project_type, ctx.dev_command
        ),
        None => "Target Project: Current Workspace\n".to_string(),
    };

    format!(
r#"# Autonomous Engineering Objective: {}

## Context & Workspace
{}
## Core Requirements & Constraints
1. Quality System & Integrity: Preserve all existing functionality, verify with compiler and test suite, avoid regressions.
2. Architecture & Design: Keep code modular, type-safe, and cleanly separated into cohesive files.
3. Verification: Add exhaustive unit tests and mutation checks for any new branches or logic.

## Execution Plan
1. Research & Analysis: Review relevant existing modules, dependencies, and patterns.
2. Implementation: Build requested features step-by-step.
3. Validation: Run cargo test, linters, or appropriate test harness to ensure clean pass.
"#,
        task_goal, project_info
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_autonomous_prompt() {
        let prompt = build_autonomous_prompt("Build REST API", None);
        assert!(prompt.contains("Autonomous Engineering Objective: Build REST API"));
        assert!(prompt.contains("Quality System & Integrity"));
    }
}
