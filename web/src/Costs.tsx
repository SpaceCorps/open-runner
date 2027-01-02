import { useEffect, useState } from "react";
import { Button, Callout, Card, cn, Field, Input, typeScale } from "@spacecorps/components/ui";
import { ChevronLeft, ChevronRight } from "lucide-react";

import { api, type Costs as Report } from "./api.ts";
import { Breakdown, NO_PROJECT, NO_REPOSITORY } from "./Breakdown.tsx";
import { CostGraph } from "./CostGraph.tsx";
import { CostGroups, type Row } from "./CostGroups.tsx";
import { CostJobs } from "./CostJobs.tsx";
import { Confirm, FormDialog, Loading, text } from "./parts.tsx";
import {
  calendar,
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
import { Assign, AssignDialog, NameDialog, type Target } from "./ProjectDialogs.tsx";
import { every, grouped, leading, projectOf, ruled, type Crumb, type Project } from "./projects.ts";

const UNITS: Unit[] = ["day", "week", "month"];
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

/** What the box last said, shown at once when the page is opened again while it is read anew. */
let last: Report | undefined;

export function Costs() {
  const [report, setReport] = useState<Report | undefined>(last);
  const [trouble, setTrouble] = useState("");
  const [unit, setUnit] = useState<Unit>("month");
  const [date, setDate] = useState(() => startOf("day", new Date()));
  const [pricing, setPricing] = useState(false);
  const [view, setView] = useState<"organizations" | "projects">("organizations");
  /** The steps of the side panel, none when it is shut. */
  const [crumbs, setCrumbs] = useState<Crumb[]>([]);
  const [assigning, setAssigning] = useState<Target>();
  /** The project being renamed, or "" for a new one. */
  const [naming, setNaming] = useState<string>();
  const [removing, setRemoving] = useState<string>();
  const [saving, setSaving] = useState(false);
  /** Counts up when the price or the projects have changed, to read them again. */
  const [changed, setChanged] = useState(0);

  useEffect(() => {
    let timer = 0;
    let over = false;
    // Each look reads the whole saved history from the box, so they are far apart.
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

  const projects = report.projects;
  const save = async (next: Project[]) => {
    setSaving(true);
    try {
      await api.setProjects(projects, next);
      last = { ...report, projects: next };
      setReport(last);
    } finally {
      setSaving(false);
      // Also after a refusal: the projects were changed elsewhere, and are to be read again.
      setChanged((n) => n + 1);
    }
  };
  const byProject = view === "projects";
  const what = byProject ? "project" : "organization";
  const keyOf = (job: CostJob) => (byProject ? projectOf(job, projects) : job.owner);
  const label = (key: string) => key || (byProject ? NO_PROJECT : NO_REPOSITORY);

  const leaders = leading(jobs, keyOf, prices);
  const keys = every(jobs, keyOf, prices, byProject ? projects.map((p) => p.name) : []);
  /** Shown at the graph and again at the table, which are a calendar apart. */
  const grouping = (
    <div className="flex gap-1" role="group" aria-label="Group by">
      {(["organizations", "projects"] as const).map((v) => (
        <Button
          key={v}
          size="sm"
          variant={v === view ? "default" : "outline"}
          aria-pressed={v === view}
          onClick={() => setView(v)}
        >
          {v === "projects" ? "Projects" : "Organizations"}
        </Button>
      ))}
    </div>
  );
  const groups = grouped(shown, keyOf, prices, github);
  // Every project has a row, also one without jobs in this period, so that it can be opened.
  const idle = byProject
    ? projects
        .filter((p) => !groups.some((g) => g.key === p.name))
        .map((p) => ({ key: p.name, ...total([], prices, github) }))
    : [];
  const rows: Row[] = [...groups, ...idle].map((g) => ({
    ...g,
    label: label(g.key),
    open: () => setCrumbs([{ kind: what, value: g.key, label: label(g.key) }]),
    action:
      !byProject && g.key ? (
        <Assign
          pick={setAssigning}
          target={{
            kind: "organizations",
            value: g.key,
            now: ruled(projects, "organizations", g.key),
          }}
        />
      ) : undefined,
  }));

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      {failed}
      {report.collect_error ? (
        <Callout variant="warning" title="The history is not being brought up to date">
          {report.collect_error}
        </Callout>
      ) : null}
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

      <CostGraph
        scope={view}
        controls={grouping}
        jobs={jobs}
        unit={unit}
        day={date}
        prices={prices}
        keys={leaders}
        rest={keys.filter((k) => !leaders.includes(k))}
        keyOf={keyOf}
        label={label}
      />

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
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 id="owners" className={typeScale.section}>
            {byProject ? "Projects" : "Organizations"}
          </h2>
          <div className="flex flex-wrap gap-1">
            {byProject ? (
              <Button size="sm" variant="ghost" onClick={() => setNaming("")}>
                New project
              </Button>
            ) : null}
            {grouping}
          </div>
        </div>
        {rows.length === 0 ? (
          <Card className="p-8 text-center text-muted-foreground">
            {byProject ? "There are no projects yet." : `No jobs ended in this ${unit}.`}
          </Card>
        ) : (
          <CostGroups first={byProject ? "Project" : "Organization"} rows={rows} sum={sum} hosted />
        )}
      </section>

      {shown.length === 0 ? null : (
        <section aria-labelledby="costed" className="flex flex-col gap-3">
          <h2 id="costed" className={typeScale.section}>
            Jobs
          </h2>
          <CostJobs jobs={shown} prices={prices} />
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

      <Breakdown
        crumbs={crumbs}
        go={setCrumbs}
        jobs={shown}
        period={periodName(unit, date)}
        projects={projects}
        prices={prices}
        github={github}
        pick={setAssigning}
        rename={setNaming}
        remove={setRemoving}
        drop={(next) => void save(next).catch((e: unknown) => setTrouble(text(e)))}
        saving={saving}
      />
      {assigning ? (
        <AssignDialog
          target={assigning}
          projects={projects}
          save={save}
          close={() => setAssigning(undefined)}
        />
      ) : null}
      {naming === undefined ? null : (
        <NameDialog
          project={naming || undefined}
          projects={projects}
          save={save}
          close={() => setNaming(undefined)}
          done={(name) =>
            setCrumbs((steps) =>
              steps.map((c) =>
                c.kind === "project" && c.value === naming ? { ...c, value: name, label: name } : c,
              ),
            )
          }
        />
      )}
      {removing === undefined ? null : (
        <Confirm
          title={`Delete the project ${removing}?`}
          button="Delete"
          close={() => setRemoving(undefined)}
          action={async () => {
            await save(projects.filter((p) => p.name !== removing));
            setCrumbs([]);
          }}
        >
          Its jobs and their costs stay. They only no longer count as this project.
        </Confirm>
      )}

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
