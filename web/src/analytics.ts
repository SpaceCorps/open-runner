/** The sums, labels and texts of the Analytics page. */
import type { AnalyticsJob, Hotspot, Suggestion } from "./api.ts";

export interface Sum {
  runs: number;
  failed: number;
  total_s: number;
  avg_s: number;
  max_s: number;
}

/** All jobs together. The average is that of a run, not of the jobs' averages. */
export function sum(jobs: AnalyticsJob[]): Sum {
  const runs = jobs.reduce((n, j) => n + j.runs, 0);
  const total_s = jobs.reduce((n, j) => n + j.total_s, 0);
  return {
    runs,
    failed: jobs.reduce((n, j) => n + j.failed, 0),
    total_s,
    avg_s: runs ? total_s / runs : 0,
    max_s: Math.max(0, ...jobs.map((j) => j.max_s)),
  };
}

const STEPS = [
  1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1200, 1800, 3600, 7200, 10800, 21600, 43200, 86400,
];

/** Values in seconds from 0 to at least `highest`, in round steps of a clock, about four of them. */
export function timeTicks(highest: number, steps = 4): number[] {
  if (!(highest > 0)) return [0];
  const rough = highest / steps;
  const step = STEPS.find((s) => s >= rough) ?? Math.ceil(rough / 86400) * 86400;
  return Array.from({ length: Math.ceil(highest / step) + 1 }, (_, i) => i * step);
}

/** A time without the parts that are zero: "10m", "1h 30m", "45s". */
export function round(seconds: number): string {
  const s = Math.round(seconds);
  const parts = [
    [Math.floor(s / 3600), "h"],
    [Math.floor((s % 3600) / 60), "m"],
    [s % 60, "s"],
  ] as const;
  return (
    parts
      .filter(([n]) => n)
      .map(([n, unit]) => `${n}${unit}`)
      .join(" ") || "0"
  );
}

/** "42%" of a share from 0 to 1. What is there but small is not shown as nothing. */
export function percent(share: number): string {
  const p = share * 100;
  return p > 0 && p < 1 ? "<1%" : `${Math.round(p)}%`;
}

export const KINDS: Record<Hotspot["kind"], string> = {
  test_program: "Test program",
  slow_test: "Slow test",
  build: "Build",
  quiet_gap: "Quiet gap",
};

/** A prompt for a coding agent that makes one suggested change. */
export function taskPrompt(repository: string, job: string, suggestion: Suggestion): string {
  const saves =
    suggestion.saves_minutes > 0
      ? `Expected saving: about ${round(suggestion.saves_minutes * 60)} for each run.`
      : "";
  return [
    `Make the GitHub Actions job "${job}" of the repository ${repository} faster.`,
    `Task: ${suggestion.title}`,
    `Why: ${suggestion.why}`,
    `Suggested change (a proposal from an AI: check it against the code before you use it):\n${suggestion.change}`,
    [`Risk: ${suggestion.risk}`, `Effort: ${suggestion.effort}`, saves].filter(Boolean).join("\n"),
    "Work on a branch and open a pull request. Keep the same tests running: do not skip or delete any to save time. Compare the job's duration before and after, and report both.",
  ].join("\n\n");
}
