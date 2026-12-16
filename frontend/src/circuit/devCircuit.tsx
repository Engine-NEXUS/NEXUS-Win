// Dev-only page for the Circuit Lab (plan 241). Shows the shell at the real window's width and, inside the app, a
// button that opens the real window. C1 will also use this page to log frame times and memory.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { CircuitLabApp } from "./CircuitLabApp";
import "../sidebar/sidebar.css";
import "../sidebar/unified.css";

function isTauri(): boolean {
  return typeof (window as any).__TAURI_INTERNALS__ !== "undefined";
}

function openRealWindow() {
  void import("@tauri-apps/api/core").then(({ invoke }) => invoke("open_circuit_lab")).catch(() => {});
}

function Dev() {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 8, width: 1040, height: "100%", margin: "0 auto" }}>
      {isTauri() && (
        <button type="button" onClick={openRealWindow} style={{ alignSelf: "flex-start" }}>
          Open the real Circuit Lab window
        </button>
      )}
      <div style={{ display: "flex", flex: 1, minHeight: 0 }}>
        <CircuitLabApp />
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Dev />
  </StrictMode>,
);
