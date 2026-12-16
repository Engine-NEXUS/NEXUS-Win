import { describe, expect, it } from "vitest";
import { renderToString } from "react-dom/server";
import { CircuitLabApp } from "./CircuitLabApp";
import { pinnedView } from "../sidebar/UnifiedSidebar";

describe("CircuitLabApp shell", () => {
  it("renders the empty lab", () => {
    const html = renderToString(<CircuitLabApp />);
    expect(html).toContain('data-testid="circuit-lab"');
    expect(html).toContain("Circuit Lab");
  });
  it("is reached by ?pin=circuit", () => {
    expect(pinnedView("?pin=circuit")).toBe("circuit");
    expect(pinnedView("?pin=nope")).toBeNull();
  });
});
