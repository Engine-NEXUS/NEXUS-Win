/** Wakes Rust has already decided are a new call (it handles the second press itself and has started recording). */
const STARTED_BY_RUST = new Set(["hotkey", "copilot-key", "neural"]);

/**
 * Does a wake while the orb shows "listening" cancel the call? Never for a call Rust just started: the orb may still show
 * the listening of the sentence before, and cancelling killed the new recording 10 ms after it began (owner's log
 * 2026-12-20 10:42:06). Never while the talk key is down.
 */
export function wakeWhileListeningCancels(state: string, source: string | undefined, keyHeld: boolean): boolean {
  return state === "listening" && !keyHeld && !STARTED_BY_RUST.has(source ?? "");
}

/** Does the end of a held sentence close the orb? Not when the key is already down for the next one. */
export function holdEndClosesOrb(s: { state: string; ghostActive: boolean; keyHeld: boolean }): boolean {
  return s.state === "listening" && !s.ghostActive && !s.keyHeld;
}
