import { useState } from "react";
import {
  Button,
  Card,
  cn,
  Field,
  Input,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  typeScale,
} from "@spacecorps/components/ui";
import { Trash2 } from "lucide-react";

import { api, type Overview } from "./api.ts";
import { ago, gb, isActive, took } from "./format.ts";
import { allJobs } from "./rows.ts";
import { Confirm, FormDialog, Meter, Place, Source, State } from "./parts.tsx";

const FEW = 25;

export function Jobs({ overview, refresh }: { overview: Overview; refresh: () => Promise<void> }) {
  const { box, jobs } = overview;
  const [open, setOpen] = useState<"budget" | "clean">();
  const close = () => setOpen(undefined);
  const [all, setAll] = useState(false);
  const rows = allJobs(overview);
  const running = rows.filter((r) => r.state === "running").length;
  const offline = overview.runners.runners.filter((r) => !r.online).map((r) => r.name);
  const memory = box.mem_mb - box.mem_free_mb;
  const disk = box.disk_mb - box.disk_free_mb;

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      <section aria-label="The machine" className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Meter
          name="CPU load"
          value={`${box.load.toFixed(1)} of ${box.threads} threads`}
          part={box.load / box.threads}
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
                      {Number(w.jobs_cpu.toFixed(2))} of {w.threads}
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
          {jobs.some((j) => !isActive(j.state)) ? (
            <Button size="sm" variant="outline" onClick={() => setOpen("clean")}>
              <Trash2 />
              Delete ended jobs
            </Button>
          ) : null}
        </div>
        {offline.length > 0 ? (
          <p className={cn(typeScale.caption, "text-muted-foreground")}>
            GitHub runner offline: {offline.join(", ")}
          </p>
        ) : null}
        {rows.length === 0 ? (
          <Card className="p-8 text-center text-muted-foreground">
            No jobs yet. Start one here, or with <code>open-runner run</code> on the command line.
          </Card>
        ) : (
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Job</TableHead>
                  <TableHead className="max-sm:hidden">Source</TableHead>
                  <TableHead>State</TableHead>
                  {box.workers.length > 1 ? <TableHead>Worker</TableHead> : null}
                  <TableHead className="max-md:hidden">Repository / folder</TableHead>
                  <TableHead className="max-md:hidden">Memory</TableHead>
                  <TableHead className="max-sm:hidden">Took</TableHead>
                  <TableHead className="max-md:hidden">Started</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {rows.slice(0, all ? undefined : FEW).map((j) => (
                  <TableRow key={j.key} className="relative">
                    <TableCell className="w-full max-w-0">
                      {/* The link covers the row, so that all of it can be clicked. */}
                      {j.href ? (
                        <a
                          href={j.href}
                          {...(j.github ? { target: "_blank", rel: "noreferrer" } : {})}
                          title={j.github ? `${j.name}: open the log on GitHub` : j.name}
                          className={cn(
                            j.github ? typeScale.body : typeScale.code,
                            "block truncate after:absolute after:inset-0 focus-visible:outline-hidden focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset",
                          )}
                        >
                          {j.name}
                        </a>
                      ) : (
                        <span className={cn(typeScale.body, "block truncate")}>{j.name}</span>
                      )}
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-sm:hidden">
                      <Source name={j.source} />
                    </TableCell>
                    <TableCell>
                      <State state={j.state} />
                    </TableCell>
                    {box.workers.length > 1 ? <TableCell>{j.worker}</TableCell> : null}
                    <TableCell className="max-md:hidden">
                      <Place label={j.place} detail={j.detail} href={j.href} />
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">
                      {j.mem_mb === null ? "—" : gb(j.mem_mb)}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {j.github && j.state === "lost" ? "" : took(j, box.now)}
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">
                      {j.started === null ? "" : ago(j.started, box.now)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>
        )}
        {rows.length > FEW ? (
          <Button size="sm" variant="ghost" className="self-start" onClick={() => setAll(!all)}>
            {all ? "Show fewer" : `Show all ${rows.length}`}
          </Button>
        ) : null}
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
          title="Delete ended jobs?"
          button="Delete them"
          close={close}
          action={async () => {
            await api.cleanJobs();
            await refresh();
          }}
        >
          Every job that has ended goes, with its log and results. Caches and GitHub Actions jobs
          stay.
        </Confirm>
      ) : null}
    </div>
  );
}
