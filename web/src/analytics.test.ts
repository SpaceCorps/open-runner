import { describe, expect, test } from "vite-plus/test";

import { percent, round, sum, taskPrompt, timeTicks } from "./analytics.ts";

const job = { repository: "acme/app", job: "cargo", recent: [] };

describe("analytics", () => {
  test("the total line counts runs, not jobs, for its average", () => {
    const jobs = [
      { ...job, runs: 3, failed: 1, total_s: 300, avg_s: 100, max_s: 200 },
      { ...job, job: "web", runs: 1, failed: 0, total_s: 500, avg_s: 500, max_s: 500 },
    ];
    expect(sum(jobs)).toEqual({ runs: 4, failed: 1, total_s: 800, avg_s: 200, max_s: 500 });
    expect(sum([])).toEqual({ runs: 0, failed: 0, total_s: 0, avg_s: 0, max_s: 0 });
  });

  test("the y axis has round times that reach the highest", () => {
    expect(timeTicks(0)).toEqual([0]);
    expect(timeTicks(50)).toEqual([0, 15, 30, 45, 60]);
    expect(timeTicks(3 * 3600)).toEqual([0, 3600, 7200, 10800]);
    for (const highest of [1, 90, 1000, 18000, 500_000]) {
      const values = timeTicks(highest);
      expect(values.at(-1)).toBeGreaterThanOrEqual(highest);
      expect(values.length).toBeLessThan(7);
    }
  });

  test("times and shares", () => {
    expect([0, 45, 600, 5400, 150].map(round)).toEqual(["0", "45s", "10m", "1h 30m", "2m 30s"]);
    expect([0, 0.004, 0.416, 1].map(percent)).toEqual(["0%", "<1%", "42%", "100%"]);
  });

  test("the task for a coding agent names the job and the change", () => {
    const prompt = taskPrompt("acme/app", "cargo", {
      title: "Run the test programs in parallel",
      why: "1725 of them run one after another.",
      saves_minutes: 90,
      change: "cargo nextest run",
      effort: "small",
      risk: "Tests that share a port may clash.",
    });
    for (const part of ["acme/app", '"cargo"', "cargo nextest run", "1h 30m", "share a port"])
      expect(prompt).toContain(part);
  });
});
