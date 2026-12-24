// Compiles only the actual pure lifecycle/power-worker helpers, not NEXUS or Tauri.
#[path = "../../src-tauri/src/agent_lifecycle.rs"]
pub mod agent_lifecycle;
#[path = "../../src-tauri/src/power_thread.rs"]
pub mod power_thread;
#[path = "../../src-tauri/src/pii_filter.rs"]
pub mod pii_filter;
#[path = "../../src-tauri/src/session_verdict.rs"]
pub mod session_verdict;
#[path = "../../src-tauri/src/agent_tracker.rs"]
pub mod agent_tracker;
#[path = "../../src-tauri/src/session_observer.rs"]
pub mod session_observer;
pub mod watch_runner { include!(concat!(env!("OUT_DIR"),"/watch_policy.rs")); }
pub mod hook_parser { include!(concat!(env!("OUT_DIR"),"/hook_parser.rs")); }
pub mod agent_hooks {
    pub use super::hook_parser::{Agent, ALL_AGENTS};
    pub fn now_ms() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }
}
// agent_link.rs keeps its "last seen" record in NEXUS's data folder; the offline tests have none (and use temp_dir).
pub mod app_dirs {
    pub fn nexus_data_dir() -> Option<std::path::PathBuf> { None }
}
// agent_link.rs also says how a task reaches each agent. Which programs exist is no part of these tests: always "Paste".
pub mod coder {
    pub mod registry {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
        #[serde(rename_all = "snake_case")]
        pub enum TaskWay { Window, Paste }
    }
}
pub mod agent_task {
    pub fn way(_: &str) -> crate::coder::registry::TaskWay { crate::coder::registry::TaskWay::Paste }
}
#[path = "../../src-tauri/src/agent_link.rs"]
pub mod agent_link;
// Boundary enums only; the actual countdown/observer/verdict/tracker policy is compiled above.
pub mod power_cmd {
    #[derive(Debug,Clone,Copy,PartialEq,Eq)]
    pub enum PowerKind{Shutdown,Restart,Sleep,Hibernate,Lock,SignOut}
    impl PowerKind{pub fn as_str(self)->&'static str{match self{Self::Shutdown=>"shutdown",Self::Restart=>"restart",Self::Sleep=>"sleep",Self::Hibernate=>"hibernate",Self::Lock=>"lock",Self::SignOut=>"signout"}}}
}
pub mod power_plan {
    #[derive(Debug,Clone,Copy,PartialEq,Eq)]
    pub enum WatchPowerMode{Off,Dry,On}
}
#[cfg(test)]
mod runtime_shim;
#[cfg(test)]
mod tests;
