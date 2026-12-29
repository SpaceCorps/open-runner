import { useState } from "react";
import {
  Button,
  Card,
  cn,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  typeScale,
} from "@spacecorps/components/ui";

import type { Overview } from "./api.ts";
import { ago, took } from "./format.ts";
import { Source, State } from "./parts.tsx";

const FEW = 8;

/** The jobs that GitHub Actions runs on this machine. Their logs are on GitHub. */
export function RunnerJobs({ runners, now }: { runners: Overview["runners"]; now: number }) {
  const [all, setAll] = useState(false);
  if (runners.runners.length === 0) return null;
  const { jobs } = runners;
  const state = (name: string, online: boolean) =>
    !online
      ? "offline"
      : jobs.some((j) => j.runner === name && j.state === "running")
        ? "busy"
        : "idle";

  return (
    <section aria-labelledby="runner-jobs" className="flex flex-col gap-3">
      <div className="flex min-h-9 flex-wrap items-center justify-between gap-x-4">
        <h2 id="runner-jobs" className={typeScale.section}>
          GitHub runner jobs
        </h2>
        <span className={cn(typeScale.caption, "text-muted-foreground")}>
          {runners.runners.map((r) => `${r.name} ${state(r.name, r.online)}`).join(" · ")}
        </span>
      </div>
      {jobs.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">
          No GitHub Actions jobs ran here in the last week.
        </Card>
      ) : (
        <Card>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Job</TableHead>
                <TableHead className="max-sm:hidden">Source</TableHead>
                <TableHead>State</TableHead>
                <TableHead className="max-md:hidden">Runner</TableHead>
                <TableHead className="max-sm:hidden">Took</TableHead>
                <TableHead className="max-md:hidden">Started</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {jobs.slice(0, all ? undefined : FEW).map((j) => {
                const name = j.workflow ? `${j.workflow} / ${j.job}` : j.job;
                return (
                  <TableRow key={`${j.runner} ${j.started}`} className="relative">
                    <TableCell className="w-full max-w-0">
                      {j.repo && j.run ? (
                        <a
                          href={`https://github.com/${j.repo}/actions/runs/${j.run}`}
                          target="_blank"
                          rel="noreferrer"
                          title={`${name}: open the log on GitHub`}
                          className={cn(
                            typeScale.body,
                            "block truncate after:absolute after:inset-0 focus-visible:outline-hidden focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset",
                          )}
                        >
                          {name}
                        </a>
                      ) : (
                        <span className={cn(typeScale.body, "block truncate")}>{name}</span>
                      )}
                      {j.repo ? (
                        <p className={cn(typeScale.caption, "truncate text-muted-foreground")}>
                          {`${j.repo} · ${j.branch}`}
                        </p>
                      ) : null}
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-sm:hidden">
                      <Source name="GitHub Actions" />
                    </TableCell>
                    <TableCell>
                      <State state={j.state} />
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">{j.runner}</TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {j.state === "lost" ? "" : took(j, now)}
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">
                      {ago(j.started, now)}
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        </Card>
      )}
      {jobs.length > FEW ? (
        <Button size="sm" variant="ghost" className="self-start" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${jobs.length}`}
        </Button>
      ) : null}
    </section>
  );
}
