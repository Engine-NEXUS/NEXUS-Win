import { describe, expect, it } from "vitest";
import { groqKeyHint, keyTestLine, lastHeardLine, moonshineChoice, type SpeechStatus } from "./keyHints";

describe("groqKeyHint", () => {
  it("asks for a key when there is none (or only whitespace)", () => {
    expect(groqKeyHint("", true)).toBe("get-key");
    expect(groqKeyHint("   ", false)).toBe("get-key");
    expect(groqKeyHint(undefined, undefined)).toBe("get-key");
  });

  it("warns that a saved key is idle while Local STT only is on", () => {
    expect(groqKeyHint("gsk_abc", true)).toBe("local-only-blocks");
  });

  it("confirms cloud speech once local-only is off", () => {
    expect(groqKeyHint("gsk_abc", false)).toBe("cloud-active");
    expect(groqKeyHint(" gsk_abc ", false)).toBe("cloud-active");
  });
});

const status = (over: Partial<SpeechStatus>): SpeechStatus => ({
  engine: "groq", groqKeyRejected: false, limitedUntilMs: null, lastEngine: null, lastAtMs: null, ...over,
});

describe("groqKeyHint with what the app knows", () => {
  it("shows a rejected key, also when the form field is empty", () => {
    expect(groqKeyHint("gsk_abc", false, status({ engine: "local", groqKeyRejected: true }))).toBe("rejected");
    expect(groqKeyHint("", false, status({ engine: "local", groqKeyRejected: true }))).toBe("rejected");
  });
  it("tells the two kinds of a used-up limit apart", () => {
    expect(groqKeyHint("gsk_abc", false, status({ engine: "groq_turbo", limitedUntilMs: 5 }))).toBe("limited-turbo");
    expect(groqKeyHint("gsk_abc", false, status({ engine: "local", limitedUntilMs: 5 }))).toBe("limited-local");
  });
  it("knows a key that is only in the keychain", () => {
    expect(groqKeyHint("", false, status({}))).toBe("cloud-active");
    expect(groqKeyHint("", false, status({ engine: "local" }))).toBe("get-key");
  });
});

describe("speech and key texts", () => {
  it("names the engine only after a command", () => {
    expect(lastHeardLine(null)).toBe("");
    expect(lastHeardLine(status({}))).toBe("");
    expect(lastHeardLine(status({ lastEngine: "local", lastAtMs: 1 }))).toContain("Moonshine on this computer");
  });
  it("calls a key working only when the service said so", () => {
    expect(keyTestLine({ result: "valid", ms: 90 })).toEqual({ ok: true, text: "The key works (answered in 90 ms)." });
    for (const result of ["rejected", "unclear", "offline", "unsupported", "no_key"] as const) {
      expect(keyTestLine({ result, ms: 1 }).ok).toBe(false);
    }
  });
  it("shows the old default as the model that really ran", () => {
    expect(moonshineChoice("small_streaming")).toBe("medium_streaming");
    expect(moonshineChoice(undefined)).toBe("medium_streaming");
    expect(moonshineChoice("small")).toBe("small");
  });
});
