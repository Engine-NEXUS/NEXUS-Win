import { useEffect, useState } from "react";
import "./alert-mark.css";

/** How many alerts the system did not show and nobody has looked at (`notify_hub::SystemState`). */
export function missedAlerts(payload: unknown): number {
  const n = (payload as { missed?: unknown } | null)?.missed;
  return typeof n === "number" && Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
}

/**
 * A small dot on the orb while alerts wait that the system refused to show. It takes the place of a box of our own:
 * the reason and the alerts are on the Alerts page. Never interactive, so it needs no hitbox.
 */
export function AlertMark({ initialMissed = 0 }: { initialMissed?: number }) {
  const [missed, setMissed] = useState(initialMissed);

  useEffect(() => {
    if (typeof (window as any).__TAURI_INTERNALS__ === "undefined") return;
    let live = true;
    let off: (() => void) | undefined;
    void (async () => {
      const { invoke } = await import("@tauri-apps/api/core");
      const { listen } = await import("@tauri-apps/api/event");
      const un = await listen<unknown>("notify:system_state", (e) => live && setMissed(missedAlerts(e.payload)));
      if (!live) return un();
      off = un;
      // An alert that was refused before this stage mounted.
      invoke("notify_system_state", { seen: false })
        .then((s) => live && setMissed(missedAlerts(s)))
        .catch(() => {});
    })();
    return () => {
      live = false;
      off?.();
    };
  }, []);

  if (missed === 0) return null;
  return <span className="nx-alert-mark" role="status" aria-label={missed === 1 ? "1 alert waiting" : `${missed} alerts waiting`} />;
}
