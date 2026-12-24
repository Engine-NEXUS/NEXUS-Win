//! "Give Claude this task": what the task is, which project it belongs to, opening the agent, and saying only what
//! was seen (plan 266, phase 4).
//!
//! The agent opens in a window of its own and starts by itself. Its safety questions stay with the user: NEXUS answers
//! none of them and presses no key in that window. The names and programs are in `coder::registry`, the start itself in
//! `coder::start`, the folders in `coder::project`.

use crate::agent_hooks::Agent;
use crate::coder::project::{self, Project, Which};
use crate::coder::registry::{named, task_way, AgentRow, TaskWay};
use crate::coder::start;
use crate::memcore::offer::{self, Offer, Reply};
use crate::orchestrator::{install_new_request, say_and_finish, ProcessResult, Subsystem};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};

/// How long an agent may take to report that it began before NEXUS says that it cannot see it.
const START_REPORT_MS: u64 = 10_000;

// ─── What the sentence says (pure) ───────────────────────────────────────────────────────────────────────────────

/// "..., and do it in the background": the task without these words, and whether they were there. "Play music in the
/// background" is part of a task and stays.
fn split_background(task: &str, said: &str) -> (String, bool) {
    static AT_END: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)(?:\s*,|(?:\s*,)?\s+(?:and |but )?(?:do|run) (?:it|this|that)|(?:\s*,)?\s+but)\s+in the background[.!]?$").expect("background at the end")
    });
    let in_front = said.trim().to_lowercase().replace("nexus, ", "").replace("nexus ", "").starts_with("in the background");
    match AT_END.find(task) {
        Some(m) => (task[..m.start()].trim().to_string(), true),
        None if task.trim().eq_ignore_ascii_case("in the background") => (String::new(), true),
        None => (task.trim().to_string(), in_front),
    }
}

/// "Give Claude this task", "send this to Codex": the user points at something. "Give Claude a task" does not.
fn points_at_something(said: &str) -> bool {
    said.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .any(|w| matches!(w.as_str(), "this" | "that" | "it" | "these" | "selected" | "selection" | "copied" | "clipboard" | "following"))
}

/// Text that may be handed over as a task without having been spoken. A single word could be a password.
fn usable(text: &str, least_words: usize) -> Option<String> {
    let t = text.trim();
    (t.split_whitespace().count() >= least_words && t.chars().count() <= start::MAX_TASK_CHARS).then(|| t.to_string())
}

/// The first words of a text, to say them.
fn beginning(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let first = words[..words.len().min(8)].join(" ");
    let cut: String = first.chars().take(70).collect();
    if words.len() > 8 || cut.len() < first.len() { format!("{cut} ...") } else { cut }
}

fn project_question(last: Option<&Project>) -> String {
    match last {
        Some(p) => format!("Which project, sir? The last one was {}. Say yes, or another name.", p.name),
        None => "Which project, sir? Say the name of its folder.".to_string(),
    }
}

fn no_such_project(name: &str) -> String {
    let what = if name.is_empty() { "that project".to_string() } else { format!("a project folder called {name}") };
    format!("I can't find {what}, sir.")
}

fn opening_line(row: &AgentRow, project: &str, connected: bool, from_selection: Option<&str>) -> String {
    let with = from_selection.map_or(String::new(), |t| format!(" with the text you selected: {}", beginning(t)));
    let end = if with.ends_with(['.', '!', '?']) { "" } else { "." };
    let blind = if connected { "" } else { " It isn't connected to me, so I won't know when it finishes." };
    format!("Opening {} in {project}, sir{with}{end}{blind}", row.label)
}

/// What was seen after the window opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// The agent reported that it is working in this folder.
    Working,
    /// Its window closed again.
    Closed,
    /// It is open and has reported nothing.
    Silent,
}

/// What to say about it. `None` = nothing: the user sees the window, and an agent that never reports proves nothing.
fn after_opening(row: &AgentRow, seen: Seen, connected: bool, signed_in: Option<bool>) -> Option<String> {
    let label = row.label;
    match (seen, signed_in) {
        (Seen::Working, _) => None,
        (_, Some(false)) => Some(format!("{label} isn't signed in, sir. Sign in to it once, then give me the task again.")),
        (Seen::Closed, _) => Some(format!("{label} closed again right away, sir. The task was not started.")),
        (Seen::Silent, _) if connected => Some(format!(
            "{label} is open, but I can't see that it started, sir. It may be asking you something in its window, such as whether to trust the folder."
        )),
        (Seen::Silent, _) => None,
    }
}

fn not_found_line(row: &AgentRow) -> String {
    format!("I can't find the {} command line program on this laptop, sir, so nothing was started.", row.label)
}

// ─── The turn ────────────────────────────────────────────────────────────────────────────────────────────────────

/// Work that is ready except for its project.
struct Work {
    row: &'static AgentRow,
    task: String,
    background: bool,
    selected: bool,
}

type Turn = Result<ProcessResult, String>;

fn say<R: Runtime>(app: &AppHandle<R>, line: String) -> Turn {
    let (request_id, _) = install_new_request(Subsystem::LocalCommand);
    say_and_finish(app, request_id, line)
}

/// "Give Claude this task ...". `said` is the whole sentence.
pub(crate) async fn run<R: Runtime>(app: AppHandle<R>, agent: String, task: String, said: &str) -> Turn {
    if agent == "unsure" {
        offer::set(Offer::CodingAgent { prompt: task }, true);
        return say(&app, "Did you mean Claude, sir?".into());
    }
    let Some(row) = named(&agent) else {
        return say(&app, "I don't know that agent, sir, so nothing was started.".into());
    };
    // before any question: an agent that is not here needs none
    if !row.programs.is_empty() && start::program(row).is_none() {
        return say(&app, not_found_line(row));
    }
    let (task, background) = split_background(&task, said);
    if !task.is_empty() {
        return with_task(&app, Work { row, task, background, selected: false }).await;
    }
    if points_at_something(said) {
        if let Some(text) = selected_text().await.and_then(|t| usable(&t, 2)) {
            return with_task(&app, Work { row, task: text, background, selected: true }).await;
        }
        // copied text can be old: read the beginning back first
        let copied = arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok().and_then(|t| usable(&t, 4));
        if let Some(text) = copied {
            let line = format!("You copied a text that begins: {} Shall I give that to {}, sir?", beginning(&text), row.label);
            offer::set(Offer::AgentCopied { agent, text, background }, true);
            return say(&app, line);
        }
    }
    offer::set(Offer::AgentTask { agent, background }, true);
    say(&app, format!("What should {} do, sir?", row.label))
}

/// The answer to one of the three questions above and below. `None` = it is no answer but the next command.
pub(crate) async fn answered<R: Runtime>(app: &AppHandle<R>, asked: Offer, reply: Reply, text: &str) -> Option<Turn> {
    let nexus_does = |t: &str| {
        crate::intent_parser::parse_deterministic(t).is_some() || !matches!(crate::unmatched::classify(t), crate::unmatched::Unmatched::Talk)
    };
    let nothing = || Some(say(app, "Understood, sir. I haven't started anything.".into()));
    if matches!(reply, Reply::No | Reply::Later) {
        offer::clear();
        return nothing();
    }
    let words = text.split_whitespace().count();
    match asked {
        Offer::AgentTask { agent, background } => {
            let row = named(&agent)?;
            if words >= 2 && reply != Reply::Yes && crate::agent_request::is_a_task(text, nexus_does) {
                offer::clear();
                let (task, bg) = split_background(text, "");
                return Some(with_task(app, Work { row, task, background: background || bg, selected: false }).await);
            }
            // "yes", or one unclear word
            let unclear = reply == Reply::Yes || (words < 2 && !nexus_does(text));
            (unclear && offer::reask_once()).then(|| say(app, format!("What should {} do, sir?", row.label)))
        }
        Offer::AgentCopied { agent, text: copied, background } => {
            let row = named(&agent)?;
            let task = match reply {
                Reply::Yes => copied,
                _ if words >= 2 && crate::agent_request::is_a_task(text, nexus_does) => text.trim().to_string(),
                _ => return None,
            };
            offer::clear();
            Some(with_task(app, Work { row, task, background, selected: false }).await)
        }
        Offer::AgentProject { agent, task, background, last } => {
            let work = Work { row: named(&agent)?, task, background, selected: false };
            if reply == Reply::Yes {
                return match last {
                    Some(p) => {
                        offer::clear();
                        Some(open(app, work, p).await)
                    }
                    None => offer::reask_once().then(|| say(app, project_question(None))),
                };
            }
            let name = project::answered(text);
            if let Some(p) = project::called(&name, &recent(app), &project::roots()) {
                offer::clear();
                return Some(open(app, work, p).await);
            }
            if words > 6 || nexus_does(text) {
                return None;
            }
            if offer::reask_once() {
                return Some(say(app, format!("{} Say another name, or open it in your editor and ask me again.", no_such_project(&name))));
            }
            offer::clear();
            Some(say(app, format!("{} Nothing was started.", no_such_project(&name))))
        }
        _ => None,
    }
}

fn recent<R: Runtime>(app: &AppHandle<R>) -> Vec<Project> {
    app.path().app_data_dir().map(|d| project::recent(&d)).unwrap_or_default()
}

/// The task is known: find the project, or ask.
async fn with_task<R: Runtime>(app: &AppHandle<R>, work: Work) -> Turn {
    if work.task.chars().count() > start::MAX_TASK_CHARS {
        return say(app, "That text is too long to hand over, sir. Save it as a file in the project and tell the agent to read it.".into());
    }
    if work.row.programs.is_empty() && !work.row.helper {
        return paste(app, &work);
    }
    let recent = recent(app);
    match project::of_task(&work.task, project::in_front(&recent), &recent, &project::roots()) {
        Which::This(p) => open(app, work, p).await,
        Which::Ask(missing) => {
            let last = recent.into_iter().next();
            let line = format!("{}{}", missing.map_or(String::new(), |n| no_such_project(&n) + " "), project_question(last.as_ref()));
            offer::set(Offer::AgentProject { agent: work.row.name.into(), task: work.task, background: work.background, last }, true);
            say(app, line)
        }
    }
}

/// An editor without a command line that takes a task: the clipboard, and saying so.
fn paste<R: Runtime>(app: &AppHandle<R>, work: &Work) -> Turn {
    let line = match arboard::Clipboard::new().and_then(|mut c| c.set_text(work.task.clone())) {
        Ok(()) => format!("I can't hand tasks to {} directly, sir. I copied the task, so you can paste it there.", work.row.label),
        Err(e) => {
            tracing::warn!("[AGENT-TASK] clipboard: {e}");
            format!("I can't hand tasks to {} directly, sir, and I couldn't copy the task either.", work.row.label)
        }
    };
    say(app, line)
}

fn is_connected(row: &AgentRow) -> bool {
    Agent::from_name(row.name).is_some_and(crate::watch_runner::is_hooked)
}

/// Everything is known: open it.
async fn open<R: Runtime>(app: &AppHandle<R>, work: Work, project: Project) -> Turn {
    let Work { row, task, background, selected } = work;
    if background || row.window.is_none() {
        return open_in_background(app, row, task, project).await;
    }
    let Some(program) = start::program(row) else {
        return say(app, not_found_line(row));
    };
    let connected = is_connected(row);
    let since = crate::agent_hooks::now_ms();
    let (dir, text, exe) = (project.path.clone(), task.clone(), program.clone());
    let child = tauri::async_runtime::spawn_blocking(move || start::in_window(row, &exe, &text, &dir)).await.map_err(|e| e.to_string()).and_then(|r| r);
    let child = match child {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("[AGENT-TASK] {} did not start: {e}", row.name);
            return say(app, format!("I couldn't start {}, sir. Nothing is running. The details are in my log.", row.label));
        }
    };
    println!("[AGENT-TASK] {} opened in {} (pid {}, {} characters)", row.name, project.name, child.id(), task.chars().count());
    if let Ok(d) = app.path().app_data_dir() {
        project::remember(&d, &project);
    }
    let line = opening_line(row, &project.name, connected, selected.then_some(task.as_str()));
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let seen = watch_start(row, child, project.path, since, START_REPORT_MS).await;
        let signed_in = if seen == Seen::Working { None } else { ask_signed_in(row, program).await };
        println!("[AGENT-TASK] {}: {seen:?} connected={connected} signed_in={signed_in:?}", row.name);
        if let Some(line) = after_opening(row, seen, connected, signed_in) {
            crate::proactive_policy::submit(&app2, format!("agent_task_{since}"), line, crate::google::types::AlertUrgency::High);
        }
    });
    say(app, line)
}

async fn ask_signed_in(row: &'static AgentRow, program: PathBuf) -> Option<bool> {
    tauri::async_runtime::spawn_blocking(move || start::signed_in(row, &program)).await.ok().flatten()
}

/// Look for the agent's own report that it began in `dir`, up to `limit_ms`.
async fn watch_start(row: &AgentRow, mut child: std::process::Child, dir: PathBuf, since: u64, limit_ms: u64) -> Seen {
    let mut waited = 0;
    loop {
        if crate::agent_monitor::reported_in(row.name, &dir, since) {
            return Seen::Working;
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Seen::Closed;
        }
        if waited >= limit_ms {
            return Seen::Silent;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        waited += 250;
    }
}

/// "In the background", and agents that have no window to open: the helper, which also tells the end, else the
/// agent's own background mode.
async fn open_in_background<R: Runtime>(app: &AppHandle<R>, row: &'static AgentRow, task: String, project: Project) -> Turn {
    let label = row.label;
    let failed = || format!("I couldn't start {label}, sir. Nothing is running. The details are in my log.");
    let data = app.path().app_data_dir().ok();
    let started = if row.helper && crate::agent_watch::sidecar_unavailable_reason().is_none() {
        // the helper types some tasks into a terminal, where a line break would send the first line alone
        let one_line = task.split_whitespace().collect::<Vec<_>>().join(" ");
        crate::agent_watch::start_watch(app.clone(), row.name.into(), Some(project.path.to_string_lossy().into_owned()), Some(start::safe_task(&one_line)))
            .await
            .map(|_| format!("{label} is working on it in {} in the background, sir. I'll tell you when it's done.", project.name))
    } else if let Some(program) = start::program(row).filter(|_| row.background.is_some()) {
        let preset = data.as_deref().map(|d| crate::action_kernel::policy::load(d).agent_approval).unwrap_or_default();
        let may_edit = crate::action_kernel::policy::safe_agent_preset(&preset) != "readonly";
        let end = if is_connected(row) { "I'll tell you when it's done." } else { "It isn't connected to me, so I won't know when it finishes." };
        start::in_background(row, &program, &task, &project.path, may_edit)
            .map(|_| format!("I started {label} in {} in the background, sir. {end}", project.name))
    } else {
        Err("neither the helper nor a program for it is on this computer".to_string())
    };
    match started {
        Ok(line) => {
            if let Some(d) = &data {
                project::remember(d, &project);
            }
            say(app, line)
        }
        Err(e) => {
            tracing::warn!("[AGENT-TASK] {} in the background: {e}", row.name);
            say(app, failed())
        }
    }
}

/// The text marked in the window in front. Never from a password field.
async fn selected_text() -> Option<String> {
    #[cfg(windows)]
    {
        let read = tauri::async_runtime::spawn_blocking(crate::desktop_native::selected_text);
        tokio::time::timeout(Duration::from_millis(1_200), read).await.ok()?.ok()?
    }
    #[cfg(not(windows))]
    None
}

// ─── The Command Hub ─────────────────────────────────────────────────────────────────────────────────────────────

/// How a task reaches `name` on this computer.
pub(crate) fn way(name: &str) -> TaskWay {
    task_way(name, named(name).is_some_and(|r| start::program(r).is_some()))
}

/// "Test" next to an agent: open it in an empty folder with a harmless task and say what was seen.
#[tauri::command]
pub async fn agent_task_test<R: Runtime>(app: AppHandle<R>, agent: String) -> Result<String, String> {
    let row = named(&agent).filter(|r| r.window.is_some()).ok_or("This agent can't be opened with a task.")?;
    let program = start::program(row).ok_or_else(|| format!("The {} command line program is not on this computer.", row.label))?;
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("agent-test");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let since = crate::agent_hooks::now_ms();
    let child = start::in_window(row, &program, "Reply with the single word: ready. Do not change any files.", &dir)
        .map_err(|e| format!("{} did not start: {e}", row.label))?;
    let seen = watch_start(row, child, dir, since, 2 * START_REPORT_MS).await;
    let signed_in = ask_signed_in(row, program).await;
    Ok(test_result(row, seen, is_connected(row), signed_in))
}

fn test_result(row: &AgentRow, seen: Seen, connected: bool, signed_in: Option<bool>) -> String {
    let label = row.label;
    let what = match (seen, connected) {
        (Seen::Working, _) => format!("{label} opened, took the task and reported back."),
        (Seen::Closed, _) => format!("{label} opened and closed again."),
        (Seen::Silent, true) => format!("{label} opened, but has not reported. Look at its window: it may be asking whether to trust the folder."),
        (Seen::Silent, false) => format!("{label} opened. It is not connected, so its window has to show whether it took the task."),
    };
    match signed_in {
        Some(false) => format!("{what} It is not signed in."),
        Some(true) | None => what,
    }
}

/// `a` and `b` are the same folder, however an agent writes it.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| p.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/").trim_end_matches('/').to_lowercase();
    key(a) == key(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude() -> &'static AgentRow {
        named("claude").unwrap()
    }

    #[test]
    fn in_the_background_is_an_order_only_where_it_is_not_part_of_the_task() {
        for (task, rest) in [
            ("fix the login bug, in the background", "fix the login bug"), ("fix the login bug and do it in the background", "fix the login bug"),
            ("fix the login bug, but in the background.", "fix the login bug"), ("fix the bug, and run this in the background", "fix the bug"),
            ("in the background", ""),
        ] {
            assert_eq!(split_background(task, "ask claude"), (rest.to_string(), true), "{task}");
        }
        for task in ["add a setting to play music in the background", "make the header blue in the background"] {
            assert_eq!(split_background(task, "ask claude"), (task.to_string(), false), "{task}");
        }
        assert_eq!(split_background("fix it", "In the background, ask Claude to fix it"), ("fix it".into(), true));
    }

    #[test]
    fn this_task_looks_for_a_text_and_a_task_does_not() {
        for s in ["give claude this task", "send this to codex", "Give Claude the selected text.", "hand it to claude"] {
            assert!(points_at_something(s), "{s}");
        }
        for s in ["give claude a task", "ask claude", "I have a task for codex"] {
            assert!(!points_at_something(s), "{s}");
        }
    }

    #[test]
    fn a_task_that_begins_like_a_no_is_still_a_task() {
        use crate::memcore::offer::classify_for;
        let asked = Offer::AgentTask { agent: "claude".into(), background: false };
        for t in ["No, fix the header instead", "stop using var in the login file", "cancel the old request in the api client", "remove the later button"] {
            assert_eq!(classify_for(&asked, t), Reply::Other, "{t}");
            assert!(crate::agent_request::is_a_task(t, |_| false), "{t}");
        }
        for t in ["no", "never mind", "cancel that", "not now"] {
            assert!(matches!(classify_for(&asked, t), Reply::No | Reply::Later), "{t}");
        }
    }

    #[test]
    fn a_copied_password_is_neither_used_nor_read_out() {
        assert_eq!(usable("hunter2", 4), None);
        assert_eq!(usable("my secret pass", 4), None);
        assert_eq!(usable("  fix the login bug ", 4).as_deref(), Some("fix the login bug"));
        assert_eq!(usable(&"word ".repeat(3_000), 4), None);
        assert_eq!(beginning("fix the login bug"), "fix the login bug");
        assert_eq!(beginning("one two three four five six seven eight nine"), "one two three four five six seven eight ...");
        assert_eq!(beginning(&"ü".repeat(200)), format!("{} ...", "ü".repeat(70)));
    }

    #[test]
    fn nothing_is_claimed_that_was_not_seen() {
        let line = opening_line(claude(), "zync", true, None);
        assert_eq!(line, "Opening Claude Code in zync, sir.");
        assert!(opening_line(claude(), "zync", false, None).ends_with("I won't know when it finishes."));
        assert_eq!(opening_line(claude(), "zync", true, Some("fix the bug")), "Opening Claude Code in zync, sir with the text you selected: fix the bug.");
        assert_eq!(after_opening(claude(), Seen::Working, true, None), None);
        assert!(after_opening(claude(), Seen::Silent, true, Some(true)).unwrap().contains("can't see that it started"));
        // silence of an agent that never reports says nothing
        assert_eq!(after_opening(claude(), Seen::Silent, false, None), None);
        assert!(after_opening(claude(), Seen::Silent, false, Some(false)).unwrap().contains("isn't signed in"));
        assert!(after_opening(claude(), Seen::Closed, false, Some(true)).unwrap().contains("not started"));
        for seen in [Seen::Closed, Seen::Silent] {
            assert!(!test_result(claude(), seen, true, Some(false)).contains("took the task"));
        }
    }

    #[test]
    fn the_question_for_the_project_offers_the_last_one() {
        let p = Project { name: "zync".into(), path: "/x/zync".into() };
        assert_eq!(project_question(Some(&p)), "Which project, sir? The last one was zync. Say yes, or another name.");
        assert!(!project_question(None).contains("last"));
    }

    #[test]
    fn a_folder_is_recognised_however_it_is_written() {
        assert!(same_folder(Path::new(r"D:\work\Zync"), Path::new("d:/work/zync/")));
        assert!(same_folder(Path::new(r"\\?\D:\work\zync"), Path::new(r"D:\work\zync")));
        assert!(!same_folder(Path::new("/work/zync"), Path::new("/work/zync2")));
    }

    #[test]
    fn the_answer_to_what_should_it_do_is_work_and_never_a_shutdown() {
        use crate::agent_request::is_a_task;
        let nexus = |t: &str| {
            crate::intent_parser::parse_deterministic(t).is_some() || !matches!(crate::unmatched::classify(t), crate::unmatched::Unmatched::Talk)
        };
        for t in ["fix the login bug", "Write the tests for the parser", "the login page is broken when the name is empty", "run the tests in the project"] {
            assert!(is_a_task(t, nexus), "{t}");
        }
        for t in ["shut down the laptop", "what's the time", "who won the game yesterday", "open chrome", "ask codex to fix the login bug", "fix the bug and then shut down the laptop", ""] {
            assert!(!is_a_task(t, nexus), "{t}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_window_that_closes_at_once_is_noticed_and_an_open_one_is_only_silent() {
        let dir = std::env::temp_dir();
        let run = |s: &str| std::process::Command::new("sleep").arg(s).spawn().unwrap();
        let now = crate::agent_hooks::now_ms();
        assert_eq!(watch_start(claude(), run("0"), dir.clone(), now, 3_000).await, Seen::Closed);
        assert_eq!(watch_start(claude(), run("2"), dir, now, 500).await, Seen::Silent);
    }
}
