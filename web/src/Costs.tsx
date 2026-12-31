import { useEffect, useState } from "react";
import {
  Badge,
  Button,
  Callout,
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
import { ChevronLeft, ChevronRight } from "lucide-react";

import { api, type Costs as Report } from "./api.ts";
import { CostGraph } from "./CostGraph.tsx";
import { gb, span, words } from "./format.ts";
import { FormDialog, Loading, text } from "./parts.tsx";
import {
  byOwner,
  calendar,
  cost,
  perCpuSecond,
  PRICE_SOURCE,
  shift,
  startOf,
  total,
  usd,
  within,
  type CostJob,
  type Unit,
} from "./pricing.ts";

const UNITS: Unit[] = ["day", "week", "month"];
const FEW = 50;
const NOBODY = "No repository";

const day = (d: Date) => d.toLocaleDateString(undefined, { day: "numeric", month: "short" });

function periodName(unit: Unit, date: Date): string {
  if (unit === "month")
    return date.toLocaleDateString(undefined, { month: "long", year: "numeric" });
  const from = startOf(unit, date);
  if (unit === "day") return `${day(from)} ${from.getFullYear()}`;
  const last = shift("day", from, 6);
  const year = from.getFullYear() === last.getFullYear() ? "" : ` ${from.getFullYear()}`;
  return `${day(from)}${year} – ${day(last)} ${last.getFullYear()}`;
}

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

/** What the box last said, shown at once when the page is opened again while it is read anew. */
let last: Report | undefined;

export function Costs() {
  const [report, setReport] = useState<Report | undefined>(last);
  const [trouble, setTrouble] = useState("");
  const [unit, setUnit] = useState<Unit>("month");
  const [date, setDate] = useState(() => startOf("day", new Date()));
  const [pricing, setPricing] = useState(false);
  const [all, setAll] = useState(false);
  /** Counts up when the price has changed, to read it again. */
  const [changed, setChanged] = useState(0);

  useEffect(() => {
    let timer = 0;
    let over = false;
    // Each look reads the box's log, so they are far apart.
    const look = async () => {
      try {
        const next = await api.costs();
        if (over) return;
        last = next;
        setReport(next);
        setTrouble("");
      } catch (e) {
        if (!over) setTrouble(text(e));
      }
      if (!over) timer = window.setTimeout(() => void look(), 30_000);
    };
    void look();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [changed]);

  const failed = trouble ? (
    <Callout variant="error" title="Can't read the costs">
      {trouble}
    </Callout>
  ) : null;
  if (!report)
    return <div className="p-4 md:p-6">{failed ?? <Loading what="Reading the history…" />}</div>;

  const { jobs, prices, github } = report;
  const today = startOf("day", new Date()).getTime();
  const shown = within(jobs, unit, date);
  const sum = total(shown, prices, github);
  const from = startOf(unit, date).getTime();
  const to = shift(unit, date, 1).getTime();
  const own =
    prices.per_minute !== report.default.per_minute || prices.vcpus !== report.default.vcpus;

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      {failed}
      <div
        className={cn(typeScale.caption, "flex flex-wrap items-center gap-2 text-muted-foreground")}
      >
        <span>
          Theoretical cost at ${prices.per_minute} per minute for {prices.vcpus} vCPUs (
          {`$${Number(perCpuSecond(prices).toPrecision(3))}`} per CPU second), and at least $
          {prices.per_minute} per started minute of a job.{" "}
          {own
            ? "Your own price. "
            : "Default commercial estimate: 2× GitHub’s standard runner (not a guaranteed speedup). "}
          <a className="underline" href={PRICE_SOURCE} target="_blank" rel="noreferrer">
            GitHub lists
          </a>{" "}
          ${github.per_minute} per minute for {github.vcpus} cores, and $0.082 for 32 cores ($0.0026
          per core).
        </span>
        <Button size="sm" variant="outline" onClick={() => setPricing(true)}>
          Change price
        </Button>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-1">
          <Button
            size="sm"
            variant="outline"
            aria-label={`Previous ${unit}`}
            onClick={() => setDate(shift(unit, date, -1))}
          >
            <ChevronLeft />
          </Button>
          <Button
            size="sm"
            variant="outline"
            aria-label={`Next ${unit}`}
            onClick={() => setDate(shift(unit, date, 1))}
          >
            <ChevronRight />
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setDate(new Date(today))}>
            Today
          </Button>
          <h2 className={cn(typeScale.section, "ml-2")}>{periodName(unit, date)}</h2>
        </div>
        <div className="flex gap-1" role="group" aria-label="Period">
          {UNITS.map((u) => (
            <Button
              key={u}
              size="sm"
              variant={u === unit ? "default" : "outline"}
              aria-pressed={u === unit}
              onClick={() => setUnit(u)}
            >
              {u === "day" ? "Day" : u === "week" ? "Week" : "Month"}
            </Button>
          ))}
        </div>
      </div>

      <CostGraph jobs={jobs} unit={unit} day={date} prices={prices} />

      <Card className="p-2">
        <div className="grid grid-cols-8 gap-1" aria-label="Calendar">
          {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun", "Week"].map((name) => (
            <span key={name} className={cn(typeScale.caption, "px-1 text-muted-foreground")}>
              {name}
            </span>
          ))}
          {calendar(date).flatMap(({ monday, days }) => [
            ...days.map((d) => {
              const its = total(within(jobs, "day", d), prices, github);
              // In the month view every day of the page would be marked, which says nothing.
              const picked = unit !== "month" && d.getTime() >= from && d.getTime() < to;
              return (
                <button
                  type="button"
                  key={d.getTime()}
                  aria-pressed={picked}
                  aria-label={`${periodName("day", d)}: ${its.jobs} jobs, ${usd(its.cost)}`}
                  onClick={() => {
                    setDate(d);
                    if (unit === "month" && d.getMonth() === date.getMonth()) setUnit("day");
                  }}
                  className={cn(
                    "flex min-h-14 min-w-0 flex-col items-start rounded-md border p-1 text-left hover:bg-muted",
                    picked && "border-primary bg-muted",
                    d.getMonth() !== date.getMonth() && "opacity-40",
                    d.getTime() === today && "ring-2 ring-ring",
                  )}
                >
                  <span className={cn(typeScale.caption, "text-muted-foreground")}>
                    {d.getDate()}
                  </span>
                  <span
                    className={cn(
                      typeScale.caption,
                      "max-w-full truncate font-medium tabular-nums",
                    )}
                  >
                    {its.jobs ? usd(its.cost) : ""}
                  </span>
                </button>
              );
            }),
            <button
              type="button"
              key={`week ${monday.getTime()}`}
              aria-label={`Week of ${periodName("day", monday)}`}
              onClick={() => {
                setDate(monday);
                setUnit("week");
              }}
              className={cn(
                typeScale.caption,
                "min-w-0 truncate rounded-md bg-muted/50 p-1 text-left font-medium tabular-nums hover:bg-muted",
              )}
            >
              {usd(total(within(jobs, "week", monday), prices, github).cost)}
            </button>,
          ])}
        </div>
      </Card>

      <section aria-labelledby="owners" className="flex flex-col gap-3">
        <h2 id="owners" className={typeScale.section}>
          Organizations
        </h2>
        {shown.length === 0 ? (
          <Card className="p-8 text-center text-muted-foreground">
            No jobs ended in this {unit}.
          </Card>
        ) : (
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Organization</TableHead>
                  <TableHead>Jobs</TableHead>
                  <TableHead className="max-sm:hidden">CPU time</TableHead>
                  <TableHead>Cost</TableHead>
                  <TableHead className="max-md:hidden">On GitHub's 2-core runner</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {[...byOwner(shown, prices, github), { owner: null, ...sum }].map((o) => (
                  <TableRow
                    key={o.owner ?? "total "}
                    className={cn(o.owner === null && "font-medium")}
                  >
                    <TableCell>{o.owner === null ? "Total" : o.owner || NOBODY}</TableCell>
                    <TableCell className="tabular-nums">
                      {o.jobs}
                      {o.unmeasured ? (
                        <span className="text-muted-foreground">
                          {" "}
                          ({o.unmeasured} not measured)
                        </span>
                      ) : null}
                    </TableCell>
                    <TableCell className="tabular-nums max-sm:hidden">
                      {span(o.cpuSeconds)}
                    </TableCell>
                    <TableCell className="tabular-nums">{usd(o.cost)}</TableCell>
                    <TableCell className="tabular-nums max-md:hidden">{usd(o.hosted)}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>
        )}
      </section>

      {shown.length === 0 ? null : (
        <section aria-labelledby="costed" className="flex flex-col gap-3">
          <h2 id="costed" className={typeScale.section}>
            Jobs
          </h2>
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Job</TableHead>
                  <TableHead className="max-sm:hidden">Took</TableHead>
                  <TableHead>CPU seconds</TableHead>
                  <TableHead className="max-md:hidden">Peak memory</TableHead>
                  <TableHead>Cost</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {shown.slice(0, all ? undefined : FEW).map((j) => (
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
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {span(j.ended - j.started)}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums">
                      {j.cpu_seconds === null ? (
                        <Badge variant="outline">not measured</Badge>
                      ) : (
                        j.cpu_seconds.toFixed(1)
                      )}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-md:hidden">
                      {j.peak_bytes === null ? "—" : gb(Math.round(j.peak_bytes / 2 ** 20))}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums">
                      {j.cpu_seconds === null ? "—" : usd(cost(j, prices) ?? 0)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>
          {shown.length > FEW ? (
            <Button size="sm" variant="ghost" className="self-start" onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `Show all ${shown.length}`}
            </Button>
          ) : null}
        </section>
      )}

      <p className={cn(typeScale.caption, "text-muted-foreground")}>
        A job counts on the day it started, once it has ended. Only measured CPU time is priced,
        from the job's cgroup, however many threads it used. A job without a measurement is left out
        of the sums. Containers that a GitHub job starts itself, such as image builds, are not
        measured. The last column compares the same minutes on GitHub’s standard runner, without
        assuming any speedup. Memory and disk are not metered separately. Changing the price
        recalculates these theoretical historic estimates; previously sent OBOP counters stay at
        their original price.
      </p>

      {pricing ? (
        <FormDialog
          title="Price"
          description={`The default is $${report.default.per_minute} per minute for ${report.default.vcpus} vCPUs. GitHub's list price for its standard Linux x64 runner is $${github.per_minute}.`}
          button="Save"
          close={() => setPricing(false)}
          submit={async (form) => {
            await api.setPrices({
              per_minute: Number(form.get("per_minute")),
              vcpus: Number(form.get("vcpus")),
            });
            setChanged((n) => n + 1);
          }}
        >
          <Field label="US dollars per minute" name="per_minute">
            <Input type="number" min="0" step="any" defaultValue={prices.per_minute} required />
          </Field>
          <Field label="vCPUs that a minute buys" name="vcpus">
            <Input type="number" min="0.1" step="any" defaultValue={prices.vcpus} required />
          </Field>
        </FormDialog>
      ) : null}
    </div>
  );
}
