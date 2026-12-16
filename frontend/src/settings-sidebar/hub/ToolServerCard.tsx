import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TOOL_SERVER_CAN, TOOL_SERVER_CANNOT, toolServerSummary, type ToolServerInfo } from "./toolServerModel";

/**
 * Tool server for coding agents (plan 210 P4): what a program you set up yourself may ask NEXUS, the line that adds NEXUS
 * to Claude Code (copied, never shown: it holds the token) and a new token. The switch itself is on the Features page.
 */
export function ToolServerCard() {
  const [info, setInfo] = useState<ToolServerInfo | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [askRotate, setAskRotate] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setInfo(await invoke<ToolServerInfo>("mcp_server_info"));
    } catch (e) {
      setNote(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const copy = async () => {
    setBusy(true);
    try {
      const line = await invoke<string>("mcp_server_setup_command");
      await navigator.clipboard.writeText(line);
      setNote("Copied. Paste it in a terminal to add NEXUS to Claude Code. It holds your token, so do not share it.");
    } catch (e) {
      setNote(String(e));
    } finally {
      setBusy(false);
    }
  };

  const rotate = async () => {
    setBusy(true);
    try {
      await invoke("mcp_server_rotate_token");
      setAskRotate(false);
      setNote("A new token was made. Programs that had the old one stop working until you copy the command again.");
    } catch (e) {
      setNote(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="hx-card" style={{ padding: "12px 14px" }}>
      <div className="hx-switch-title">Tool server for coding agents</div>
      <div className="hx-switch-sub">{toolServerSummary(info)}</div>
      <ul style={{ margin: "8px 0 0", paddingLeft: 18, fontSize: 12 }}>
        {TOOL_SERVER_CAN.map((t) => (
          <li key={t}>{t}</li>
        ))}
      </ul>
      <div className="hx-switch-sub" style={{ marginTop: 6 }}>{TOOL_SERVER_CANNOT}</div>
      <div style={{ display: "flex", gap: 8, marginTop: 10, flexWrap: "wrap" }}>
        <button className="hx-btn hx-btn--accent" disabled={busy} onClick={copy}>
          Copy Claude Code command
        </button>
        {askRotate ? (
          <>
            <button className="hx-btn hx-btn--danger-ghost" disabled={busy} onClick={rotate}>
              Yes, make a new token
            </button>
            <button className="hx-btn" disabled={busy} onClick={() => setAskRotate(false)}>
              Cancel
            </button>
          </>
        ) : (
          <button className="hx-btn" disabled={busy} onClick={() => setAskRotate(true)}>
            New token
          </button>
        )}
      </div>
      {note && <div className="hx-switch-sub" style={{ marginTop: 8 }}>{note}</div>}
    </div>
  );
}
