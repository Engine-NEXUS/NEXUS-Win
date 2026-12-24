import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { clampScale, SCALE_DEFAULT, SCALE_MAX, SCALE_MIN } from "../agent-island/agentIslandModel";

interface IslandSettings {
  agentMonitor: boolean;
  agentMonitorHover: boolean;
  agentMonitorDisplay: "stay-awake" | "blank";
  agentMonitorWelcomeAfterMin: number;
  agentAutoHook: boolean;
  agentIslandHideWatched: boolean;
  agentIslandScale: number;
  agentNotices: "quiet" | "all";
}

const DEFAULTS: IslandSettings = {
  agentMonitor: true,
  agentMonitorHover: true,
  agentMonitorDisplay: "stay-awake",
  agentMonitorWelcomeAfterMin: 0,
  agentAutoHook: true,
  agentIslandHideWatched: true,
  agentIslandScale: SCALE_DEFAULT,
  agentNotices: "quiet",
};

interface AgentRow {
  name: string;
  label: string;
  link: "reporting" | "waiting_for_first_event" | "not_connected" | "observe_only";
  note: string;
  /** Last report from this agent (Unix ms), remembered across restarts. */
  last_seen_ms?: number | null;
  /** How a task given by voice reaches it. */
  tasks?: TaskWay;
}

export type TaskWay = "window" | "background" | "paste" | "program_missing";

/** What "give X this task" does for an agent. Pure. */
export function taskText(way: TaskWay | undefined): string {
  switch (way) {
    case "window":
      return "Takes tasks: opens in a window and starts.";
    case "background":
      return "Takes tasks in the background, without a window.";
    case "program_missing":
      return "Can't take tasks yet: its command line program is not on this computer.";
    case "paste":
      return "Can't take tasks directly: NEXUS copies the task for you to paste.";
    default:
      return "";
  }
}

/** "last report 14:05" today, "last report 12 Dec" before. Pure. */
export function lastReport(ms: number | null | undefined, now = new Date()): string {
  if (!ms) return "";
  const d = new Date(ms);
  const sameDay = d.toDateString() === now.toDateString();
  const when = sameDay
    ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleDateString([], { day: "numeric", month: "short" });
  return ` · last report ${when}`;
}

const LINK_TEXT: Record<AgentRow["link"], string> = {
  reporting: "Reporting",
  waiting_for_first_event: "Connected, waiting",
  not_connected: "Not connected",
  observe_only: "Watched only",
};

/** Command Hub card for the Agent Island: logos of running coding agents at the top of the screen, hover for
 *  tracking, Allow / Deny cards, and the screen kept awake while they work. Saves each change at once through
 *  `settings_patch` (only the changed key), so it never overwrites other settings. */
export function AgentIslandSection() {
  const [s, setS] = useState<IslandSettings>(DEFAULTS);
  const [err, setErr] = useState<string | null>(null);
  const [agents, setAgents] = useState<AgentRow[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    invoke<AgentRow[]>("agent_connect_status").then(setAgents).catch(() => {});
    const t = window.setInterval(() => invoke<AgentRow[]>("agent_connect_status").then(setAgents).catch(() => {}), 5000);
    return () => window.clearInterval(t);
  }, []);

  const [tested, setTested] = useState<{ name: string; text: string } | null>(null);
  const testAgent = async (name: string) => {
    setTested({ name, text: "Opening it with a harmless task…" });
    try {
      setTested({ name, text: await invoke<string>("agent_task_test", { agent: name }) });
    } catch (e) {
      setTested({ name, text: String(e) });
    }
  };

  const connectNow = async () => {
    setBusy(true);
    setErr(null);
    try {
      setAgents(await invoke<AgentRow[]>("agent_connect_now"));
    } catch (e) {
      setErr(`Could not connect the agents: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    invoke<Partial<IslandSettings>>("get_settings")
      .then((r) =>
        setS({
          agentMonitor: r.agentMonitor ?? DEFAULTS.agentMonitor,
          agentMonitorHover: r.agentMonitorHover ?? DEFAULTS.agentMonitorHover,
          agentMonitorDisplay: r.agentMonitorDisplay === "blank" ? "blank" : "stay-awake",
          agentMonitorWelcomeAfterMin: r.agentMonitorWelcomeAfterMin ?? DEFAULTS.agentMonitorWelcomeAfterMin,
          agentAutoHook: r.agentAutoHook ?? DEFAULTS.agentAutoHook,
          agentIslandHideWatched: r.agentIslandHideWatched ?? DEFAULTS.agentIslandHideWatched,
          agentIslandScale: clampScale(r.agentIslandScale ?? DEFAULTS.agentIslandScale),
          agentNotices: r.agentNotices === "all" ? "all" : "quiet",
        }),
      )
      .catch(() => {});
  }, []);

  const save = async <K extends keyof IslandSettings>(key: K, value: IslandSettings[K]) => {
    const before = s;
    setS({ ...s, [key]: value });
    setErr(null);
    try {
      await invoke("settings_patch", { patch: { [key]: value } });
    } catch (e) {
      setS(before);
      setErr(`Could not save: ${String(e)}`);
    }
  };

  return (
    <div className="settings-section">
      <div className="settings-section-title">Agent Island</div>
      <label className="setting-row">
        <div>
          <div className="setting-label">Connect my coding agents automatically</div>
          <div className="setting-desc">NEXUS looks for Claude Code, Codex, Antigravity, OpenCode, Gemini CLI and others on this laptop and connects them so it knows when they run and stop. A backup of each one's settings is made first.</div>
        </div>
        <input type="checkbox" checked={s.agentAutoHook} onChange={(e) => save("agentAutoHook", e.target.checked)} />
      </label>
      <div className="setting-row" data-testid="agent-connections">
        <div>
          <div className="setting-label">Agents found on this laptop</div>
          {agents.length === 0 ? (
            <div className="setting-desc">None found yet. Install one and press Connect now, or wait: NEXUS checks again every half hour.</div>
          ) : (
            agents.map((a) => (
              <div className="setting-desc" key={a.name}>
                <strong>{a.label}</strong> · {LINK_TEXT[a.link]}{lastReport(a.last_seen_ms)} — {a.note} {taskText(a.tasks)}{" "}
                {a.tasks === "window" && (
                  <button type="button" title="Opens it in an empty folder and asks for one word. Uses a little of your agent's allowance." onClick={() => testAgent(a.name)}>
                    Test
                  </button>
                )}
                {tested?.name === a.name && <span role="status"> {tested.text}</span>}
              </div>
            ))
          )}
        </div>
        <button type="button" disabled={busy} onClick={connectNow}>
          {busy ? "Connecting…" : "Connect now"}
        </button>
      </div>
      <label className="setting-row">
        <div>
          <div className="setting-label">When an agent finishes</div>
          <div className="setting-desc">Quiet: NEXUS only says "Claude Code has finished, sir", and only when you are not looking at that agent (or when you asked it to tell you). No pop-up card on the right. The island and its Allow / Deny card stay. "Everything" also shows a card on the right.</div>
        </div>
        <select value={s.agentNotices} onChange={(e) => save("agentNotices", e.target.value === "all" ? "all" : "quiet")}>
          <option value="quiet">Say it only</option>
          <option value="all">Say it and show a card</option>
        </select>
      </label>
      <label className="setting-row">
        <div>
          <div className="setting-label">Show running agents</div>
          <div className="setting-desc">Logos of your coding agents at the top of the screen. Also keeps the screen awake while they work.</div>
        </div>
        <input type="checkbox" checked={s.agentMonitor} onChange={(e) => save("agentMonitor", e.target.checked)} />
      </label>
      <label className="setting-row">
        <div>
          <div className="setting-label">Only show agents I am not watching</div>
          <div className="setting-desc">An agent whose window is in front of you, or visible next to another one in a split screen, stays off the island. A permission request always shows.</div>
        </div>
        <input type="checkbox" checked={s.agentIslandHideWatched} disabled={!s.agentMonitor} onChange={(e) => save("agentIslandHideWatched", e.target.checked)} />
      </label>
      <label className="setting-row">
        <div>
          <div className="setting-label">Island size · {Math.round(s.agentIslandScale * 100)}%</div>
          <div className="setting-desc">Drag to resize the bar. It changes on your screen as you drag; "Show on my screen" displays it for ten seconds with two sample agents.</div>
        </div>
        <input
          type="range"
          min={SCALE_MIN}
          max={SCALE_MAX}
          step={0.05}
          value={s.agentIslandScale}
          disabled={!s.agentMonitor}
          onChange={(e) => save("agentIslandScale", clampScale(Number(e.target.value)))}
          aria-label="Island size"
        />
      </label>
      <div className="setting-row">
        <div>
          <div className="setting-label">Preview</div>
          <div className="setting-desc">Shows the island for ten seconds with two sample agents, at the size above.</div>
        </div>
        <button type="button" disabled={!s.agentMonitor} onClick={() => invoke("agent_island_preview").catch((e) => setErr(`Could not show the island: ${String(e)}`))}>
          Show on my screen
        </button>
      </div>
      <label className="setting-row">
        <div>
          <div className="setting-label">Open on hover</div>
          <div className="setting-desc">Hover the logos to see live tracking. A permission request always opens it.</div>
        </div>
        <input type="checkbox" checked={s.agentMonitorHover} disabled={!s.agentMonitor} onChange={(e) => save("agentMonitorHover", e.target.checked)} />
      </label>
      <label className="setting-row">
        <div>
          <div className="setting-label">When every agent is done</div>
          <div className="setting-desc">Let the screen sleep by your normal Windows settings, or also turn the display off once you have been away.</div>
        </div>
        <select value={s.agentMonitorDisplay} disabled={!s.agentMonitor} onChange={(e) => save("agentMonitorDisplay", e.target.value === "blank" ? "blank" : "stay-awake")}>
          <option value="stay-awake">Release the screen</option>
          <option value="blank">Turn the display off</option>
        </select>
      </label>
      <label className="setting-row">
        <div>
          <div className="setting-label">"While you were away" also after</div>
          <div className="setting-desc">NEXUS says "While you were away" when the PC went to sleep. Set minutes here to also say it after a long absence without sleep; 0 = only after sleep. Otherwise it simply says "Claude Code has finished, sir."</div>
        </div>
        <input
          type="number"
          min={0}
          max={1440}
          value={s.agentMonitorWelcomeAfterMin}
          onChange={(e) => save("agentMonitorWelcomeAfterMin", Math.max(0, Math.min(1440, Math.round(Number(e.target.value) || 0))))}
          style={{ width: 70 }}
        />
      </label>
      {err && <div className="setting-desc">{err}</div>}
    </div>
  );
}
