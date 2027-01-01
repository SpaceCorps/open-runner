import { useRef } from "react";
import {
  Badge,
  Button,
  cn,
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
  typeScale,
} from "@spacecorps/components/ui";
import { ChevronLeft, X } from "lucide-react";

import { CostGroups, type Row } from "./CostGroups.tsx";
import { CostJobs } from "./CostJobs.tsx";
import { span } from "./format.ts";
import { total, usd, type CostJob, type Prices } from "./pricing.ts";
import { Assign, type Target } from "./ProjectDialogs.tsx";
import {
  along,
  assign,
  grouped,
  place,
  projectOf,
  ruled,
  type Crumb,
  type Kind,
  type Project,
} from "./projects.ts";

export const NO_REPOSITORY = "No repository";
export const NO_PROJECT = "No project";

const RULES: [Kind, string][] = [
  ["organizations", "Organization"],
  ["repositories", "Repository"],
  ["folders", "Folder"],
];

/** The last part of a path. */
const last = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** What the jobs that ran from one place are called. */
function placeName(job: CostJob): string {
  if (job.folder) return job.folder;
  return job.owner ? "No folder known" : `No folder known (${job.repository})`;
}

/** The project that all of these jobs are in, "" for none. */
function theirs(jobs: CostJob[], projects: Project[]): string {
  const names = new Set(jobs.map((j) => projectOf(j, projects)));
  return names.size > 1 ? "Several projects" : ([...names][0] ?? "");
}

/**
 * The side panel: what one organization or project spent in the period, by project, repository and folder, down to the
 * jobs.
 */
export function Breakdown({
  crumbs,
  go,
  jobs,
  period,
  projects,
  prices,
  github,
  pick,
  rename,
  remove,
  drop,
  saving,
}: {
  crumbs: Crumb[];
  /** Shows these steps; none closes the panel. */
  go: (crumbs: Crumb[]) => void;
  /** The jobs of the period. */
  jobs: CostJob[];
  period: string;
  projects: Project[];
  prices: Prices;
  github: Prices;
  pick: (target: Target) => void;
  rename: (project: string) => void;
  remove: (project: string) => void;
  /** Saves the projects without one rule. */
  drop: (projects: Project[]) => void;
  /** A change of the projects is on its way: the next one would be made to the old ones. */
  saving: boolean;
}) {
  // What is shown while the panel slides shut.
  const kept = useRef(crumbs);
  if (crumbs.length) kept.current = crumbs;
  const steps = kept.current;
  const crumb = steps.at(-1);
  const mine = crumb ? along(jobs, steps, projects) : [];
  const sum = total(mine, prices, github);

  const into = (kind: Crumb["kind"], value: string, label: string) => () =>
    go([...steps, { kind, value, label }]);
  const groups = (of: CostJob[], key: (j: CostJob) => string) => grouped(of, key, prices, github);

  const byProject = (): Row[] =>
    groups(mine, (j) => projectOf(j, projects)).map((g) => ({
      ...g,
      label: g.key || NO_PROJECT,
      open: into("project", g.key, g.key || NO_PROJECT),
    }));
  const byOrganization = (of: CostJob[]): Row[] =>
    groups(of, (j) => j.owner).map((g) => ({
      ...g,
      label: g.key,
      open: into("organization", g.key, g.key),
      action: (
        <Assign
          pick={pick}
          target={{
            kind: "organizations",
            value: g.key,
            now: ruled(projects, "organizations", g.key),
          }}
        />
      ),
    }));
  const byRepository = (of: CostJob[]): Row[] =>
    groups(of, (j) => j.repository).map((g) => ({
      ...g,
      label: g.key,
      open: into("repository", g.key, g.key),
      action: (
        <Assign
          pick={pick}
          target={{
            kind: "repositories",
            value: g.key,
            now: projectOf({ ...g.jobsOf[0]!, folder: "" }, projects),
          }}
        />
      ),
    }));
  const byFolder = (of: CostJob[]): Row[] =>
    groups(of, place).map((g) => {
      const job = g.jobsOf[0]!;
      const label = placeName(job);
      return {
        ...g,
        label,
        open: into("folder", g.key, job.folder ? last(job.folder) : label),
        action: job.folder ? (
          <Assign
            pick={pick}
            target={{ kind: "folders", value: job.folder, now: theirs(g.jobsOf, projects) }}
          />
        ) : undefined,
      };
    });

  const section = (title: string, first: string, rows: Row[]) =>
    rows.length ? (
      <section key={title} aria-label={title} className="flex flex-col gap-2">
        <h3 className={typeScale.section}>{title}</h3>
        <CostGroups first={first} rows={rows} />
      </section>
    ) : null;
  const jobList = (
    <section aria-label="Jobs" className="flex flex-col gap-2">
      <h3 className={typeScale.section}>Jobs</h3>
      <CostJobs jobs={mine} prices={prices} narrow />
    </section>
  );

  const owned = mine.filter((j) => j.owner);
  const loose = mine.filter((j) => !j.owner);
  const without = section("Without a repository, by folder", "Folder", byFolder(loose));
  let content = null;
  if (!mine.length)
    content = <p className="text-muted-foreground">No jobs ended here in this period.</p>;
  else if (crumb?.kind === "organization")
    content = (
      <>
        {section("By project", "Project", byProject())}
        {section("By repository", "Repository", byRepository(owned))}
        {without}
      </>
    );
  else if (crumb?.kind === "project")
    content = (
      <>
        {section("By organization", "Organization", byOrganization(owned))}
        {section("By repository", "Repository", byRepository(owned))}
        {without}
      </>
    );
  else if (crumb?.kind === "repository" && mine.some((j) => j.folder))
    content = section("By folder", "Folder", byFolder(mine));
  else content = jobList;

  const project = crumb?.kind === "project" ? projects.find((p) => p.name === crumb.value) : null;
  const rules = project ? RULES.flatMap(([kind]) => project[kind]).length : 0;

  return (
    <Sheet open={crumbs.length > 0} onOpenChange={(open) => !open && go([])}>
      <SheetContent
        side="right"
        className="flex w-full flex-col gap-4 overflow-y-auto sm:max-w-2xl"
      >
        <SheetHeader>
          {steps.length > 1 ? (
            <Button
              size="sm"
              variant="ghost"
              className="-ml-2 self-start"
              onClick={() => go(steps.slice(0, -1))}
            >
              <ChevronLeft />
              {steps.at(-2)?.label}
            </Button>
          ) : null}
          <SheetTitle className="break-all">{crumb?.label}</SheetTitle>
          <SheetDescription>
            {crumb ? `${crumb.kind[0]!.toUpperCase()}${crumb.kind.slice(1)} · ` : ""}
            {period}
          </SheetDescription>
        </SheetHeader>

        <dl className="grid grid-cols-3 gap-2">
          {[
            ["Cost", usd(sum.cost)],
            ["CPU time", span(sum.cpuSeconds)],
            ["Jobs", `${sum.jobs}${sum.unmeasured ? ` (${sum.unmeasured} not measured)` : ""}`],
          ].map(([name, value]) => (
            <div key={name} className="rounded-md border p-2">
              <dt className={cn(typeScale.caption, "text-muted-foreground")}>{name}</dt>
              <dd className="font-medium tabular-nums">{value}</dd>
            </div>
          ))}
        </dl>

        {crumb?.kind === "repository" || (crumb?.kind === "organization" && crumb.value) ? (
          <div className="flex items-center gap-2">
            <span className={cn(typeScale.caption, "text-muted-foreground")}>Project</span>
            <Assign
              pick={pick}
              target={
                crumb.kind === "organization"
                  ? {
                      kind: "organizations",
                      value: crumb.value,
                      now: ruled(projects, "organizations", crumb.value),
                    }
                  : {
                      kind: "repositories",
                      value: crumb.value,
                      now: projectOf(
                        {
                          owner: crumb.value.split("/")[0]!,
                          repository: crumb.value,
                          folder: "",
                        },
                        projects,
                      ),
                    }
              }
            />
          </div>
        ) : null}

        {project ? (
          <section aria-label="What belongs to it" className="flex flex-col gap-2">
            <div className="flex flex-wrap gap-2">
              <Button size="sm" variant="outline" onClick={() => rename(project.name)}>
                Rename
              </Button>
              <Button size="sm" variant="outline" onClick={() => remove(project.name)}>
                Delete
              </Button>
            </div>
            {rules ? (
              <ul className="flex flex-col gap-1">
                {RULES.flatMap(([kind, what]) =>
                  project[kind].map((value) => (
                    <li key={`${kind} ${value}`} className="flex items-center gap-2">
                      <Badge variant="outline">{what}</Badge>
                      <span className="min-w-0 flex-1 break-all">{value}</span>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={saving}
                        aria-label={`Take ${value} out of ${project.name}`}
                        onClick={() => drop(assign(projects, kind, value, ""))}
                      >
                        <X />
                      </Button>
                    </li>
                  )),
                )}
              </ul>
            ) : (
              <p className={cn(typeScale.caption, "text-muted-foreground")}>
                Nothing belongs to it yet. Open an organization and add it, one of its repositories
                or a folder.
              </p>
            )}
          </section>
        ) : null}

        {content}
      </SheetContent>
    </Sheet>
  );
}
