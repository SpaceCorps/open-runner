import type { Overview } from "./api.ts";
import { isActive } from "./format.ts";

/** A line of the jobs table: a job of Open Runner, or one that GitHub Actions runs on this machine. */
export interface Row {
  key: string;
  name: string;
  /** Empty when there is nothing to open. */
  href: string;
  github: boolean;
  source: string;
  state: string;
  worker: string;
  /** "Repository / folder": what the job belongs to. */
  place: string;
  /** The whole of it, for a tooltip: the repository and the folder's path where they are known. */
  detail: string;
  mem_mb: number | null;
  started: number | null;
  ended: number | null;
}

/** "name" of "owner/name": the owner is in the tooltip, as the whole of it would crowd the table. */
const repoName = (repository: string) => repository.slice(repository.indexOf("/") + 1);

/** The last part of a folder's path, of Windows or not. A root such as "/" or "C:\\" stays whole. */
export function lastPart(path: string): string {
  // Only a Windows path, which starts with a drive or two backslashes, is split at backslashes.
  const parts = path.split(/^([a-z]:|\\\\)/i.test(path) ? /[\\/]+/ : /\/+/).filter(Boolean);
  const last = parts.at(-1);
  return last === undefined || /^[a-z]:$/i.test(last) ? path : last;
}

/** All jobs: those that wait or run first, then the newest. */
export function allJobs({ jobs, runners }: Overview): Row[] {
  const own = jobs.map((j): Row => ({
    key: j.id,
    name: j.command,
    href: `#/jobs/${j.id}`,
    github: false,
    source: j.source,
    state: j.state,
    worker: j.worker ?? (j.requested_worker === "any" ? "—" : j.requested_worker),
    // A job from before this was kept has only its project's name.
    place: repoName(j.repository) || lastPart(j.folder) || j.project,
    detail: [j.repository, j.folder].filter(Boolean).join("\n") || j.project,
    mem_mb: j.mem_mb,
    started: j.started,
    ended: j.ended,
  }));
  const github = runners.jobs.map((j): Row => ({
    key: `${j.runner} ${j.started}`,
    name: j.workflow ? `${j.workflow} / ${j.job}` : j.job,
    href: j.repo && j.run ? `https://github.com/${j.repo}/actions/runs/${j.run}` : "",
    github: true,
    source: "GitHub Actions",
    state: j.state,
    worker: j.runner,
    place: repoName(j.repo) || "—",
    detail: [j.repo, j.branch, j.runner].filter(Boolean).join(" · "),
    mem_mb: null,
    started: j.started,
    ended: j.ended,
  }));
  // A job without a start waits, or never began.
  const rank = (r: Row) => (isActive(r.state) ? 1 : 0);
  return [...own, ...github].sort(
    (a, b) => rank(b) - rank(a) || (b.started ?? Infinity) - (a.started ?? Infinity) || 0,
  );
}
