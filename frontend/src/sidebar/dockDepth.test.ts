import { describe, expect, it } from "vitest";
import { depthForKey, dockStep } from "./dockKeys";

describe("sidebar depth keys", () => {
  it("Down sends the window behind, Up brings it to the front, other keys do nothing", () => {
    expect(depthForKey("ArrowDown")).toBe("back");
    expect(depthForKey("ArrowUp")).toBe("front");
    expect(depthForKey("ArrowLeft")).toBeNull();
    expect(depthForKey("Enter")).toBeNull();
  });

  it("Left and Right ask for one step, the depth keys never do", () => {
    expect(dockStep("ArrowLeft")).toBe("step-left");
    expect(dockStep("ArrowRight")).toBe("step-right");
    expect(dockStep("ArrowDown")).toBeNull();
    expect(dockStep("ArrowUp")).toBeNull();
  });
});
