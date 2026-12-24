import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Panel } from "./AgentIslandApp";
import { asSnapshot } from "./agentIslandModel";

const html = (power: unknown) =>
  renderToStaticMarkup(<Panel snap={asSnapshot({ running: 1, power })} tab="tracking" setTab={() => {}} now={0} decide={() => {}} />);

describe("the shutdown plan on the agent card", () => {
  it("shows the plan with a cancel button", () => {
    const h = html({ text: "Shuts down when Claude Code finishes", armed: true });
    expect(h).toContain("Shuts down when Claude Code finishes");
    expect(h).toContain("ai-power--armed");
    expect(h).toContain("Cancel");
  });

  it("does not look armed while it waits for a yes", () => {
    expect(html({ text: "Shutdown not allowed yet: stays on", armed: false })).not.toContain("ai-power--armed");
  });

  it("shows nothing without a plan, or for a broken one", () => {
    for (const p of [undefined, null, {}, { armed: true }, "x"]) expect(html(p)).not.toContain("ai-power");
  });
});
