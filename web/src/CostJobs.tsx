import { useState } from "react";
import {
  Badge,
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

import { gb, span, words } from "./format.ts";
import { cost, usd, type CostJob, type Prices } from "./pricing.ts";

const FEW = 50;

/** Whose job it was, when it started and where it ran. */
function details(job: CostJob): string {
  const started = new Date(job.started * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  const where = job.kind === "github" ? `GitHub runner ${job.runner}` : job.runner;
  const state = job.state === "done" || !job.state ? "" : words(job.state);
  return [job.repository, started, where, state].filter(Boolean).join(" · ");
}

/** The jobs with what each cost. In a narrow place only its time and cost stand beside it. */
export function CostJobs({
  jobs,
  prices,
  narrow = false,
}: {
  jobs: CostJob[];
  prices: Prices;
  narrow?: boolean;
}) {
  const [all, setAll] = useState(false);
  return (
    <>
      <Card>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Job</TableHead>
              {narrow ? null : <TableHead className="max-sm:hidden">Took</TableHead>}
              <TableHead>CPU seconds</TableHead>
              {narrow ? null : <TableHead className="max-md:hidden">Peak memory</TableHead>}
              <TableHead>Cost</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {jobs.slice(0, all ? undefined : FEW).map((j) => (
              <TableRow key={j.id}>
                <TableCell className="w-full max-w-0">
                  <span className="block min-w-40 truncate" title={j.title}>
                    {j.title}
                  </span>
                  <span
                    className={cn(typeScale.caption, "block truncate text-muted-foreground")}
                    title={details(j)}
                  >
                    {details(j)}
                  </span>
                </TableCell>
                {narrow ? null : (
                  <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                    {span(j.ended - j.started)}
                  </TableCell>
                )}
                <TableCell className="whitespace-nowrap tabular-nums">
                  {j.cpu_seconds === null ? (
                    <Badge variant="outline">not measured</Badge>
                  ) : (
                    j.cpu_seconds.toFixed(1)
                  )}
                </TableCell>
                {narrow ? null : (
                  <TableCell className="whitespace-nowrap tabular-nums max-md:hidden">
                    {j.peak_bytes === null ? "—" : gb(Math.round(j.peak_bytes / 2 ** 20))}
                  </TableCell>
                )}
                <TableCell className="whitespace-nowrap tabular-nums">
                  {j.cpu_seconds === null ? "—" : usd(cost(j, prices) ?? 0)}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Card>
      {jobs.length > FEW ? (
        <Button size="sm" variant="ghost" className="self-start" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${jobs.length}`}
        </Button>
      ) : null}
    </>
  );
}
