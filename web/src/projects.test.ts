import { describe, expect, test } from "vite-plus/test";

import type { CostJob } from "./pricing.ts";
import {
  along,
  assign,
  every,
  folderKey,
  grouped,
  leading,
  place,
  projectOf,
  ruled,
  type Project,
} from "./projects.ts";

const project = (name: string, more: Partial<Project> = {}): Project => ({
  name,
  organizations: [],
  repositories: [],
  folders: [],
  ...more,
});
const job = (more: Partial<CostJob>): CostJob => ({
  id: "j",
  kind: "open-runner",
  owner: "acme",
  repository: "acme/shop",
  folder: "",
  state: "done",
  started: 0,
  ended: 60,
  cpus: 4,
  cpu_seconds: 100,
  peak_bytes: null,
  runner: "PC",
  title: "test",
  ...more,
});
const price = { per_minute: 0.006, vcpus: 2 };

// The same cases as in tests/projects-tests.
const all = [
  project("Org", { organizations: ["acme"] }),
  project("Repo", { repositories: ["acme/shop"] }),
  project("Folder", { folders: ["D:\\git\\acme"] }),
  project("Deeper", { folders: ["d:/git/acme/shop/web/"] }),
];

describe("projects", () => {
  test("the most specific rule wins", () => {
    const of = (owner: string, repository: string, folder: string) =>
      projectOf({ owner, repository, folder }, all);
    expect(of("Acme", "Acme/other", "")).toBe("Org");
    expect(of("acme", "acme/Shop", "")).toBe("Repo");
    expect(of("acme", "acme/shop", "D:/Git/Acme/shop")).toBe("Folder");
    expect(of("acme", "acme/shop", "D:\\git\\acme\\shop\\web")).toBe("Deeper");
    expect(of("other", "other/x", "D:\\git\\acme")).toBe("Folder");
    expect(of("other", "other/x", "D:\\git\\acme-two")).toBe("");
    expect(of("", "acme/shop", "")).toBe("");
  });

  test("case counts outside Windows", () => {
    const unix = [project("P", { folders: ["/home/Ann/work"] })];
    expect(projectOf({ owner: "", repository: "x", folder: "/home/Ann/work/a" }, unix)).toBe("P");
    expect(projectOf({ owner: "", repository: "x", folder: "/home/ann/work" }, unix)).toBe("");
    expect(folderKey("\\\\Server\\Share\\")).toBe("//server/share");
  });

  test("a rule is in one project at a time", () => {
    const moved = assign(all, "folders", "d:/GIT/acme", "Org");
    expect(ruled(moved, "folders", "D:\\git\\acme")).toBe("Org");
    expect(moved.find((p) => p.name === "Folder")?.folders).toEqual([]);
    const made = assign(moved, "organizations", "ACME", "New");
    expect(made.map((p) => [p.name, p.organizations])).toContainEqual(["New", ["ACME"]]);
    expect(ruled(assign(made, "organizations", "acme", ""), "organizations", "acme")).toBe("");
  });

  test("the steps of the breakdown", () => {
    const jobs = [
      job({ id: "a", folder: "D:\\git\\shop" }),
      job({ id: "b", folder: "d:/git/shop/" }),
      job({ id: "c", kind: "github" }),
      job({ id: "d", owner: "", repository: "scratch" }),
    ];
    expect(jobs.map(place)).toEqual(["fd:/git/shop", "fd:/git/shop", "", "nscratch"]);
    const ids = along(
      jobs,
      [
        { kind: "project", value: "Repo", label: "Repo" },
        { kind: "organization", value: "acme", label: "acme" },
        { kind: "repository", value: "acme/shop", label: "acme/shop" },
        { kind: "folder", value: "fd:/git/shop", label: "shop" },
      ],
      all,
    ).map((j) => j.id);
    expect(ids).toEqual(["a", "b"]);
  });

  test("groups and the lines of the graph, the most expensive first", () => {
    const jobs = Array.from({ length: 7 }, (_, i) =>
      job({ owner: `o${i}`, cpu_seconds: 1000 * (i + 1) }),
    );
    expect(grouped(jobs, (j) => j.owner, price, price)[0]).toMatchObject({ key: "o6", jobs: 1 });
    expect(leading(jobs, (j) => j.owner, price)).toEqual(["o6", "o5", "o4", "o3", "o2"]);
  });
});

test("every key can be picked, also a project without a job", () => {
  const prices = { per_minute: 0.006, vcpus: 2 };
  expect(every([], () => "", prices, ["Mobile", "Docs"])).toEqual(["Docs", "Mobile"]);
});
