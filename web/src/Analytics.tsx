import { useEffect, useRef, useState } from "react";
import {
  Button,
  Callout,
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

import { sum, type Sum } from "./analytics.ts";
import { api, type AiSettings, type Analytics as Report, type AnalyticsJob } from "./api.ts";
import { span } from "./format.ts";
import { JobAnalysis } from "./JobAnalysis.tsx";
import { Loading, text } from "./parts.tsx";
import { TimeLine } from "./TimeLine.tsx";

const PERIODS = [1, 7, 30, 90];
const keyOf = (j: AnalyticsJob) => `${j.repository}\n${j.job}`;

/** What was shown last, so that the page opens as it was left, also after a visit to Settings. */
const last: { days: number; picked: string; reports: Map<number, Report> } = {
  days: 7,
  picked: "",
  reports: new Map(),
};

export function Analytics() {
  const [days, setDays] = useState(last.days);
  const [report, setReport] = useState(last.reports.get(last.days));
  const [trouble, setTrouble] = useState("");
  const [picked, setPicked] = useState(last.picked);
  const [ai, setAi] = useState<AiSettings>();
  const [aiTrouble, setAiTrouble] = useState("");
  const detail = useRef<HTMLElement>(null);

  useEffect(() => {
    let over = false;
    last.days = days;
    setReport(last.reports.get(days));
    setTrouble("");
    api.analytics(days).then(
      (next) => {
        last.reports.set(days, next);
        if (!over) setReport(next);
      },
      (e: unknown) => {
        if (!over) setTrouble(text(e));
      },
    );
    return () => {
      over = true;
    };
  }, [days]);

  useEffect(() => {
    api.ai().then(setAi, (e: unknown) => setAiTrouble(text(e)));
  }, []);

  const pick = (key: string) => {
    last.picked = key;
    setPicked(key);
    // After it is drawn.
    requestAnimationFrame(() => detail.current?.scrollIntoView({ block: "nearest" }));
  };
  const job = report?.jobs.find((j) => keyOf(j) === picked);

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 id="time" className={typeScale.section}>
            Where the time goes
          </h2>
          <p className={cn(typeScale.body, "text-muted-foreground")}>
            GitHub Actions jobs of the saved history. Select one to see why it takes so long.
          </p>
        </div>
        <div className="flex gap-1" role="group" aria-label="Period">
          {PERIODS.map((d) => (
            <Button
              key={d}
              size="sm"
              variant={d === days ? "default" : "outline"}
              aria-pressed={d === days}
              onClick={() => setDays(d)}
            >
              {d === 1 ? "1 day" : `${d} days`}
            </Button>
          ))}
        </div>
      </div>

      {trouble ? (
        <Callout variant="error" title="Can't read the history">
          {trouble}
        </Callout>
      ) : null}
      {!report && !trouble ? <Loading what="Reading the history…" /> : null}
      {report?.jobs.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">
          No GitHub Actions jobs ended in this period.
        </Card>
      ) : null}
      {report?.jobs.length ? <Jobs jobs={report.jobs} picked={picked} pick={pick} /> : null}

      {job ? (
        <section ref={detail} aria-labelledby="job" className="flex flex-col gap-4">
          <div className="min-w-0">
            <h2 id="job" className={cn(typeScale.section, "[overflow-wrap:anywhere]")}>
              {job.job}
            </h2>
            <p className={cn(typeScale.caption, "text-muted-foreground")}>{job.repository}</p>
          </div>
          {job.recent.length ? (
            <Card className="flex flex-col gap-2 p-4">
              <h3 className={typeScale.title}>Duration of each run</h3>
              <TimeLine key={keyOf(job)} runs={job.recent} />
              {job.recent.some((r) => r.failed) ? (
                <p className={cn(typeScale.caption, "text-muted-foreground")}>
                  A hollow red point is a failed run.
                </p>
              ) : null}
            </Card>
          ) : null}
          {aiTrouble ? (
            <Callout variant="error" title="Can't read the AI settings">
              {aiTrouble}
            </Callout>
          ) : null}
          <JobAnalysis key={keyOf(job)} repository={job.repository} job={job.job} ai={ai} />
        </section>
      ) : null}
    </div>
  );
}

function Jobs({
  jobs,
  picked,
  pick,
}: {
  jobs: AnalyticsJob[];
  picked: string;
  pick: (key: string) => void;
}) {
  const figures = (f: Sum) => (
    <>
      <TableCell className="tabular-nums">{f.runs}</TableCell>
      <TableCell className="whitespace-nowrap tabular-nums">{span(f.total_s)}</TableCell>
      <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
        {span(f.avg_s)}
      </TableCell>
      <TableCell className="whitespace-nowrap tabular-nums max-md:hidden">
        {span(f.max_s)}
      </TableCell>
      <TableCell className="tabular-nums max-sm:hidden">{f.failed}</TableCell>
    </>
  );
  return (
    <Card>
      <Table aria-labelledby="time">
        <TableHeader>
          <TableRow>
            <TableHead className="max-md:hidden">Repository</TableHead>
            <TableHead>Job</TableHead>
            <TableHead>Runs</TableHead>
            <TableHead>Total</TableHead>
            <TableHead className="max-sm:hidden">Average</TableHead>
            <TableHead className="max-md:hidden">Longest</TableHead>
            <TableHead className="max-sm:hidden">Failed</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {jobs.map((j) => {
            const key = keyOf(j);
            return (
              <TableRow
                key={key}
                className={cn("cursor-pointer", key === picked && "bg-muted")}
                onClick={() => pick(key)}
              >
                <TableCell className="max-w-56 truncate max-md:hidden" title={j.repository}>
                  {j.repository}
                </TableCell>
                <TableCell className="w-full max-w-0">
                  <div className="flex min-w-32 flex-col items-start">
                    <Button
                      variant="link"
                      className="h-auto max-w-full justify-start p-0"
                      title={j.job}
                      aria-pressed={key === picked}
                      onClick={(e) => {
                        e.stopPropagation();
                        pick(key);
                      }}
                    >
                      <span className="truncate">{j.job}</span>
                    </Button>
                    <span
                      className={cn(
                        typeScale.caption,
                        "max-w-full truncate text-muted-foreground md:hidden",
                      )}
                    >
                      {j.repository}
                    </span>
                  </div>
                </TableCell>
                {figures(j)}
              </TableRow>
            );
          })}
          <TableRow className="font-medium">
            <TableCell className="max-md:hidden">Total</TableCell>
            <TableCell>
              <span className="md:hidden">Total</span>
            </TableCell>
            {figures(sum(jobs))}
          </TableRow>
        </TableBody>
      </Table>
    </Card>
  );
}
