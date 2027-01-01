import { useState } from "react";
import {
  Button,
  Callout,
  Card,
  cn,
  DataTable,
  Field,
  Input,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  typeScale,
  type DataTableColumn,
} from "@spacecorps/components/ui";
import { LoaderCircle, Trash2 } from "lucide-react";

import { api, type Overview } from "./api.ts";
import { Notices } from "./Notices.tsx";
import { ago, gb, isActive, took, stateName } from "./format.ts";
import type { Row } from "./rows.ts";
import { isCleared, type Cleaning } from "./useCleaning.ts";
import { Confirm, FormDialog, Meter, Place, Source, State } from "./parts.tsx";

/** The columns of the jobs table. The less important ones go into a row's details on a narrow screen. */
function columns(now: number, pool: boolean): DataTableColumn<Row>[] {
  const seconds = (j: Row) =>
    j.started === null || (j.github && j.state === "lost") ? null : (j.ended ?? now) - j.started;
  return [
    {
      name: "job",
      header: "Job",
      width: "16rem",
      filter: "text",
      accessor: (j) => j.name,
      cell: (_, j) =>
        j.href ? (
          <a
            href={j.href}
            {...(j.github ? { target: "_blank", rel: "noreferrer" } : {})}
            title={j.github ? `${j.name}: open on GitHub` : j.name}
            className={cn(j.github ? typeScale.body : typeScale.code, "block truncate")}
          >
            {j.name}
          </a>
        ) : (
          <span className={cn(typeScale.body, "block truncate")}>{j.name}</span>
        ),
    },
    {
      name: "source",
      header: "Source",
      priority: 3,
      width: "9rem",
      nowrap: true,
      filter: "select",
      accessor: (j) => j.source,
      cell: (_, j) => <Source name={j.source} />,
    },
    {
      name: "state",
      header: "State",
      nowrap: true,
      width: "10rem",
      filter: "select",
      accessor: (j) => stateName(j.state, j.why),
      cell: (_, j) => <State state={j.state} why={j.why} />,
    },
    ...(pool
      ? [
          {
            name: "worker",
            header: "Worker",
            nowrap: true,
            filter: "select" as const,
            accessor: (j: Row) => j.worker,
          },
        ]
      : []),
    {
      name: "place",
      header: "Repository / folder",
      priority: 4,
      width: "10rem",
      nowrap: true,
      filter: "text",
      accessor: (j) => j.place,
      // So that the owner and the whole path are found too.
      filterValue: (j) => `${j.place} ${j.detail}`,
      cell: (_, j) => <Place label={j.place} detail={j.detail} />,
    },
    {
      name: "memory",
      header: "Memory",
      priority: 6,
      nowrap: true,
      width: "6rem",
      accessor: (j) => j.mem_mb,
      filterValue: (j) => (j.mem_mb === null ? "" : gb(j.mem_mb)),
      cell: (_, j) => (j.mem_mb === null ? "—" : gb(j.mem_mb)),
    },
    {
      name: "took",
      header: "Took",
      priority: 2,
      nowrap: true,
      width: "5rem",
      accessor: seconds,
      filterValue: (j) => (seconds(j) === null ? "" : took(j, now)),
      cell: (_, j) => (
        <span className="tabular-nums">{seconds(j) === null ? "" : took(j, now)}</span>
      ),
    },
    {
      name: "started",
      header: "Started",
      priority: 5,
      nowrap: true,
      width: "7rem",
      accessor: (j) => j.started,
      filterValue: (j) => (j.started === null ? "" : ago(j.started, now)),
      cell: (_, j) => (j.started === null ? "" : ago(j.started, now)),
    },
  ];
}

function openJob(job: Row) {
  if (!job.href) return;
  if (job.github) window.open(job.href, "_blank", "noopener,noreferrer");
  else location.hash = job.href;
}

export function Jobs(props: {
  overview: Overview;
  /** The jobs of the table, those that wait or run first. */
  rows: Row[];
  /** Why the queued GitHub jobs can't all be shown, or "". */
  trouble: string;
  refresh: () => Promise<void>;
  cleaning: Cleaning;
}) {
  const { overview, rows, trouble, refresh, cleaning } = props;
  const deleting = cleaning.deleting.size > 0;
  const listed = rows.filter((r) => !isCleared(r, cleaning.cleared));
  const { box, jobs } = overview;
  const [open, setOpen] = useState<"budget" | "clean">();
  const close = () => setOpen(undefined);
  const running = rows.filter((r) => r.state === "running").length;
  const memory = box.mem_mb - box.mem_free_mb;
  const disk = box.disk_mb - box.disk_free_mb;

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      <Notices overview={overview} refresh={refresh} />
      <section aria-label="The machine" className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Meter
          name="CPU in use (1m avg)"
          value={
            box.cpu_busy_1m != null && box.cpu_window_s != null
              ? `${box.cpu_busy_1m.toFixed(1)} of ${box.threads} threads (${Math.round(box.cpu_window_s)}s${box.cpu_window_s < 59.5 ? ", warming up" : ""})`
              : box.cpu_busy != null
                ? `${box.cpu_busy.toFixed(1)} of ${box.threads} (instant)`
                : "Collecting samples"
          }
          part={(box.cpu_busy_1m ?? box.cpu_busy ?? 0) / box.threads}
        />
        <Meter
          name="Memory"
          value={`${gb(memory)} of ${gb(box.mem_mb)}`}
          part={memory / box.mem_mb}
        />
        <Meter
          {...(box.budget_auto
            ? // What jobs reserved says nothing then: they start for as long as there is room.
              { name: "Running now", value: `${running} ${running === 1 ? "job" : "jobs"}` }
            : {
                name: box.workers.length > 1 ? "Reserved locally" : "Promised to jobs",
                value: `${gb(box.jobs_mb)} of ${gb(box.budget_mb)}`,
                part: box.jobs_mb / box.budget_mb,
              })}
          action={
            <Button size="sm" variant="ghost" className="-mr-2" onClick={() => setOpen("budget")}>
              Change
            </Button>
          }
        />
        <Meter name="Disk" value={`${gb(disk)} of ${gb(box.disk_mb)}`} part={disk / box.disk_mb} />
      </section>

      {box.workers.length > 1 ? (
        <section aria-labelledby="workers" className="flex flex-col gap-3">
          <h2 id="workers" className={typeScale.section}>
            Workers
          </h2>
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Name</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead>Host OS</TableHead>
                  <TableHead className="max-sm:hidden">Architecture</TableHead>
                  <TableHead className="max-md:hidden">CPU reserved</TableHead>
                  <TableHead>Memory reserved</TableHead>
                  <TableHead className="max-md:hidden">Free disk</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {box.workers.map((w) => (
                  <TableRow key={w.name}>
                    <TableCell className="font-medium">{w.name}</TableCell>
                    <TableCell>
                      <span className="inline-flex items-center gap-2">
                        <span
                          className={cn(
                            "size-2 rounded-full",
                            w.online ? "bg-emerald-500" : "bg-muted-foreground",
                          )}
                        />
                        {w.online ? "Online" : "Offline"}
                      </span>
                    </TableCell>
                    <TableCell>{w.os}</TableCell>
                    <TableCell className="max-sm:hidden">{w.arch}</TableCell>
                    <TableCell className="max-md:hidden">
                      {Number(w.jobs_cpu.toFixed(2))} of {w.threads} reserved
                      {w.cpu_busy_1m != null && w.cpu_window_s != null ? (
                        <div className="text-muted-foreground">
                          {w.cpu_busy_1m.toFixed(1)} busy ({Math.round(w.cpu_window_s)}s avg)
                        </div>
                      ) : null}
                    </TableCell>
                    <TableCell>
                      {gb(w.jobs_mb)} of {gb(w.budget_mb)}
                    </TableCell>
                    <TableCell className="max-md:hidden">
                      {w.online ? gb(w.disk_free_mb) : "—"}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>
        </section>
      ) : null}

      <section aria-labelledby="jobs" className="flex flex-col gap-3">
        <div className="flex min-h-9 items-center justify-between">
          <h2 id="jobs" className={typeScale.section}>
            Jobs
          </h2>
          {deleting || listed.some((r) => !isActive(r.state)) ? (
            <Button
              size="sm"
              variant="destructive"
              disabled={deleting}
              onClick={() => setOpen("clean")}
            >
              {deleting ? <LoaderCircle className="animate-spin" /> : <Trash2 />}
              {deleting ? "Deleting…" : "Clear finished jobs"}
            </Button>
          ) : null}
        </div>
        {cleaning.error ? (
          <Callout variant="error" title="Could not delete the ended jobs">
            {cleaning.error}
          </Callout>
        ) : null}
        {trouble ? (
          // One line: the reason for each repository is there on hover.
          <p className={cn(typeScale.caption, "truncate text-muted-foreground")} title={trouble}>
            GitHub did not answer for every repository, so queued GitHub jobs may be missing.
          </p>
        ) : null}
        <DataTable
          aria-label="Jobs"
          className="[--sc-data-table-truncate-width:28rem]"
          columns={columns(box.now, box.workers.length > 1)}
          rows={listed.map((r) => (cleaning.deleting.has(r.key) ? { ...r, state: "deleting" } : r))}
          getRowId={(j) => j.key}
          getRowLabel={(j) => j.name}
          onRowClick={openJob}
          searchable
          searchLabel="Search jobs"
          storageKey="open-runner-jobs"
          defaultPageSize={25}
          pageSizeOptions={[25, 50, 100, 500]}
          emptyState={
            <span className="text-muted-foreground">
              No jobs yet. Start one here, or with <code>open-runner run</code> on the command line.
            </span>
          }
        />
      </section>

      {open === "budget" ? (
        <FormDialog
          title="Memory for jobs"
          description="Jobs together stay under this, and one that doesn't fit waits. With auto, jobs start for as long as the machine has room."
          button="Save"
          close={close}
          submit={async (form) => {
            await api.setBudget(String(form.get("memory")));
            await refresh();
          }}
        >
          <Field
            label="Memory"
            name="memory"
            hint={`A size, or auto. The machine has ${gb(box.mem_mb)}.`}
          >
            <Input
              defaultValue={box.budget_auto ? "auto" : `${Math.round(box.budget_mb / 102.4) / 10}G`}
              required
            />
          </Field>
        </FormDialog>
      ) : null}
      {open === "clean" ? (
        <Confirm
          title="Clear finished jobs?"
          button="Clear them"
          close={close}
          // Not waited for, so the dialog closes at once.
          action={async () => cleaning.clean(jobs, box.now)}
        >
          Open Runner's ended jobs are deleted, with their logs and results. Finished GitHub jobs
          are hidden from this list; they stay on GitHub. Costs keep both, and caches stay.
        </Confirm>
      ) : null}
    </div>
  );
}
