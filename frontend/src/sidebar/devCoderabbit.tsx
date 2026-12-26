// Dev-only preview of the pull request panel with SAMPLE data (never shipped: not a Tauri window). Shows the real panel in
// the sidebar's own frame at a chosen width and at the height it has on a 1440 x 900 screen (`?w=460` picks a width).
import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import { CodeRabbitPanel } from "./CodeRabbitPanel";
import { SvBar } from "./kit/system";
import { assistantHeader } from "./assistantMeta";
import "./sidebar.css";
import "./coderabbit.css";
import "./unified.css";
import "./views/research/research.css";
import "./assistant-system.css";

const REVIEW = {
  prNumber: 37, repo: "owner/repository", title: "The app says why it did not hear a command, and forgets a closed agent",
  headBranch: "fix/speech-engine-survives-a-moved-folder", baseBranch: "main", verdict: "REQUEST_CHANGES",
  summary: "Sample text: two separate fixes, one commit each. Commands that were not heard now get their reason as a reply.",
  walkthrough: [], stats: { filesChanged: 33, additions: 1560, deletions: 108 },
  failedCheck: { name: "offline (windows-latest) · Remove safety rules and require assertion failures", url: "https://github.com/owner/repository/actions" },
  findings: [
    { id: "cr-1", file: "src-tauri/src/agent_lifecycle_runtime.rs", lineRange: "121-134", severity: "critical", title: "Connection leak on error.",
      description: "Sample finding. The lease is dropped without recycling.", suggestedCode: "let lease = pool.recycle(connection).await?;" },
    { id: "cr-2", file: "scripts/checks.py", lineRange: "16", severity: "minor", title: "The anchor matches twice.", description: "Sample finding." },
  ],
};
const PRS = {
  mode: "pr_list", repo: "owner/repository", activePrs: [
    { prNumber: 36, title: "Feature programme: focus mode, notifications", author: "sample-user", headBranch: "feat/x", baseBranch: "main", verdict: "NOT_REVIEWED", issuesSummary: "Not reviewed by CodeRabbit yet", updatedAt: "" },
    { prNumber: 37, title: REVIEW.title, author: "sample-user", headBranch: REVIEW.headBranch, baseBranch: "main", verdict: "REQUEST_CHANGES", issuesSummary: "Reviewed by CodeRabbit", updatedAt: "" },
  ],
};

let cb = 0;
(window as any).__TAURI_INTERNALS__ = {
  transformCallback: () => ++cb,
  invoke: (cmd: string) => Promise.resolve(cmd === "coderabbit_review_pr" ? REVIEW : undefined),
};

const WIDTHS: [number, string][] = [[595, "Now"], [520, "Like answers"], [460, "New"], [400, "Like Settings"]];

function Preview() {
  const [width, setWidth] = useState(Number(new URLSearchParams(location.search).get("w")) || 460);
  const header = assistantHeader("pr-review", { repo: REVIEW.repo, prNumber: REVIEW.prNumber });
  return (
    <>
      <nav style={{ display: "flex", flexWrap: "wrap", gap: 8, padding: 12 }}>
        {WIDTHS.map(([w, name]) => (
          <button key={w} type="button" aria-pressed={w === width} onClick={() => setWidth(w)}
            style={{ font: "inherit", padding: "6px 14px", borderRadius: 999, border: "1px solid var(--ui-border-strong)", cursor: "pointer",
              background: w === width ? "var(--ui-text-primary)" : "var(--ui-surface-card)", color: w === width ? "var(--ui-surface-app)" : "var(--ui-text-primary)" }}>
            {name} · {w}
          </button>
        ))}
      </nav>
      <div id="panel" style={{ width, height: 860, margin: "0 12px 12px auto" }}>
        <div className="sidebar-card sv sv-view mode--coderabbit font-size--md">
          <SvBar icon={header.icon} title={header.title} subtitle={header.subtitle} />
          <div className="sidebar-response"><CodeRabbitPanel data={(location.search.includes("list") ? PRS : REVIEW) as never} /></div>
        </div>
      </div>
    </>
  );
}

document.documentElement.style.overflow = document.body.style.overflow = "auto";
document.body.style.background = "var(--ui-surface-sunken)";
createRoot(document.getElementById("root")!).render(<StrictMode><Preview /></StrictMode>);
