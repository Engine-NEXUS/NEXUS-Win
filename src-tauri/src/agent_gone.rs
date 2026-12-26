//! An agent whose program is gone is no longer working.
//!
//! Agents report a start and a finish through their hooks. A program that is closed, killed or crashes reports nothing,
//! and three places then went on believing it: the island (15 minutes), the shared task lifecycle that keeps the laptop
//! awake (6 hours) and "is it still working?" for a shutdown plan (until NEXUS restarted). See docs/changes/283.
//!
//! A hook message comes from `curl`, which the agent started through a shell. While the message is open, the way back
//! from `curl` to the agent's own process can be read, and NEXUS keeps a handle on exactly that process: two windows of
//! one agent are told apart, and a leftover helper with the agent's name does not count. When the process cannot be
//! found nothing is concluded, and the old time limits apply.
//!
//! Gone is not finished: nothing here announces a completion or lets a shutdown go ahead.

use crate::agent_hooks::Agent;
use std::sync::OnceLock;

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

pub(crate) fn start(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

/// This session of `agent` is over without a finish: every tracker lets go of it.
fn session_closed(agent: Agent, session_id: &str, how: &str) {
    let now = crate::agent_hooks::now_ms();
    let others = crate::agent_monitor::drop_closed(agent, session_id, now);
    if !others {
        crate::agent_hooks::note_closed(agent, now);
    }
    // an agent that does not name its sessions is closed as a whole, but only when none of its sessions is left
    let whole_agent = session_id == crate::agent_monitor::UNNAMED_SESSION && !others;
    let dropped = APP.get().map_or(0, |app| crate::agent_lifecycle_runtime::session_closed(app, agent.name(), session_id, whole_agent));
    tracing::info!("[AGENT] {} session ended ({how}); {dropped} running task(s) dropped, others running: {others}", agent.name());
}

/// The agent said itself that the session is over (Claude Code and Codex: `SessionEnd`).
pub(crate) fn reported_end(query: &str, body: &str) {
    if let Some(ev) = crate::agent_monitor::parse(query, body).filter(|e| e.kind == crate::agent_monitor::Kind::End) {
        #[cfg(windows)]
        live::forget(ev.agent, &ev.session_id);
        session_closed(ev.agent, &ev.session_id, "reported by the agent");
    }
}

#[cfg(windows)]
pub(crate) use live::{note_sender, poll};

#[cfg(not(windows))]
pub(crate) fn note_sender(_: &std::net::TcpStream, _: &str, _: &str) {}
#[cfg(not(windows))]
pub(crate) fn poll(_: u64) {}

/// The decisions, without Windows.
#[cfg(any(windows, test))]
mod rules {
    /// A process is trusted to be the agent once it is still there this long after its message: a hook can be sent by a
    /// short-lived helper of the agent, whose end says nothing.
    pub const CONFIRM_MS: u64 = 3_000;
    /// The agent must be gone this long (it may restart itself for an update).
    pub const GONE_MS: u64 = 2_000;
    const MAX_HOPS: usize = 16;

    #[derive(Debug, Clone, PartialEq)]
    pub struct Proc {
        pub pid: u32,
        pub ppid: u32,
        /// lowercase program name
        pub name: String,
    }

    /// What stands between an agent and its hook message.
    fn is_shell(name: &str) -> bool {
        matches!(name, "curl.exe" | "cmd.exe" | "bash.exe" | "sh.exe" | "env.exe" | "powershell.exe" | "pwsh.exe" | "conhost.exe")
    }

    /// Runs agents that are scripts (Gemini CLI, Aider): the program name says nothing about the agent.
    fn is_script_host(name: &str) -> bool {
        matches!(name, "node.exe" | "bun.exe" | "deno.exe" | "python.exe" | "pythonw.exe")
    }

    /// The processes above `sender` that can be the agent, nearest first: every one that carries the agent's name, and a
    /// script host when it is the one that started the shell.
    pub fn candidates(agent: &str, sender: u32, procs: &[Proc]) -> Vec<u32> {
        let mut words: Vec<&str> = crate::session_observer::agent_words(agent).to_vec();
        if agent == "antigravity" {
            words.push("agy");
        }
        let find = |pid: u32| procs.iter().find(|p| p.pid == pid && pid != 0);
        let mut out = Vec::new();
        let mut seen = vec![sender];
        let mut at = find(sender).map_or(0, |p| p.ppid);
        let mut first = true;
        for _ in 0..MAX_HOPS {
            let Some(p) = find(at).filter(|p| !seen.contains(&p.pid)) else { break };
            seen.push(p.pid);
            if !is_shell(&p.name) {
                if words.iter().any(|w| p.name.contains(w)) || (first && is_script_host(&p.name)) {
                    out.push(p.pid);
                }
                first = false;
            }
            at = p.ppid;
        }
        out
    }

    pub trait Alive {
        fn alive(&self) -> bool;
    }

    /// One session and the process it runs in.
    pub struct Watch<P> {
        candidates: Vec<P>,
        bound_ms: u64,
        agent_at: Option<usize>,
        gone_since: Option<u64>,
    }

    impl<P: Alive> Watch<P> {
        pub fn new(candidates: Vec<P>, now: u64) -> Self {
            Watch { candidates, bound_ms: now, agent_at: None, gone_since: None }
        }

        /// The nearest candidate; it is what a later message of the same session is compared with.
        pub fn nearest(&self) -> Option<&P> {
            self.candidates.first()
        }

        /// True once, when the agent's process has been gone long enough.
        pub fn is_gone(&mut self, now: u64) -> bool {
            if self.candidates.is_empty() {
                return false;
            }
            let at = match self.agent_at {
                Some(at) => at,
                None if now.saturating_sub(self.bound_ms) < CONFIRM_MS => return false,
                // when all of them went at once the agent went with them
                None => *self.agent_at.insert(self.candidates.iter().position(|p| p.alive()).unwrap_or(0)),
            };
            if self.candidates[at].alive() {
                self.gone_since = None;
                return false;
            }
            now.saturating_sub(*self.gone_since.get_or_insert(now)) >= GONE_MS
        }
    }
}

/// The Windows side: who sent this message, and is that process still there.
#[cfg(windows)]
mod live {
    use super::rules::{candidates, Alive, Proc, Watch};
    use crate::agent_hooks::Agent;
    use crate::agent_monitor::Kind;
    use std::net::TcpStream;
    use std::sync::Mutex;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    const MAX_WATCHES: usize = 48;

    /// Holding the handle means the number can never point at another program.
    struct Process {
        pid: u32,
        handle: HANDLE,
    }

    impl Process {
        fn open(pid: u32) -> Option<Process> {
            // SAFETY: plain call; the handle is closed in Drop.
            unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok().map(|handle| Process { pid, handle })
        }
    }

    impl Alive for Process {
        fn alive(&self) -> bool {
            // SAFETY: the handle is open as long as self. 0 = the process has ended.
            unsafe { WaitForSingleObject(self.handle, 0) != 0 }
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: opened in `open`, closed once.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }

    struct Bound {
        agent: Agent,
        session: String,
        watch: Watch<Process>,
    }

    static BOUND: Mutex<Vec<Bound>> = Mutex::new(Vec::new());

    fn lock() -> std::sync::MutexGuard<'static, Vec<Bound>> {
        BOUND.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn processes() -> Vec<Proc> {
        let mut out = Vec::new();
        // SAFETY: the entry carries its own size, the snapshot handle is closed below.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).as_bool();
            while more {
                let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                out.push(Proc {
                    pid: e.th32ProcessID,
                    ppid: e.th32ParentProcessID,
                    name: String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase(),
                });
                more = Process32NextW(snap, &mut e).as_bool();
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetExtendedTcpTable(table: *mut u8, size: *mut u32, order: i32, family: u32, class: u32, reserved: u32) -> u32;
    }

    /// The process at the other end of a loopback connection.
    pub(super) fn peer_pid(stream: &TcpStream) -> Option<u32> {
        const AF_INET: u32 = 2;
        const TCP_TABLE_OWNER_PID_CONNECTIONS: u32 = 4;
        let theirs = stream.peer_addr().ok()?.port();
        let ours = stream.local_addr().ok()?.port();
        let mut size = 64 * 1024u32;
        for _ in 0..4 {
            let mut buf = vec![0u8; size as usize];
            // SAFETY: `size` is the length of `buf`; Windows writes at most that much and says when it needs more.
            let rc = unsafe { GetExtendedTcpTable(buf.as_mut_ptr(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
            if rc == 122 {
                size += 16 * 1024; // ERROR_INSUFFICIENT_BUFFER: the table grew
                continue;
            }
            if rc != 0 {
                return None;
            }
            return super::pid_in_table(&buf, theirs, ours);
        }
        None
    }

    /// Remember which program this message came from. Called while the sender is still waiting for its reply.
    pub(crate) fn note_sender(stream: &TcpStream, query: &str, body: &str) {
        let Some(ev) = crate::agent_monitor::parse(query, body) else { return };
        if matches!(ev.kind, Kind::Stop | Kind::End) {
            return;
        }
        // the way back is looked up when a turn starts (the session may have been resumed in another window), and when
        // nothing is known yet; not again for every tool call
        let known = lock()
            .iter()
            .any(|b| b.agent == ev.agent && b.session == ev.session_id && b.watch.nearest().is_some_and(|p| p.alive()));
        if known && ev.kind != Kind::Prompt {
            return;
        }
        let Some(sender) = peer_pid(stream) else { return };
        let found = candidates(ev.agent.name(), sender, &processes());
        let mut all = lock();
        let at = all.iter().position(|b| b.agent == ev.agent && b.session == ev.session_id);
        if let Some(at) = at {
            let same = all[at].watch.nearest().is_some_and(|p| p.alive() && found.first() == Some(&p.pid));
            if same {
                return;
            }
            all.remove(at);
        }
        let open: Vec<Process> = found.iter().filter_map(|pid| Process::open(*pid)).collect();
        if open.is_empty() {
            tracing::debug!("[AGENT] {}: the program behind this message was not found, only the time limits apply", ev.agent.name());
            return;
        }
        tracing::info!("[AGENT] {} session runs in process {} ({} candidate(s))", ev.agent.name(), open[0].pid, open.len());
        if all.len() >= MAX_WATCHES {
            all.remove(0);
        }
        all.push(Bound { agent: ev.agent, session: ev.session_id, watch: Watch::new(open, crate::agent_hooks::now_ms()) });
    }

    pub(super) fn forget(agent: Agent, session: &str) {
        lock().retain(|b| !(b.agent == agent && b.session == session));
    }

    /// Called about once a second: sessions whose program is gone are closed. One wait of zero length per session.
    pub(crate) fn poll(now: u64) {
        let gone: Vec<(Agent, String)> = {
            let mut all = lock();
            let mut gone = Vec::new();
            all.retain_mut(|b| {
                let over = b.watch.is_gone(now);
                if over {
                    gone.push((b.agent, std::mem::take(&mut b.session)));
                }
                !over
            });
            gone
        };
        for (agent, session) in gone {
            super::session_closed(agent, &session, "its program is gone");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_sender_of_a_loopback_message_is_found() {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let _client = TcpStream::connect(server.local_addr().unwrap()).unwrap();
            let (stream, _) = server.accept().unwrap();
            assert_eq!(peer_pid(&stream), Some(std::process::id()));
            assert!(processes().iter().any(|p| p.pid == std::process::id() && p.ppid != 0));
        }

        #[test]
        fn a_real_process_that_ends_is_seen_to_end() {
            let mut child = std::process::Command::new("cmd.exe")
                .args(["/c", "set /p x="])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let p = Process::open(child.id()).unwrap();
            assert!(p.alive());
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(!p.alive());
        }
    }
}

/// `MIB_TCPTABLE_OWNER_PID`: a count, then rows of six numbers (state, local address, local port, remote address, remote
/// port, process). Ports are in network byte order. The row wanted is the sender's own end. Pure.
#[cfg(any(windows, test))]
fn pid_in_table(table: &[u8], sender_port: u16, our_port: u16) -> Option<u32> {
    let num = |at: usize| table.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let port = |at: usize| table.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    (0..num(0)? as usize)
        .map(|i| 4 + i * 24)
        .find(|row| port(row + 8) == Some(sender_port) && port(row + 16) == Some(our_port))
        .and_then(|row| num(row + 20))
}

#[cfg(test)]
mod tests {
    use super::rules::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn p(pid: u32, ppid: u32, name: &str) -> Proc {
        Proc { pid, ppid, name: name.into() }
    }

    #[derive(Clone)]
    struct Fake(Rc<Cell<bool>>);
    impl Fake {
        fn new() -> Fake {
            Fake(Rc::new(Cell::new(true)))
        }
        fn end(&self) {
            self.0.set(false);
        }
    }
    impl Alive for Fake {
        fn alive(&self) -> bool {
            self.0.get()
        }
    }

    /// Recorded on the owner's laptop on 2026-12-26: the Claude app, its Claude Code process, and one hook message.
    #[test]
    fn the_way_back_leads_to_the_session_and_not_to_the_app_around_it() {
        let procs = [
            p(1544, 29112, "curl.exe"),
            p(29112, 28784, "cmd.exe"),
            p(28784, 23600, "bash.exe"),
            p(23600, 36592, "claude.exe"),
            p(36592, 37152, "claude.exe"),
            p(37152, 9, "explorer.exe"),
        ];
        assert_eq!(candidates("claude", 1544, &procs), vec![23600, 36592]);
    }

    #[test]
    fn a_script_agent_is_its_script_host_and_a_stranger_is_nobody() {
        let procs = [
            p(1, 2, "curl.exe"),
            p(2, 3, "cmd.exe"),
            p(3, 4, "node.exe"),
            p(4, 5, "pwsh.exe"),
            p(5, 6, "windowsterminal.exe"),
        ];
        assert_eq!(candidates("gemini", 1, &procs), vec![3]);
        let editor = [p(1, 2, "curl.exe"), p(2, 3, "cmd.exe"), p(3, 4, "language_server.exe"), p(4, 0, "antigravity.exe")];
        assert_eq!(candidates("antigravity", 1, &editor), vec![4]);
        assert!(candidates("codex", 1, &editor).is_empty(), "not found: nothing may be concluded");
        // a service that only carries the name is not on the way back
        let service = [p(1, 2, "curl.exe"), p(2, 3, "cmd.exe"), p(3, 4, "explorer.exe"), p(9, 1, "codex-windows-sandbox-service.exe")];
        assert!(candidates("codex", 1, &service).is_empty());
        let circle = [p(1, 2, "curl.exe"), p(2, 3, "cmd.exe"), p(3, 2, "cmd.exe")];
        assert!(candidates("codex", 1, &circle).is_empty(), "a reused process number cannot loop");
    }

    #[test]
    fn a_closed_agent_is_gone_within_seconds_and_a_running_one_never() {
        let agent = Fake::new();
        let mut w = Watch::new(vec![agent.clone()], 0);
        for t in (0..7 * 60 * 60_000).step_by(60_000) {
            assert!(!w.is_gone(t), "a long quiet task is still running");
        }
        let closed = 7 * 60 * 60_000;
        agent.end();
        assert!(!w.is_gone(closed));
        assert!(!w.is_gone(closed + GONE_MS - 1));
        assert!(w.is_gone(closed + GONE_MS));
    }

    #[test]
    fn a_short_lived_helper_that_sent_the_message_is_not_the_agent() {
        let (helper, agent) = (Fake::new(), Fake::new());
        let mut w = Watch::new(vec![helper.clone(), agent.clone()], 0);
        helper.end();
        assert!(!w.is_gone(500));
        assert!(!w.is_gone(CONFIRM_MS + 60_000), "the agent behind the helper is still there");
        agent.end();
        assert!(!w.is_gone(CONFIRM_MS + 61_000));
        assert!(w.is_gone(CONFIRM_MS + 61_000 + GONE_MS));
    }

    #[test]
    fn closing_one_session_does_not_need_the_app_around_it_to_close() {
        let (session, app) = (Fake::new(), Fake::new());
        let mut w = Watch::new(vec![session.clone(), app], 0);
        assert!(w.nearest().is_some_and(|p| p.alive()));
        assert!(!w.is_gone(CONFIRM_MS));
        session.end();
        assert!(!w.is_gone(10_000));
        assert!(w.is_gone(10_000 + GONE_MS));
        assert!(!Watch::<Fake>::new(vec![], 0).is_gone(u64::MAX), "nothing known, nothing concluded");
    }

    #[test]
    fn the_senders_own_end_of_the_connection_names_the_process() {
        let mut table = 2u32.to_le_bytes().to_vec();
        // our end first (it belongs to NEXUS), then the sender's
        for (local, remote, pid) in [(39220u16, 50123u16, 111u32), (50123, 39220, 222)] {
            table.extend([5, 0, 0, 0, 127, 0, 0, 1]);
            table.extend(local.to_be_bytes());
            table.extend([0, 0, 127, 0, 0, 1]);
            table.extend(remote.to_be_bytes());
            table.extend([0, 0]);
            table.extend(pid.to_le_bytes());
        }
        assert_eq!(super::pid_in_table(&table, 50123, 39220), Some(222));
        assert_eq!(super::pid_in_table(&table, 50124, 39220), None);
        assert_eq!(super::pid_in_table(&table[..30], 50123, 39220), None, "a cut-off table is not read past its end");
    }
}
