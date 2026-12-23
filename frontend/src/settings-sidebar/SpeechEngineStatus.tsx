import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { groqKeyHint, lastHeardLine, type SpeechStatus } from "./keyHints";

/** Which speech engine is in use, kept fresh while the page is open. */
export function useSpeechStatus(): [SpeechStatus | null, () => void] {
  const [status, setStatus] = useState<SpeechStatus | null>(null);
  const refresh = useCallback(() => {
    invoke<SpeechStatus>("stt_engine_status").then((s) => setStatus(s ?? null)).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const timer = window.setInterval(refresh, 3000);
    return () => window.clearInterval(timer);
  }, [refresh]);
  return [status, refresh];
}

/** Says when speech runs on a weaker engine and why, and which engine heard the last command. */
export function SpeechEngineStatus({ status }: { status: SpeechStatus | null }) {
  if (!status) return null;
  const hint = groqKeyHint(undefined, false, status);
  const heard = lastHeardLine(status);
  const until = status.limitedUntilMs
    ? new Date(status.limitedUntilMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : "";
  return (
    <>
      {hint === "rejected" && (
        <div className="setting-desc" role="alert" style={{ marginTop: 4, color: "var(--nx-error)" }}>
          Groq rejects the saved key. NEXUS uses the weaker speech engine on this computer until you save a new key.
        </div>
      )}
      {!status.groqKeyRejected && status.limitedUntilMs && status.engine !== "deepgram" && (
        <div className="setting-desc setting-desc--warn" style={{ marginTop: 4 }}>
          Groq&apos;s large speech model has no free requests left until about {until}. Until then NEXUS uses{" "}
          {status.engine === "groq_turbo" ? "Groq's smaller model" : "the weaker speech engine on this computer"}.
        </div>
      )}
      {heard && <div className="setting-desc" style={{ marginTop: 4 }}>{heard}</div>}
    </>
  );
}
