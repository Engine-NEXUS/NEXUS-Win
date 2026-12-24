import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ReviewBody, type CodeRabbitReviewData, isReview } from "./CodeRabbitPanel";

describe("CodeRabbit panel", () => {
  it("tells a review from a PR list", () => {
    expect(isReview({ mode: "pr_list", activePrs: [] })).toBe(false);
    expect(isReview({ findings: [] } as never)).toBe(true);
  });

  it("says which check failed, because the panel is the only sign of it", () => {
    const review = {
      prNumber: 7, repo: "me/app", title: "Add login", headBranch: "login", baseBranch: "main", verdict: "NOT_REVIEWED",
      summary: "", walkthrough: [], findings: [], stats: { filesChanged: 1, additions: 2, deletions: 3 },
    } as CodeRabbitReviewData;
    const html = (r: CodeRabbitReviewData) => renderToStaticMarkup(createElement(ReviewBody, { review: r }));
    expect(html(review)).not.toContain("Check failed");
    const failed = html({ ...review, failedCheck: { name: "test (windows): cargo test", url: "https://github.com/me/app/actions/runs/1" } });
    expect(failed).toContain("Check failed");
    expect(failed).toContain("test (windows): cargo test");
    expect(failed).toContain("Open it on GitHub");
    expect(html({ ...review, failedCheck: { name: "x", url: "https://evil.example/" } })).not.toContain("Open it on GitHub");
  });
});
