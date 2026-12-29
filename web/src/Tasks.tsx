import { useEffect, useState, type ReactNode } from "react";
import {
  Button,
  Callout,
  Card,
  cn,
  Input,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  typeScale,
} from "@spacecorps/components/ui";
import { ChevronDown, ChevronRight } from "lucide-react";

import { api, SignedOut, type Overview, type Tasks, type TaskStatus } from "./api.ts";
import { Meter, text } from "./parts.tsx";
import {
  isKernel,
  known,
  percent,
  ports,
  rate,
  rows,
  size,
  startsDescending,
  type Row,
  type Sort,
  type View,
} from "./tasks.ts";

/** The pages of RustTaskManager that its command line tool has the data for. */
const TABS = ["Processes", "Performance", "Ports", "Users", "Details"] as const;
type Tab = (typeof TABS)[number];
/** Readings kept for the charts: two minutes. */
const WINDOW = 60;

type Reading = Exclude<Tasks, { missing: true }>;

/** Asks every two seconds after the last answer, while the page is visible. */
function useTasks(machine: string) {
  const [latest, setLatest] = useState<Tasks>();
  const [history, setHistory] = useState<TaskStatus[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    let timer = 0;
    let over = false;
    const look = async () => {
      if (!document.hidden) {
        try {
          const found = await api.tasks(machine);
          if (!over) {
            setLatest(found);
            if (!found.missing) setHistory((h) => [...h.slice(1 - WINDOW), found.status]);
            setError("");
          }
        } catch (e) {
          // The overview, which is asked for as well, notices a lost session.
          if (!over && !(e instanceof SignedOut)) setError(text(e));
        }
      }
      if (!over) timer = window.setTimeout(() => void look(), 2000);
    };
    void look();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [machine]);
  return { latest, history, error };
}

export function TaskManager({ overview, machine }: { overview: Overview; machine: string }) {
  const [tab, setTab] = useState<Tab>("Processes");
  const workers = overview.box.workers;
  const label = (name: string) => (name === "local" ? `${overview.box.name} (the box)` : name);

  return (
    <div className="flex flex-col gap-3 p-4 md:p-6">
      <nav aria-label="Machine" className="flex flex-wrap items-center gap-2">
        <span className={cn(typeScale.caption, "text-muted-foreground")}>Machine</span>
        {(workers.length ? workers.map((w) => w.name) : ["local"]).map((name) => (
          <Button key={name} asChild size="sm" variant={name === machine ? "default" : "outline"}>
            <a href={`#/tasks/${name}`} aria-current={name === machine ? "page" : undefined}>
              {label(name)}
              {workers.find((w) => w.name === name)?.online === false ? " (offline)" : null}
            </a>
          </Button>
        ))}
      </nav>
      {/* Another machine starts with its own readings and charts. */}
      <Machine key={machine} machine={machine} tab={tab} setTab={setTab} />
    </div>
  );
}

function Machine({
  machine,
  tab,
  setTab,
}: {
  machine: string;
  tab: Tab;
  setTab: (t: Tab) => void;
}) {
  const { latest, history, error } = useTasks(machine);
  const [search, setSearch] = useState("");

  return (
    <>
      {error ? (
        <Callout variant="error" title="Can't read this machine">
          {error}
        </Callout>
      ) : null}
      {!latest ? (
        error ? null : (
          <p className="text-muted-foreground">Reading…</p>
        )
      ) : latest.missing ? (
        <Card className="flex flex-col gap-2 p-8">
          <p>
            RustTaskManager’s command line tool is not installed on <strong>{latest.host}</strong>.
            Run this there, as the user Open Runner logs in as:
          </p>
          <code className="break-all">
            cargo install --locked --git https://github.com/SpaceCorps/RustTaskManager rtm-cli
          </code>
        </Card>
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div role="tablist" aria-label="Task manager" className="flex flex-wrap gap-1">
              {TABS.map((t) => (
                <Button
                  key={t}
                  role="tab"
                  aria-selected={t === tab}
                  size="sm"
                  variant={t === tab ? "secondary" : "ghost"}
                  onClick={() => {
                    setTab(t);
                    setSearch("");
                  }}
                >
                  {t}
                </Button>
              ))}
            </div>
            {tab === "Performance" ? null : (
              <Input
                type="search"
                aria-label="Search"
                placeholder={
                  tab === "Ports"
                    ? "Type a port, address or name to search"
                    : "Type a name, user or PID to search"
                }
                className="w-80 max-w-full"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            )}
          </div>
          {tab === "Performance" ? (
            <Performance reading={latest} history={history} />
          ) : tab === "Ports" ? (
            <Ports reading={latest} search={search} />
          ) : (
            <Processes key={tab} reading={latest} search={search} kind={tab} />
          )}
        </>
      )}
    </>
  );
}

interface Column {
  name: string;
  sort?: Sort;
  right?: boolean;
  /** The use of the whole machine, above the column. */
  total?: string;
  cell: (row: Row) => ReactNode;
}

function Processes(props: {
  reading: Reading;
  search: string;
  kind: "Processes" | "Users" | "Details";
}) {
  const { reading, kind } = props;
  const { status } = reading;
  const [sort, setSort] = useState<Sort>("cpu");
  const [descending, setDescending] = useState(true);
  const [byTree, setByTree] = useState(false);
  const [kernel, setKernel] = useState(kind === "Details");
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const layout: View["layout"] =
    kind === "Details" ? "list" : kind === "Users" ? "users" : byTree ? "tree" : "apps";
  const processes = kernel ? reading.processes : reading.processes.filter((p) => !isKernel(p));
  const shown = rows(processes, { layout, sort, descending, search: props.search, open });
  const toggle = (name: string) => {
    const next = new Set(open);
    if (!next.delete(name)) next.add(name);
    setOpen(next);
  };

  const name: Column = {
    name: kind === "Users" ? "User" : "Name",
    sort: kind === "Users" ? "user" : "name",
    cell: (r) => {
      const key = r.id.slice("group:".length);
      const opened = open.has(key);
      return (
        <span
          className="flex items-center gap-1"
          style={{ paddingLeft: `${r.depth * 1.25}rem` }}
          title={r.name}
        >
          {r.group ? (
            <button
              type="button"
              aria-expanded={opened}
              className="flex items-center gap-1 rounded-sm"
              onClick={() => toggle(key)}
            >
              {opened ? <ChevronDown className="size-4" /> : <ChevronRight className="size-4" />}
              <span className="max-w-64 truncate">{r.name}</span>
              <span className="text-muted-foreground">({r.count})</span>
            </button>
          ) : (
            <span className="max-w-64 truncate pl-5">{r.name}</span>
          )}
        </span>
      );
    },
  };
  const stateColumn: Column = {
    name: "Status",
    cell: (r) => (r.group ? "" : r.process.state === "Idle" ? "" : r.process.state),
  };
  const cpu: Column = {
    name: "CPU",
    sort: "cpu",
    right: true,
    cell: (r) => known(r.cpu, percent),
  };
  const memory: Column = {
    name: "Memory",
    sort: "memory",
    right: true,
    cell: (r) => known(r.memory, size),
  };
  const command: Column = {
    name: "Command line",
    cell: (r) =>
      r.group ? null : (
        <span className="block max-w-96 truncate" title={r.process.command}>
          {r.process.command}
        </span>
      ),
  };
  const disks = status.disks.reduce((n, d) => n + d.read_rate + d.write_rate, 0);
  const columns: Column[] =
    kind === "Details"
      ? [
          name,
          { name: "PID", sort: "pid", right: true, cell: (r) => r.process.pid },
          { name: "Status", cell: (r) => r.process.state },
          { name: "User name", sort: "user", cell: (r) => r.process.user },
          cpu,
          memory,
          { name: "Read", sort: "read", right: true, cell: (r) => known(r.read, rate) },
          { name: "Write", sort: "write", right: true, cell: (r) => known(r.write, rate) },
          { name: "Threads", sort: "threads", right: true, cell: (r) => r.threads },
          command,
        ]
      : [
          name,
          stateColumn,
          { ...cpu, total: percent(status.cpu_percent) },
          { ...memory, total: percent((status.memory.used / status.memory.total) * 100) },
          {
            name: "Disk",
            sort: "disk",
            right: true,
            total: rate(disks),
            cell: (r) =>
              r.read === null && r.write === null ? "—" : rate((r.read ?? 0) + (r.write ?? 0)),
          },
          command,
        ];

  return (
    <>
      <div className={cn(typeScale.caption, "flex flex-wrap gap-4 text-muted-foreground")}>
        <span>{`${reading.processes.length} processes on ${reading.host}`}</span>
        {kind === "Processes" ? (
          <label className="flex items-center gap-1">
            <input type="checkbox" checked={byTree} onChange={(e) => setByTree(e.target.checked)} />
            Show what started what
          </label>
        ) : null}
        <label className="flex items-center gap-1">
          <input type="checkbox" checked={kernel} onChange={(e) => setKernel(e.target.checked)} />
          Show parts of the kernel
        </label>
      </div>
      {shown.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">No process matches.</Card>
      ) : (
        <Card className="overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                {columns.map((c) => (
                  <TableHead
                    key={c.name}
                    className={cn("whitespace-nowrap", c.right && "text-right")}
                    aria-sort={
                      c.sort === sort ? (descending ? "descending" : "ascending") : undefined
                    }
                  >
                    {c.total ? <span className="block text-foreground">{c.total}</span> : null}
                    {c.sort ? (
                      <button
                        type="button"
                        onClick={() => {
                          setDescending(c.sort === sort ? !descending : startsDescending(c.sort!));
                          setSort(c.sort!);
                        }}
                      >
                        {c.name}
                        {c.sort === sort ? (descending ? " ↓" : " ↑") : ""}
                      </button>
                    ) : (
                      c.name
                    )}
                  </TableHead>
                ))}
              </TableRow>
            </TableHeader>
            <TableBody>
              {shown.map((r) => (
                <TableRow key={r.id}>
                  {columns.map((c) => (
                    <TableCell
                      key={c.name}
                      className={cn("whitespace-nowrap", c.right && "text-right tabular-nums")}
                    >
                      {c.cell(r)}
                    </TableCell>
                  ))}
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </Card>
      )}
    </>
  );
}

function Ports({ reading, search }: { reading: Reading; search: string }) {
  const [openOnly, setOpenOnly] = useState(true);
  const shown = ports(reading.ports, openOnly, search);
  return (
    <>
      <label className={cn(typeScale.caption, "flex items-center gap-1 text-muted-foreground")}>
        <input type="checkbox" checked={openOnly} onChange={(e) => setOpenOnly(e.target.checked)} />
        Only open ports
      </label>
      {shown.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">
          {search ? "Nothing matches the search." : "No open ports."}
        </Card>
      ) : (
        <Card className="overflow-x-auto">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="text-right">Port</TableHead>
                <TableHead>Protocol</TableHead>
                <TableHead>Address</TableHead>
                <TableHead>Connected to</TableHead>
                <TableHead>State</TableHead>
                <TableHead>Process</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {shown.map((p, i) => (
                // Two sockets can look alike in every field.
                <TableRow key={`${p.protocol} ${p.local} ${p.remote} ${i}`}>
                  <TableCell className="text-right tabular-nums">{p.port}</TableCell>
                  <TableCell>{p.protocol}</TableCell>
                  <TableCell>{p.address}</TableCell>
                  <TableCell>{p.remote}</TableCell>
                  <TableCell className="whitespace-nowrap">{p.state}</TableCell>
                  <TableCell>
                    {p.pid === null ? (
                      <span className="text-muted-foreground">Not shown without more rights</span>
                    ) : (
                      `${p.name} ${p.pid}`
                    )}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </Card>
      )}
    </>
  );
}

/** A line over the last readings, the newest at the right. */
function Chart({ values, max, label }: { values: number[]; max: number; label: string }) {
  const top = max || Math.max(1, ...values);
  const points = values
    .map(
      (v, i) =>
        `${((WINDOW - values.length + i) / (WINDOW - 1)) * 100},${40 - (Math.min(v, top) / top) * 40}`,
    )
    .join(" ");
  return (
    <svg
      role="img"
      aria-label={label}
      viewBox="0 0 100 40"
      preserveAspectRatio="none"
      className="h-20 w-full rounded-sm border text-primary"
    >
      <polyline
        points={points}
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}

function Part(props: { name: string; value: string; children: ReactNode }) {
  return (
    <Card className="flex flex-col gap-2 p-4">
      <div className="flex justify-between gap-2">
        <span className={typeScale.body}>{props.name}</span>
        <span className="text-muted-foreground tabular-nums">{props.value}</span>
      </div>
      {props.children}
    </Card>
  );
}

function Performance({ reading, history }: { reading: Reading; history: TaskStatus[] }) {
  const { status, processes } = reading;
  const { memory } = status;
  const threads = processes.reduce((n, p) => n + p.threads, 0);
  const memoryShare = (s: TaskStatus) => (s.memory.used / s.memory.total) * 100;
  return (
    <>
      <div className="grid gap-3 lg:grid-cols-2">
        <Part name="CPU" value={percent(status.cpu_percent)}>
          <Chart label="CPU use" max={100} values={history.map((s) => s.cpu_percent)} />
        </Part>
        <Part
          name="Memory"
          value={`${size(memory.used)} of ${size(memory.total)} (${percent(memoryShare(status))})`}
        >
          <Chart label="Memory use" max={100} values={history.map(memoryShare)} />
        </Part>
        {status.disks.map((d) => (
          <Part
            key={d.name}
            name={`Disk ${d.name}`}
            value={`Read ${rate(d.read_rate)} · Write ${rate(d.write_rate)}`}
          >
            <Chart
              label={`Disk ${d.name}, read and write together`}
              max={0}
              values={history.map((s) => {
                const then = s.disks.find((o) => o.name === d.name);
                return then ? then.read_rate + then.write_rate : 0;
              })}
            />
          </Part>
        ))}
        {status.networks.map((n) => (
          <Part
            key={n.name}
            name={n.name}
            value={`Send ${rate(n.send_rate)} · Receive ${rate(n.receive_rate)}`}
          >
            <Chart
              label={`Network ${n.name}, sent and received together`}
              max={0}
              values={history.map((s) => {
                const then = s.networks.find((o) => o.name === n.name);
                return then ? then.send_rate + then.receive_rate : 0;
              })}
            />
          </Part>
        ))}
      </div>
      <section aria-label="Logical processors" className="grid grid-cols-4 gap-2 md:grid-cols-8">
        {status.cores_percent.map((core, i) => (
          // The processors have no names, only their order.
          <Card key={i} className="p-2">
            <span className={cn(typeScale.caption, "text-muted-foreground")}>
              {`CPU ${i}: ${percent(core)}`}
            </span>
            <Chart
              label={`Logical processor ${i}`}
              max={100}
              values={history.map((s) => s.cores_percent[i] ?? 0)}
            />
          </Card>
        ))}
      </section>
      <section aria-label="Totals" className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Meter name="Processes" value={`${processes.length} with ${threads} threads`} />
        <Meter name="Available memory" value={size(memory.total - memory.used)} />
        <Meter
          name="Swap"
          value={`${size(memory.swap_used)} of ${size(memory.swap_total)}`}
          part={memory.swap_total ? memory.swap_used / memory.swap_total : undefined}
        />
        {status.volumes.map((v) => (
          <Meter
            key={v.mount}
            name={`Space on ${v.mount}`}
            value={`${size(v.total - v.free)} of ${size(v.total)}`}
            part={v.total ? (v.total - v.free) / v.total : undefined}
          />
        ))}
      </section>
    </>
  );
}
