/** What `mcp_server_info` returns: the tool server for coding agents (plan 210 P4). */
export interface ToolServerInfo {
  enabled: boolean;
  port: number;
  endpoint: string;
}

/** The three things a connected program can do, as the card lists them. */
export const TOOL_SERVER_CAN = [
  "see which window you are in (never a banking, password or wallet window)",
  "search facts you saved, with personal data masked (never your conversations)",
  "have NEXUS say one short notice, labelled with who sent it",
];

export const TOOL_SERVER_CANNOT = "It cannot run commands, click, type, open anything, send messages or change settings.";

/** One line under the card title. */
export function toolServerSummary(info: ToolServerInfo | null): string {
  if (!info) return "Reading the state…";
  if (!info.enabled) return "Off. Nothing is listening. Switch it on under Features, Agents.";
  return `On. Listening on ${info.endpoint} for programs that have your token.`;
}
