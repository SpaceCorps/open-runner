import { expect, test } from "vite-plus/test";

import type { ActionJob, Overview } from "./api.ts";
import { allJobs, lastPart } from "./rows.ts";

test("one list: active jobs first, then the newest, whoever made them", () => {
  const own = (id: string, state: string, started: number | null) => ({
    id,
    state,
    started,
    project: "mm1",
    folder: "",
    repository: "",
  });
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
  expect(rows[3]).toMatchObject({ place: "a", href: "https://github.com/o/a/actions/runs/7" });
  expect(rows[1]).toMatchObject({ place: "—", href: "", source: "GitHub Actions" });
});

test("a job is named after its repository, else its folder, else its project", () => {
  const job = (folder: string, repository: string) => ({
    id: "1",
    state: "done",
    started: 1,
    project: "probe",
    folder,
    repository,
  });
  const row = (folder: string, repository: string) =>
    allJobs({
      jobs: [job(folder, repository)],
      runners: { runners: [], jobs: [] },
    } as unknown as Overview)[0];
  expect(row("C:\\git\\x\\probe", "o/name")).toMatchObject({
    place: "name",
    detail: "o/name\nC:\\git\\x\\probe",
  });
  expect(row("C:\\temp\\it's $(x)", "")).toMatchObject({
    place: "it's $(x)",
    detail: "C:\\temp\\it's $(x)",
  });
  expect(row("", "")).toMatchObject({ place: "probe", detail: "probe" });
});

test("the last part of a path", () => {
  const cases = [
    ["/home/a/probe", "probe"],
    ["/home/a/probe/", "probe"],
    ["/home/a/back\\slash", "back\\slash"],
    ["C:\\Users\\a\\mm1", "mm1"],
    ["\\\\host\\share\\dir", "dir"],
    ["C:\\", "C:\\"],
    ["/", "/"],
    ["", ""],
  ];
  for (const [path = "", last] of cases) expect(lastPart(path)).toBe(last);
});

test("queued GitHub jobs wait at the top, unless a runner has taken them since", () => {
  const url = (run: number) => `https://github.com/o/a/actions/runs/${run}/job/1`;
  const queued = (job: string, run: number) =>
    ({ repo: "o/a", workflow: "CI", branch: "main", job, url: url(run) }) as ActionJob;
  const rows = allJobs(
    {
      jobs: [],
      runners: {
        jobs: [{ job: "taken", repo: "o/a", run: "7", state: "running", started: 5, runner: "r" }],
      },
    } as unknown as Overview,
    [queued("waits", 8), queued("taken", 7)],
  );
  expect(rows.map((r) => [r.name, r.state])).toEqual([
    ["CI / waits", "queued"],
    ["taken", "running"],
  ]);
  expect(rows[0]).toMatchObject({ place: "a", detail: "o/a · main", href: url(8) });
});
