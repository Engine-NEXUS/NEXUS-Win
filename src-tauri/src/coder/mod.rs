//! Coder: which project the user is working on ("run this on localhost"), which coding agents there are, and starting
//! one of them with a task. The conversation around a task is in `agent_task`.

pub mod agents;
pub mod grounding;
pub mod project;
pub mod registry;
pub mod start;

pub use agents::build_autonomous_prompt;
pub use grounding::{detect_active_project, launch_localhost};
pub use registry::is_agent_name;
