/** How the Task Manager page turns the readings of `rtm` into rows. Follows crates/rtm-view and rtm-gui of
 * RustTaskManager. */
import type { TaskPort, TaskProcess } from "./api.ts";

/** Three digits at most, as rtm writes sizes: "9.8 MiB", "120 MiB". */
export function size(n: number): string {
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let unit = 0;
  while (n >= 999.5 && unit + 1 < units.length) {
    n /= 1024;
    unit += 1;
  }
  return `${n.toFixed(unit > 0 && n < 99.95 ? 1 : 0)} ${units[unit]}`;
}

export const rate = (n: number) => `${size(n)}/s`;
export const percent = (n: number) => `${n.toFixed(n < 99.95 ? 1 : 0)}%`;
/** A dash for what the system does not tell. */
export const known = (n: number | null, as: (n: number) => string) => (n === null ? "—" : as(n));

export type Sort =
  | "name"
  | "pid"
  | "user"
  | "cpu"
  | "memory"
  | "disk"
  | "read"
  | "write"
  | "threads";
/** Text goes up from A, and numbers go down from the largest. */
export const startsDescending = (sort: Sort) => !["name", "pid", "user"].includes(sort);

export interface Row {
  id: string;
  name: string;
  /** Indentation: a member of an open group, or a child in the tree. */
  depth: number;
  /** How many processes the row stands for. */
  count: number;
  /** The process itself, or the first of a group. */
  process: TaskProcess;
  group: boolean;
  cpu: number | null;
  memory: number | null;
  read: number | null;
  write: number | null;
  threads: number;
}

const add = (a: number | null, b: number | null) => (a === null ? b : b === null ? a : a + b);

function single(p: TaskProcess, depth = 0): Row {
  return {
    id: `${p.pid}`,
    name: p.name,
    depth,
    count: 1,
    process: p,
    group: false,
    cpu: p.cpu_percent,
    memory: p.memory,
    read: p.read_rate,
    write: p.write_rate,
    threads: p.threads,
  };
}

function compare(sort: Sort, descending: boolean): (a: Row, b: Row) => number {
  const value = (r: Row): string | number => {
    if (sort === "name") return r.name.toLowerCase();
    if (sort === "user") return r.process.user.toLowerCase();
    if (sort === "pid") return r.process.pid;
    if (sort === "disk") return add(r.read, r.write) ?? -1;
    return r[sort] ?? -1;
  };
  return (a, b) => {
    const x = value(a);
    const y = value(b);
    const order = x < y ? -1 : x > y ? 1 : 0;
    // Equal rows keep their place between samples; among idle ones the larger is more interesting.
    return (
      (descending ? -order : order) ||
      (b.memory ?? -1) - (a.memory ?? -1) ||
      a.process.pid - b.process.pid
    );
  };
}

/** The kernel's own threads on Linux: kthreadd and what it starts. */
export const isKernel = (p: TaskProcess) => p.pid === 2 || p.parent === 2;

export function matches(p: TaskProcess, search: string): boolean {
  const needle = search.trim().toLowerCase();
  return [p.name, p.command, p.user, `${p.pid}`].some((s) => s.toLowerCase().includes(needle));
}

export interface View {
  layout: "apps" | "users" | "tree" | "list";
  sort: Sort;
  descending: boolean;
  search: string;
  /** Names of the groups that are open. */
  open: ReadonlySet<string>;
}

export function rows(processes: TaskProcess[], view: View): Row[] {
  const order = compare(view.sort, view.descending);
  const found = processes.filter((p) => matches(p, view.search));
  if (view.layout === "list") return found.map((p) => single(p)).sort(order);
  if (view.layout === "tree") return tree(processes, view.search, order);

  const byUser = view.layout === "users";
  const groups = new Map<string, TaskProcess[]>();
  for (const p of found) {
    const key = byUser ? p.user : p.name;
    const members = groups.get(key);
    if (members) members.push(p);
    else groups.set(key, [p]);
  }
  const heads = [...groups].map(([key, members]) => {
    // The oldest process stands for the group, as far as process IDs tell.
    members.sort((a, b) => a.pid - b.pid);
    const head = members
      .map((p) => single(p))
      .reduce((sum, r) => ({
        ...sum,
        cpu: add(sum.cpu, r.cpu),
        memory: add(sum.memory, r.memory),
        read: add(sum.read, r.read),
        write: add(sum.write, r.write),
        threads: sum.threads + r.threads,
      }));
    // One process of a user still belongs under the user; one process of an app is just itself.
    if (members.length < (byUser ? 1 : 2)) return { key, members, head };
    return {
      key,
      members,
      head: {
        ...head,
        id: `group:${key}`,
        name: byUser ? key || "Not known" : key,
        count: members.length,
        group: true,
      },
    };
  });
  heads.sort((a, b) => order(a.head, b.head));
  return heads.flatMap(({ key, members, head }) =>
    head.group && view.open.has(key)
      ? [head, ...members.map((p) => single(p, 1)).sort(order)]
      : [head],
  );
}

/** Each process below the one that started it. A search keeps the parents of what it finds. */
function tree(processes: TaskProcess[], search: string, order: (a: Row, b: Row) => number): Row[] {
  const byPid = new Map(processes.map((p) => [p.pid, p]));
  const shown = new Set<number>();
  for (const p of processes.filter((p) => matches(p, search))) {
    for (let at: TaskProcess | undefined = p; at && !shown.has(at.pid); at = byPid.get(at.parent))
      shown.add(at.pid);
  }
  const children = new Map<number, TaskProcess[]>();
  const roots: TaskProcess[] = [];
  for (const p of processes) {
    if (!shown.has(p.pid)) continue;
    if (p.parent !== p.pid && shown.has(p.parent)) {
      const list = children.get(p.parent);
      if (list) list.push(p);
      else children.set(p.parent, [p]);
    } else roots.push(p);
  }
  const out: Row[] = [];
  const walk = (list: TaskProcess[], depth: number) => {
    for (const row of list.map((p) => single(p, depth)).sort(order)) {
      out.push(row);
      walk(children.get(row.process.pid) ?? [], depth + 1);
    }
  };
  walk(roots, 0);
  return out;
}

export interface PortRow extends TaskPort {
  port: number;
  address: string;
}

/** By port. "Open" is a socket that waits: listening, or UDP without a peer. */
export function ports(list: TaskPort[], openOnly: boolean, search: string): PortRow[] {
  const needle = search.trim().toLowerCase();
  return list
    .filter((c) => !openOnly || c.state === "Listening" || (c.state === "" && c.remote === null))
    .filter((c) => [c.local, c.remote ?? "", c.name].some((s) => s.toLowerCase().includes(needle)))
    .map((c) => {
      const colon = c.local.lastIndexOf(":");
      return {
        ...c,
        port: Number(c.local.slice(colon + 1)),
        address: c.local.slice(0, colon).replace(/^\[|\]$/g, ""),
      };
    })
    .sort((a, b) => a.port - b.port || a.local.localeCompare(b.local));
}
