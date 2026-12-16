import { describe, expect, it } from "vitest";
import { TOOL_SERVER_CAN, TOOL_SERVER_CANNOT, toolServerSummary } from "./toolServerModel";

describe("tool server card", () => {
  it("says what is happening in plain words", () => {
    expect(toolServerSummary(null)).toBe("Reading the state…");
    expect(toolServerSummary({ enabled: false, port: 39223, endpoint: "http://127.0.0.1:39223/mcp" })).toMatch(/^Off\. Nothing is listening/);
    expect(toolServerSummary({ enabled: true, port: 39223, endpoint: "http://127.0.0.1:39223/mcp" })).toBe(
      "On. Listening on http://127.0.0.1:39223/mcp for programs that have your token.",
    );
  });

  it("lists exactly three abilities and says what is not possible", () => {
    expect(TOOL_SERVER_CAN).toHaveLength(3);
    expect(TOOL_SERVER_CANNOT).toMatch(/cannot run commands/);
  });
});
