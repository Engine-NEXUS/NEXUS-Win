/**
 * Guidance for the Groq key card.
 *
 * "Local STT only" is ON by default (privacy-first), and while it is on the
 * app never calls Groq for speech — so a user who pastes a Groq key sees no
 * change and concludes the key (or NEXUS) is broken. Say so, and offer the fix.
 */
export type GroqKeyHint =
  /** No key yet: point at the free key. */
  | "get-key"
  /** Key present but local-only is on: speech stays local, the key is idle. */
  | "local-only-blocks"
  /** Groq refuses the saved key: speech runs on the weaker local engine. */
  | "rejected"
  /** The large model's daily requests are used up; the smaller Groq model takes the commands. */
  | "limited-turbo"
  /** The requests are used up and speech runs on the local engine. */
  | "limited-local"
  /** Key present and cloud speech is enabled. */
  | "cloud-active";

/** What `stt_engine_status` answers (src-tauri/src/stt.rs). */
export interface SpeechStatus {
  engine: "deepgram" | "groq" | "groq_turbo" | "local";
  groqKeyRejected: boolean;
  limitedUntilMs: number | null;
  lastEngine: string | null;
  lastAtMs: number | null;
}

export function groqKeyHint(
  groqApiKey: string | undefined,
  localSttOnly: boolean | undefined,
  status?: SpeechStatus | null,
): GroqKeyHint {
  const hasKey = (groqApiKey ?? "").trim().length > 0;
  // The form's key field can be empty while a key is saved in the keychain, so a rejected key counts on its own.
  if (status?.groqKeyRejected) return "rejected";
  if (!hasKey && !(status && status.engine.startsWith("groq"))) return "get-key";
  if (localSttOnly) return "local-only-blocks";
  if (status?.limitedUntilMs) return status.engine === "local" ? "limited-local" : "limited-turbo";
  return "cloud-active";
}

const ENGINE_NAMES: Record<string, string> = {
  deepgram: "Deepgram (cloud)",
  groq: "Groq Whisper large (cloud, most accurate)",
  groq_turbo: "Groq Whisper turbo (cloud, less accurate)",
  local: "Moonshine on this computer (least accurate)",
};

/** "Last command: heard by ..." or an empty string before the first command. */
export function lastHeardLine(status: SpeechStatus | null): string {
  const name = status?.lastEngine ? ENGINE_NAMES[status.lastEngine] : undefined;
  if (!name || !status?.lastAtMs) return "";
  const at = new Date(status.lastAtMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return `Last command heard by: ${name}, ${at}.`;
}

/** What `api_key_test` answers (src-tauri/src/api_keys.rs). */
export interface KeyTest {
  result: "valid" | "rejected" | "unclear" | "offline" | "unsupported" | "no_key";
  ms: number;
}

/** A key test in words. Only a real "yes" from the service counts as ok. */
export function keyTestLine(t: KeyTest): { ok: boolean; text: string } {
  switch (t.result) {
    case "valid":
      return { ok: true, text: `The key works (answered in ${t.ms} ms).` };
    case "rejected":
      return { ok: false, text: "The service rejects this key. Please save a new one." };
    case "offline":
      return { ok: false, text: "No answer. Check your internet connection and try again." };
    case "no_key":
      return { ok: false, text: "No key is saved." };
    case "unsupported":
      return { ok: false, text: "NEXUS cannot test this service." };
    default:
      return { ok: false, text: "The service answered, but did not say whether the key works. Try again later." };
  }
}

/** Values of `moonshineModel`. The old "small_streaming" always loaded medium, so it is shown as medium. */
export function moonshineChoice(value: string | undefined): "medium_streaming" | "small" | "tiny_streaming" {
  return value === "small" || value === "tiny_streaming" ? value : "medium_streaming";
}

export const GROQ_KEY_URL = "https://console.groq.com/keys";
export const GEMINI_KEY_URL = "https://aistudio.google.com/apikey";
