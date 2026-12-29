import { expect, test } from "vite-plus/test";

import type { Overview } from "./api.ts";
import { allJobs } from "./rows.ts";

test("one list: active jobs first, then the newest, whoever made them", () => {
  const own = (id: string, state: string, started: number | null) => ({ id, state, started });
  const github = (job: string, state: string, started: number, repo = "", run = "") => ({
    job,
    state,
    started,
    repo,
    run,
    runner: "r1",
    workflow: "",
    branch: "",
  });
  const rows = allJobs({
    jobs: [own("new", "done", 50), own("waits", "queued", null), own("old", "done", 10)],
    runners: {
      runners: [],
      jobs: [github("web", "failed", 30, "o/a", "7"), github("long", "running", 5)],
    },
  } as unknown as Overview);
  expect(rows.map((r) => r.key)).toEqual(["waits", "r1 5", "new", "r1 30", "old"]);
  expect(rows[3]).toMatchObject({ project: "a", href: "https://github.com/o/a/actions/runs/7" });
  expect(rows[1]).toMatchObject({ project: "—", href: "", source: "GitHub Actions" });
});
