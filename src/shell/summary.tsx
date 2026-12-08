import type { Issue } from "../api";

/** What a game's badges count: its problems and the updates waiting for its profile. */
export interface Summary {
  errors: number;
  warnings: number;
  updates: number;
}

export function summarize(issues: Issue[], updates: number): Summary {
  let errors = 0;
  let warnings = 0;
  for (const i of issues) {
    if (i.severity === "error") errors++;
    else if (i.severity === "warning") warnings++;
  }
  return { errors, warnings, updates };
}

export function summaryText({ errors, warnings, updates }: Summary): string {
  const n = (count: number, one: string) => (count ? `${count} ${one}${count === 1 ? "" : "s"}` : "");
  return [n(errors + warnings, "problem"), n(updates, "update")].filter(Boolean).join(" · ") || "No problems or updates";
}

/** One number for a summary: errors first, then warnings, then updates. */
export function SummaryBadge({ summary, className = "nav-badge" }: { summary: Summary | null; className?: string }) {
  if (!summary) return null;
  const title = summaryText(summary);
  if (summary.errors) return <span className={className} title={title}>{summary.errors}</span>;
  if (summary.warnings) return <span className={`${className} warn`} title={title}>{summary.warnings}</span>;
  if (summary.updates) return <span className={`${className} info`} title={title}>{summary.updates}</span>;
  return null;
}
