import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { AlertMark, missedAlerts } from "./AlertMark";

describe("AlertMark", () => {
  it("shows nothing while the system shows the alerts", () => {
    expect(renderToStaticMarkup(<AlertMark />)).toBe("");
  });

  it("is a labelled dot while alerts wait", () => {
    const html = renderToStaticMarkup(<AlertMark initialMissed={2} />);
    expect(html).toContain("nx-alert-mark");
    expect(html).toContain("2 alerts waiting");
  });

  it("reads only a positive count from the payload", () => {
    expect(missedAlerts({ missed: 3, refused: "off" })).toBe(3);
    for (const bad of [null, undefined, {}, { missed: "3" }, { missed: -1 }, { missed: NaN }]) expect(missedAlerts(bad)).toBe(0);
  });
});
