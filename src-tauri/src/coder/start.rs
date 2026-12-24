//! Start a coding agent with a task: the program, its arguments and the folder, each on its own. No shell command is
//! ever put together from what was said, so quotes, `&` or `;` in a task stay text.

use super::registry::{AgentRow, Args, BYPASS_FLAGS};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// Longest task that is handed over. Windows allows 8,191 characters for a program behind a `.cmd` file.
pub const MAX_TASK_CHARS: usize = 6_000;

/// The first of `names` that is a program in one of `dirs`. Only absolute folders count: a program with the right name
/// in the current folder must never be started. Pure over `is_file`.
pub fn find_in(names: &[&str], dirs: &[PathBuf], exts: &[&str], is_file: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    dirs.iter()
        .filter(|d| d.is_absolute())
        .flat_map(|d| names.iter().flat_map(move |n| exts.iter().map(move |e| d.join(format!("{n}{e}")))))
        .find(|p| is_file(p))
}

/// Where the agent's program is on this computer. The installers' own folders come after PATH: PATH may be older than
/// the installation, because NEXUS starts with Windows.
pub fn program(agent: &AgentRow) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let under = |var: &str, rel: &[&str]| std::env::var_os(var).map(|b| rel.iter().fold(PathBuf::from(b), |p, r| p.join(r)));
    dirs.extend(under(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, &[".local", "bin"]));
    dirs.extend(under("APPDATA", &["npm"]));
    dirs.extend(under("LOCALAPPDATA", &["agy", "bin"]));
    // the extension-less file npm puts next to `claude.cmd` is a Unix script
    let exts: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    // symlink_metadata: Windows' "app execution aliases" cannot be opened like a file, but they start
    find_in(agent.programs, &dirs, exts, |p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
}

/// The task as the agent gets it: the user's words, except that a text starting like an option, a slash command or a
/// shell line gets a word in front.
pub fn safe_task(task: &str) -> String {
    let task = task.trim();
    if task.starts_with(['-', '/', '!']) { format!("Task: {task}") } else { task.to_string() }
}

fn command_for(agent: &AgentRow, args: &Args, may_edit: bool, program: &Path, task: &str, dir: &Path) -> Result<Command, String> {
    let options: Vec<&str> = args.edit.iter().filter(|_| may_edit).chain(args.fixed).copied().collect();
    // a change to the table must never be able to start an agent with its checks off
    if options.iter().any(|o| BYPASS_FLAGS.contains(o)) {
        return Err(format!("I won't start {} with its safety checks switched off", agent.label));
    }
    let mut task = safe_task(task);
    if task.is_empty() || task.chars().count() > MAX_TASK_CHARS || task.contains('\0') {
        return Err("The task is empty or too long to hand over".into());
    }
    // `.cmd` files cannot take a line break as part of an argument
    if program.extension().is_some_and(|e| e.eq_ignore_ascii_case(OsStr::new("cmd")) || e.eq_ignore_ascii_case(OsStr::new("bat"))) {
        task = task.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let mut cmd = Command::new(program);
    cmd.args(options).arg(task).current_dir(dir);
    Ok(cmd)
}

/// Open the agent in a window of its own, already working on `task`.
pub fn in_window(agent: &AgentRow, program: &Path, task: &str, dir: &Path) -> Result<Child, String> {
    let args = agent.window.as_ref().ok_or_else(|| format!("{} can't be started with a task", agent.label))?;
    let cmd = command_for(agent, args, false, program, task, dir)?;
    spawn_in_new_console(cmd)
}

/// Start it without a window. `may_edit` = file changes in the project need no separate yes.
pub fn in_background(agent: &AgentRow, program: &Path, task: &str, dir: &Path, may_edit: bool) -> Result<Child, String> {
    use std::process::Stdio;
    let args = agent.background.as_ref().ok_or_else(|| format!("{} can't work in the background", agent.label))?;
    let mut cmd = command_for(agent, args, may_edit, program, task, dir)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // an open input that nobody writes to makes some of them wait for more text
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map_err(|e| e.to_string())
}

/// NEXUS points its own standard output at its log file (`lib.rs`). A child inherits that, and would write its screen
/// into the log and find no keyboard. With no handles to inherit Windows gives it those of its new window.
#[cfg(windows)]
fn spawn_in_new_console(mut cmd: Command) -> Result<Child, String> {
    use std::os::windows::process::CommandExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(id: u32) -> isize;
        fn SetStdHandle(id: u32, handle: isize) -> i32;
    }
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const IDS: [u32; 3] = [0xFFFF_FFF6, 0xFFFF_FFF5, 0xFFFF_FFF4]; // input, output, error
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    cmd.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
    // SAFETY: only this process's three handle slots are read, emptied and put back; no handle is closed. A line
    // another thread prints in between is lost, nothing else.
    let before = IDS.map(|id| unsafe { GetStdHandle(id) });
    IDS.iter().for_each(|id| unsafe {
        SetStdHandle(*id, 0);
    });
    let child = cmd.spawn();
    IDS.iter().zip(before).for_each(|(id, h)| unsafe {
        SetStdHandle(*id, h);
    });
    child.map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn spawn_in_new_console(_cmd: Command) -> Result<Child, String> {
    Err("opening an agent in a window works only on Windows so far".into())
}

/// Ask the agent's own program whether the user is signed in. `None` = it has no such question, or gave no answer.
pub fn signed_in(agent: &AgentRow, program: &Path) -> Option<bool> {
    use std::process::Stdio;
    let mut child = crate::no_window::command(program)
        .args(agent.signed_in?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..100 {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.success()),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => return None,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[cfg(test)]
mod tests {
    use super::super::registry::named;
    use super::*;

    fn argv(name: &str, background: bool, may_edit: bool, program: &str, task: &str) -> Vec<String> {
        let a = named(name).unwrap();
        let args = if background { a.background.as_ref() } else { a.window.as_ref() }.unwrap();
        let c = command_for(a, args, may_edit, Path::new(program), task, Path::new("/p")).unwrap();
        assert_eq!(c.get_program(), program);
        assert_eq!(c.get_current_dir(), Some(Path::new("/p")));
        c.get_args().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn the_task_is_one_argument_whatever_is_in_it() {
        let task = "say \"hi\" & del *.*; $(id) `x` | more\nsecond line";
        assert_eq!(argv("claude", false, false, "/b/claude", task), [task]);
        assert_eq!(argv("codex", false, false, "/b/codex", task), [task]);
        assert_eq!(argv("antigravity", false, false, "/b/agy", task), ["-i", task]);
        assert_eq!(argv("opencode", false, false, "/b/opencode", task), ["--prompt", task]);
        // behind a .cmd file the line break becomes a space
        assert_eq!(argv("claude", false, false, "/b/claude.cmd", "a\r\n b"), ["a b"]);
    }

    #[test]
    fn a_task_cannot_become_an_option_or_a_command_of_the_agent() {
        for evil in ["--dangerously-skip-permissions fix it", "  -y do it", "/clear", "!del readme.md"] {
            assert_eq!(argv("claude", false, false, "/b/claude", evil), [format!("Task: {}", evil.trim())]);
        }
        assert_eq!(safe_task(" Fix the login bug "), "Fix the login bug");
    }

    #[test]
    fn the_background_way_may_edit_unless_the_policy_says_read_only() {
        assert_eq!(argv("claude", true, true, "/b/claude", "fix it"), ["--permission-mode", "acceptEdits", "-p", "fix it"]);
        assert_eq!(argv("claude", true, false, "/b/claude", "fix it"), ["-p", "fix it"]);
        assert_eq!(argv("codex", true, true, "/b/codex", "fix it"), ["exec", "--sandbox", "workspace-write", "fix it"]);
        assert_eq!(argv("antigravity", true, true, "/b/agy", "fix it"), ["--mode", "accept-edits", "-p", "fix it"]);
    }

    #[test]
    fn empty_and_huge_tasks_are_refused() {
        let a = named("claude").unwrap();
        for t in [String::new(), "  ".into(), "x".repeat(MAX_TASK_CHARS + 1)] {
            assert!(command_for(a, a.window.as_ref().unwrap(), false, Path::new("/b/claude"), &t, Path::new("/p")).is_err());
        }
    }

    #[test]
    fn the_program_is_found_on_the_path_and_never_in_the_current_folder() {
        // "/one" is an absolute folder only on Unix; Windows wants the drive as well
        let abs = |p: &str| PathBuf::from(if cfg!(windows) { format!("C:{p}") } else { p.to_string() });
        let dirs = [PathBuf::from("."), PathBuf::from("bin"), abs("/one"), abs("/two")];
        let exts = [".exe", ".cmd"];
        let find = |there: &[PathBuf]| find_in(&["claude"], &dirs, &exts, |p| there.iter().any(|x| x == p));
        assert_eq!(find(&[abs("/two/claude.exe"), abs("/one/claude.cmd")]), Some(abs("/one/claude.cmd")));
        assert_eq!(find(&["./claude.exe".into(), "bin/claude.exe".into(), abs("/one/claude")]), None);
        assert_eq!(find_in(&[], &dirs, &exts, |_| true), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_real_program_gets_the_task_unchanged_in_the_folder_it_was_given() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nexus-agent-start-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("fake");
        std::fs::write(&exe, "#!/bin/sh\npwd > out\nprintf '%s\\n' \"$#\" \"$2\" >> out\nexit 3\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let task = "fix \"it\"; touch hacked & über";
        in_background(named("antigravity").unwrap(), &exe, task, &dir, false).unwrap().wait().unwrap();
        let out = std::fs::read_to_string(dir.join("out")).unwrap();
        assert_eq!(out, format!("{}\n2\n{task}\n", dir.canonicalize().unwrap().display()));
        assert!(!dir.join("hacked").exists());
        // asked in whatever folder NEXUS runs in, so this one writes nothing
        std::fs::write(&exe, "#!/bin/sh\nexit 3\n").unwrap();
        assert_eq!(signed_in(named("claude").unwrap(), &exe), Some(false));
        assert_eq!(signed_in(named("antigravity").unwrap(), &exe), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
