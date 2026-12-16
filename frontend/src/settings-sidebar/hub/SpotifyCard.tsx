import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface SpotifyStatus {
  client_id_set: boolean;
  connected: boolean;
  redirect_uri: string;
}

/**
 * "Play X" by the exact song through Spotify's Web API (change 242): the owner's own Spotify developer app (its
 * Client ID only, PKCE login, no secret), one login in the browser, then NEXUS plays songs without touching the
 * Spotify window. Not connected = the old window path is used.
 */
export function SpotifyCard() {
  const [status, setStatus] = useState<SpotifyStatus | null>(null);
  const [draft, setDraft] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setStatus(await invoke<SpotifyStatus>("spotify_web_status"));
    } catch (e) {
      setNote(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const run = async (work: () => Promise<string | void>) => {
    setBusy(true);
    try {
      const said = await work();
      if (said) setNote(said);
    } catch (e) {
      setNote(String(e));
    } finally {
      setBusy(false);
      void load();
    }
  };

  const saveId = () =>
    run(async () => {
      const id = draft.trim();
      if (!/^[0-9a-fA-F]{32}$/.test(id)) return "A Client ID is 32 letters and digits, from your app's page on the Spotify developer dashboard.";
      await invoke("api_key_set", { service: "spotify_client", key: id });
      setDraft("");
      return "Saved. Now press Connect Spotify.";
    });

  const summary = !status
    ? "Checking..."
    : status.connected
      ? "Connected. Songs you ask for play on this PC's Spotify app without NEXUS touching its window."
      : status.client_id_set
        ? "Client ID saved. Press Connect Spotify and allow NEXUS in the browser."
        : "Not set up. Songs play through the Spotify window instead.";

  return (
    <div className="hx-card" style={{ padding: "12px 14px" }}>
      <div className="hx-switch-title">Spotify: play the exact song</div>
      <div className="hx-switch-sub">{summary}</div>
      {status && !status.connected && (
        <ol style={{ margin: "8px 0 0", paddingLeft: 18, fontSize: 12 }}>
          <li>On developer.spotify.com (needs Premium), create an app with the Web API.</li>
          <li>
            Add the redirect address <code>{status.redirect_uri}</code>.
          </li>
          <li>Paste the app's Client ID below. No secret is needed.</li>
        </ol>
      )}
      {status && !status.client_id_set && (
        <div style={{ display: "flex", gap: 8, marginTop: 10 }}>
          <input
            type="text"
            className="hx-input"
            placeholder="Client ID"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
          <button className="hx-btn" disabled={busy || !draft.trim()} onClick={saveId}>
            Save
          </button>
        </div>
      )}
      <div style={{ display: "flex", gap: 8, marginTop: 10, flexWrap: "wrap" }}>
        {status?.client_id_set && !status.connected && (
          <button className="hx-btn hx-btn--accent" disabled={busy} onClick={() => run(() => invoke<string>("spotify_web_connect"))}>
            {busy ? "Waiting for the browser..." : "Connect Spotify"}
          </button>
        )}
        {status?.connected && (
          <button className="hx-btn" disabled={busy} onClick={() => run(async () => { await invoke("spotify_web_disconnect"); return "Disconnected."; })}>
            Disconnect
          </button>
        )}
        {status?.client_id_set && (
          <button className="hx-btn" disabled={busy} onClick={() => run(async () => { await invoke("spotify_web_disconnect"); await invoke("api_key_delete", { service: "spotify_client" }); return "Client ID removed."; })}>
            Remove Client ID
          </button>
        )}
      </div>
      {note && <div className="hx-switch-sub" style={{ marginTop: 8 }}>{note}</div>}
    </div>
  );
}
