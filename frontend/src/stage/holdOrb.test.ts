import { beforeEach, describe, expect, it } from "vitest";
import { useAssistant } from "../store/assistant";
import { holdEndClosesOrb, wakeWhileListeningCancels } from "./holdOrb";

describe("holding the talk key", () => {
  beforeEach(() => useAssistant.setState({ keyHeld: false, state: "idle" }));

  it("a new call from Rust never cancels itself because the orb still shows the last sentence", () => {
    for (const source of ["hotkey", "copilot-key", "neural"]) {
      expect(wakeWhileListeningCancels("listening", source, false)).toBe(false);
    }
  });
  it("a second click on the tray icon still cancels, but not while the key is down", () => {
    expect(wakeWhileListeningCancels("listening", "tray-click", false)).toBe(true);
    expect(wakeWhileListeningCancels("listening", undefined, false)).toBe(true);
    expect(wakeWhileListeningCancels("listening", "tray-click", true)).toBe(false);
    expect(wakeWhileListeningCancels("idle", "tray-click", false)).toBe(false);
  });
  it("the end of one sentence does not close the orb on the next", () => {
    expect(holdEndClosesOrb({ state: "listening", ghostActive: false, keyHeld: true })).toBe(false);
    expect(holdEndClosesOrb({ state: "listening", ghostActive: false, keyHeld: false })).toBe(true);
    expect(holdEndClosesOrb({ state: "listening", ghostActive: true, keyHeld: false })).toBe(false);
  });
  it("a reset does not forget that the key is down", () => {
    useAssistant.getState().setKeyHeld(true);
    useAssistant.getState().reset();
    expect(useAssistant.getState().keyHeld).toBe(true);
    useAssistant.getState().setKeyHeld(false);
    useAssistant.getState().reset();
    expect(useAssistant.getState().keyHeld).toBe(false);
  });
});
