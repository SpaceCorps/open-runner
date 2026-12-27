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
import { Confirm, FormDialog, Meter, State } from "./parts.tsx";

export function Jobs({ overview, refresh }: { overview: Overview; refresh: () => Promise<void> }) {
  const { box, jobs } = overview;
  const [open, setOpen] = useState<"budget" | "clean">();
  const close = () => setOpen(undefined);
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
          name="Promised to jobs"
          value={`${gb(box.jobs_mb)} of ${gb(box.budget_mb)}`}
          part={box.jobs_mb / box.budget_mb}
          action={
            <Button size="sm" variant="ghost" className="-mr-2" onClick={() => setOpen("budget")}>
              Change
            </Button>
          }
        />
        <Meter name="Disk" value={`${gb(disk)} of ${gb(box.disk_mb)}`} part={disk / box.disk_mb} />
      </section>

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
        {jobs.length === 0 ? (
          <Card className="p-8 text-center text-muted-foreground">
            No jobs yet. Start one here, or with <code>open-runner run</code> on the command line.
          </Card>
        ) : (
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Command</TableHead>
                  <TableHead>State</TableHead>
                  <TableHead className="max-md:hidden">Project</TableHead>
                  <TableHead className="max-md:hidden">Memory</TableHead>
                  <TableHead className="max-sm:hidden">Took</TableHead>
                  <TableHead className="max-md:hidden">Started</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {jobs.map((j) => (
                  <TableRow key={j.id} className="relative">
                    <TableCell className="w-full max-w-0">
                      {/* The link covers the row, so that all of it can be clicked. */}
                      <a
                        href={`#/jobs/${j.id}`}
                        title={j.command}
                        className={cn(
                          typeScale.code,
                          "block truncate after:absolute after:inset-0 focus-visible:outline-hidden focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset",
                        )}
                      >
                        {j.command}
                      </a>
                    </TableCell>
                    <TableCell>
                      <State state={j.state} />
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">{j.project}</TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">
                      {gb(j.mem_mb)}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {took(j, box.now)}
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
      </section>

      {open === "budget" ? (
        <FormDialog
          title="Memory for jobs"
          description="All running jobs together stay under this. A job that doesn't fit waits."
          button="Save"
          close={close}
          submit={async (form) => {
            await api.setBudget(String(form.get("memory")));
            await refresh();
          }}
        >
          <Field label="Memory" name="memory" hint={`The machine has ${gb(box.mem_mb)}.`}>
            <Input defaultValue={`${Math.round(box.budget_mb / 102.4) / 10}G`} required />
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
          Every job that has ended goes, with its log and results. Caches stay.
        </Confirm>
      ) : null}
    </div>
  );
}
