// Arrow keys for the sidebar window: Left/Right step along left - centre - right (no buttons on screen).
import { useEffect } from "react";

/** One step of the window. Rust knows where it stands and stops at the ends, so nothing here can disagree with it. */
export type DockStep = "step-left" | "step-right";
export function dockStep(key: string): DockStep | null {
  if (key === "ArrowLeft") return "step-left";
  if (key === "ArrowRight") return "step-right";
  return null;
}

/** Up/Down arrow: depth. Down sends the window behind every other window, Up brings it back in front. */
export type Depth = "back" | "front";
export function depthForKey(key: string): Depth | null {
  if (key === "ArrowDown") return "back";
  if (key === "ArrowUp") return "front";
  return null;
}

/** True when the key press belongs to a text field and must not move the window. */
export function isTyping(target: EventTarget | null): boolean {
  const t = target as HTMLElement | null;
  return !!t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable);
}

/** Window-level arrow handling. */
export function useArrowDock(onDock: (d: DockStep) => void, enabled = true) {
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      const depth = depthForKey(e.key);
      const step = dockStep(e.key);
      if (!step && !depth) return;
      if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || isTyping(e.target)) return;
      e.preventDefault();
      if (step) {
        onDock(step);
        return;
      }
      void import("@tauri-apps/api/core").then(({ invoke }) => invoke("set_sidebar_depth", { depth })).catch(() => {});
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDock, enabled]);
}

/** Shift + Left/Right inside a pinned panel: how many logical px to change its width (0 = not a resize key). */
export const PANEL_RESIZE_STEP = 60;
export function panelResizeDelta(e: KeyboardEvent): number {
  if (!e.shiftKey || e.ctrlKey || e.metaKey || e.altKey || isTyping(e.target)) return 0;
  if (e.key === "ArrowRight") return PANEL_RESIZE_STEP;
  if (e.key === "ArrowLeft") return -PANEL_RESIZE_STEP;
  return 0;
}

/** Window-level Shift + arrow resizing for a pinned panel (Rust clamps and re-lays out all panels). */
export function usePanelResize(label: string | null) {
  useEffect(() => {
    if (!label) return;
    const onKey = (e: KeyboardEvent) => {
      const delta = panelResizeDelta(e);
      if (!delta) return;
      e.preventDefault();
      void import("@tauri-apps/api/core").then(({ invoke }) => invoke("panel_resize", { label, delta })).catch(() => {});
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [label]);
}
