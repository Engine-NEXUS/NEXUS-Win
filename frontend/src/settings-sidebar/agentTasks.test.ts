import { describe, expect, it } from "vitest";
import { taskText } from "./AgentIslandSection";

describe("what an agent does with a task", () => {
  it("says for every way what will happen", () => {
    expect(taskText("window")).toContain("opens in a window");
    expect(taskText("background")).toContain("without a window");
    expect(taskText("program_missing")).toContain("not on this computer");
    expect(taskText("paste")).toContain("copies the task");
  });

  it("says nothing when an older NEXUS does not know", () => {
    expect(taskText(undefined)).toBe("");
  });
});
