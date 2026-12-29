import { describe, expect, test } from "vite-plus/test";

import type { TaskPort, TaskProcess } from "./api.ts";
import { ports, rows, size, type View } from "./tasks.ts";

const process = (pid: number, name: string, more: Partial<TaskProcess> = {}): TaskProcess => ({
  pid,
  parent: 1,
  name,
  command: `/bin/${name}`,
  user: "me",
  state: "Idle",
  threads: 1,
  cpu_percent: 1,
  memory: 10,
  read_rate: null,
  write_rate: null,
  ...more,
});

const view = (more: Partial<View>): View => ({
  layout: "apps",
  sort: "cpu",
  descending: true,
  search: "",
  open: new Set(),
  ...more,
});

const list = [
  process(1, "init", { parent: 0, user: "root", cpu_percent: 0 }),
  process(20, "rustc", { cpu_percent: 5, read_rate: 3, write_rate: 1 }),
  process(21, "rustc", { cpu_percent: 7, parent: 20 }),
  process(30, "bash", { cpu_percent: 2 }),
];

describe("rows", () => {
  test("processes of the same name share a row with their sums", () => {
    const found = rows(list, view({}));
    expect(found.map((r) => [r.name, r.count])).toEqual([
      ["rustc", 2],
      ["bash", 1],
      ["init", 1],
    ]);
    expect([found[0]!.cpu, found[0]!.memory, found[0]!.read, found[1]!.read]).toEqual([
      12,
      20,
      3,
      null,
    ]);
    expect(rows(list, view({ open: new Set(["rustc"]) })).map((r) => r.id)).toEqual([
      "group:rustc",
      "21",
      "20",
      "30",
      "1",
    ]);
  });

  test("users, and the tree with the parents of what is found", () => {
    expect(rows(list, view({ layout: "users" })).map((r) => [r.name, r.count])).toEqual([
      ["me", 3],
      ["root", 1],
    ]);
    expect(rows(list, view({ layout: "tree", search: "21" })).map((r) => [r.id, r.depth])).toEqual([
      ["1", 0],
      ["20", 1],
      ["21", 2],
    ]);
  });
});

test("ports by number, open ones only when asked", () => {
  const port = (local: string, state: string, remote: string | null = null): TaskPort => ({
    protocol: state ? "TCP" : "UDP",
    local,
    remote,
    state,
    pid: null,
    name: "",
  });
  const all = [
    port("[::]:80", "Listening"),
    port("1.2.3.4:22", "Established", "5.6.7.8:9"),
    port("0.0.0.0:53", ""),
  ];
  expect(ports(all, true, "").map((p) => [p.port, p.address])).toEqual([
    [53, "0.0.0.0"],
    [80, "::"],
  ]);
  expect(ports(all, false, "5.6.7").map((p) => p.port)).toEqual([22]);
});

test("sizes have three digits at most", () => {
  expect([size(0), size(1000), size(120 * 1024 ** 2)]).toEqual(["0 B", "1.0 KiB", "120 MiB"]);
});
