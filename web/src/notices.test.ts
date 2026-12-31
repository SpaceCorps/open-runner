import { describe, expect, test } from "vite-plus/test";

import type { Job, Overview } from "./api.ts";
import { label, notices } from "./notices.ts";

const job = (more: Partial<Job>) =>
  ({
    id: "a",
    state: "disk-full",
    project: "app",
    disk_mb: 51200,
    mem_mb: 4096,
    ended: 1000,
    ...more,
  }) as Job;
const box = { now: 2000, disk_mb: 1000, disk_free_mb: 500, budget_auto: false };
const overview = (jobs: Job[], more: Partial<typeof box> = {}) =>
  ({ box: { ...box, ...more }, jobs }) as unknown as Overview;
const none = new Set<string>();

describe("notices", () => {
  test("a full project offers twice its limit and a clean-up", () => {
    const [notice] = notices(overview([job({ why: "repo:51200", disk_mb: 40960 })]), none);
    expect(notice?.title).toBe("app ran out of disk");
    expect(notice?.fixes.map(label)).toEqual(["Raise its limit to 100 GB", "Clean up its storage"]);
  });

  test("a job over its own --disk is not offered the project's limit", () => {
    const [notice] = notices(overview([job({})]), none);
    expect(notice?.advice).toContain("--disk");
    expect(notice?.fixes.map(label)).toEqual(["Clean up its storage"]);
  });

  test("one per project and reason, the newest, and none that were dismissed", () => {
    const jobs = [job({ id: "old", ended: 900 }), job({ id: "new" })];
    expect(notices(overview(jobs), none).map((n) => n.key)).toEqual(["new"]);
    expect(notices(overview(jobs), new Set(["new"]))).toEqual([]);
  });

  test("good jobs, ordinary failures and old ones say nothing", () => {
    const jobs = [job({ state: "done" }), job({ state: "failed" })];
    expect(notices(overview(jobs), none)).toEqual([]);
    expect(notices(overview([job({})], { now: 200_000 }), none)).toEqual([]);
  });

  test("a rejected job and a nearly full machine", () => {
    const found = notices(overview([job({ state: "rejected" })], { disk_free_mb: 50 }), none);
    expect(found.map((n) => n.fixes[0]?.do)).toEqual(["docker", "auto-budget"]);
  });
});
