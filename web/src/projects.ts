/**
 * Which project a job belongs to, and the costs sorted by it. A project names organizations, repositories and folders.
 * A job is in at most one, and the most specific rule wins: a folder (the longest first), then the repository, then the
 * organization. crates/projects follows the same rules on the box; change both together.
 */
import { total, type CostJob, type Prices, type Total } from "./pricing.ts";

export interface Project {
  name: string;
  organizations: string[];
  /** "owner/name" */
  repositories: string[];
  /** The starts of paths, as jobs report them. */
  folders: string[];
}

export type Kind = "organizations" | "repositories" | "folders";

/** A path as it is compared: with "/" between its parts, and no case when it is one of Windows. */
export function folderKey(path: string): string {
  const key = path.replaceAll("\\", "/").replace(/\/+$/, "");
  return /^([a-z]:|\/\/)/i.test(key) ? key.toLowerCase() : key;
}

const ruleKey = (kind: Kind, value: string) =>
  kind === "folders" ? folderKey(value) : value.toLowerCase();

const inside = (folder: string, rule: string) => folder === rule || folder.startsWith(`${rule}/`);

export function projectOf(
  job: Pick<CostJob, "owner" | "repository" | "folder">,
  projects: Project[],
): string {
  const folder = folderKey(job.folder);
  let name = "";
  let longest = 0;
  for (const p of projects)
    for (const f of p.folders) {
      const rule = folderKey(f);
      if (rule.length > longest && inside(folder, rule)) [name, longest] = [p.name, rule.length];
    }
  // Without an owner the repository is only a project's name on the box.
  if (name || !job.owner) return name;
  return (
    ruled(projects, "repositories", job.repository) || ruled(projects, "organizations", job.owner)
  );
}

/** The project that has exactly this rule, "" for none. */
export function ruled(projects: Project[], kind: Kind, value: string): string {
  const key = ruleKey(kind, value);
  return projects.find((p) => p[kind].some((v) => ruleKey(kind, v) === key))?.name ?? "";
}

/**
 * The projects with the rule moved to the project of this name, which is made if there is none. "" takes it out of all.
 */
export function assign(projects: Project[], kind: Kind, value: string, name: string): Project[] {
  const key = ruleKey(kind, value);
  const without = projects.map((p) => ({
    ...p,
    [kind]: p[kind].filter((v) => ruleKey(kind, v) !== key),
  }));
  if (!name) return without;
  const all = without.some((p) => p.name === name)
    ? without
    : [...without, { name, organizations: [], repositories: [], folders: [] }];
  return all.map((p) => (p.name === name ? { ...p, [kind]: [...p[kind], value] } : p));
}

export interface Group extends Total {
  key: string;
  jobsOf: CostJob[];
}

/** The jobs by the key of each, with their sums, the most expensive first. */
export function grouped(
  jobs: CostJob[],
  key: (job: CostJob) => string,
  prices: Prices,
  github: Prices,
): Group[] {
  const groups = new Map<string, CostJob[]>();
  for (const job of jobs) {
    const mine = groups.get(key(job));
    if (mine) mine.push(job);
    else groups.set(key(job), [job]);
  }
  return [...groups]
    .map(([k, jobsOf]) => ({ key: k, jobsOf, ...total(jobsOf, prices, github) }))
    .sort((a, b) => b.cost - a.cost || a.key.localeCompare(b.key));
}

/** Where a job ran from: its folder, or for one without a repository the name of its project on the box. */
export function place(job: CostJob): string {
  if (job.folder) return `f${folderKey(job.folder)}`;
  return job.owner ? "" : `n${job.repository}`;
}

/** One step into the breakdown. */
export interface Crumb {
  kind: "organization" | "project" | "repository" | "folder";
  /** The organization, the project or the repository, "" for none; for a folder its `place`. */
  value: string;
  label: string;
}

/** The jobs that all the steps lead to. */
export function along(jobs: CostJob[], crumbs: Crumb[], projects: Project[]): CostJob[] {
  return jobs.filter((job) =>
    crumbs.every(({ kind, value }) => {
      if (kind === "organization") return job.owner === value;
      if (kind === "project") return projectOf(job, projects) === value;
      if (kind === "repository") return job.owner !== "" && job.repository === value;
      return place(job) === value;
    }),
  );
}

/** The most lines of their own in the graph; the rest are one line, "Other". */
export const LINES = 5;

/**
 * The keys that get a line and a colour of their own: the most expensive of all the history, so that a colour stays
 * with its organization or project when the period changes.
 */
export const leading = (jobs: CostJob[], key: (job: CostJob) => string, prices: Prices): string[] =>
  grouped(jobs, key, prices, prices)
    .filter((g) => g.cost > 0)
    .slice(0, LINES)
    .map((g) => g.key);

/**
 * Every key a line can be picked for: those of all the history, the most expensive first, then the `others`, such as
 * projects without a job.
 */
export function every(
  jobs: CostJob[],
  key: (job: CostJob) => string,
  prices: Prices,
  others: string[],
): string[] {
  const found = grouped(jobs, key, prices, prices).map((g) => g.key);
  return [...found, ...others.filter((o) => !found.includes(o)).sort((a, b) => a.localeCompare(b))];
}
