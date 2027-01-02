/** The calls of `open-runner web`. The fields are those of the Rust structs, in src/jobs.rs and src/repos.rs. */
import type { CostJob, Prices } from "./pricing.ts";
import type { Project } from "./projects.ts";

export interface Job {
  id: string;
  state: string;
  worker: string | null;
  requested_worker: string;
  os: string;
  arch: string;
  exit: number | null;
  started: number | null;
  ended: number | null;
  phases?: Record<string, number>;
  cpu: number;
  mem_mb: number;
  disk_mb: number;
  timeout: number;
  priority: string;
  image: string;
  project: string;
  /** Empty for a job on a folder that was sent. */
  commit: string;
  /** The computer that sent it, or "web page". Empty for a job from before this was kept. */
  source: string;
  /** The folder it was sent from, on that computer. Empty when it was not sent from one, or is older. */
  folder: string;
  /** "owner/name" on GitHub, empty when that is not known. */
  repository: string;
  /** Of a failed job: "tests", "build" or "command" (not found), empty when its log doesn't say. */
  why?: string;
  command: string;
}

export interface Worker {
  name: string;
  online: boolean;
  os: string;
  arch: string;
  threads: number;
  budget_mb: number;
  disk_free_mb: number;
  jobs_mb: number;
  jobs_cpu: number;
  cpu_busy_1m?: number | null;
  cpu_window_s?: number | null;
}

export interface Box {
  /** The box's own host name. */
  name: string;
  workers: Worker[];
  now: number;
  load: number;
  cpu_busy?: number | null;
  cpu_busy_1m?: number | null;
  cpu_window_s?: number | null;
  disk_wait?: number;
  threads: number;
  mem_mb: number;
  mem_free_mb: number;
  disk_mb: number;
  disk_free_mb: number;
  budget_mb: number;
  /** Jobs start for as long as the machine has room; the budget is only the most for one job. */
  budget_auto: boolean;
  jobs_mb: number;
}

/** A job of a GitHub Actions runner on the box, as in src/runners.rs. */
export interface RunnerJob {
  runner: string;
  started: number;
  ended: number | null;
  state: string;
  /** These four are empty unless the runner logs them. */
  repo: string;
  run: string;
  branch: string;
  workflow: string;
  job: string;
}

export interface Overview {
  host: string;
  box: Box;
  jobs: Job[];
  runners: { jobs: RunnerJob[] };
}

export interface Repo {
  name: string;
  /** Empty for folders that were sent. */
  url: string;
  limit_mb: number;
  used_mb: number;
  cache_mb: number;
  jobs: number;
}

/** The package cache the box's jobs use, as in src/cache.rs. */
export interface PackageCache {
  /** Empty when none is used. */
  url: string;
  /** Whether it answers from the box now. */
  answers: boolean;
}

export interface DockerUse {
  kind: string;
  size: string;
  unused: string;
}

export interface ResultFile {
  path: string;
  bytes: number;
}

/** What can be set for a job. What is left out comes from the project's open-runner.toml. */
export interface JobOptions {
  command: string[];
  out: string[];
  cache: string[];
  env: string[];
  image?: string;
  os?: string;
  arch?: string;
  worker?: string;
  cpu?: number;
  mem?: string;
  disk?: string;
  timeout?: string;
  priority?: string;
}

export interface NewJob {
  repo?: string;
  ref?: string;
  upload?: string;
  project?: string;
  options: JobOptions;
}

/** A GitHub Actions job, as in src/actions.rs. Times are seconds since 1970. */
export interface ActionJob {
  repo: string;
  workflow: string;
  branch: string;
  /** Empty for a run that has no jobs yet. */
  job: string;
  state: string;
  done: boolean;
  created: number | null;
  started: number | null;
  ended: number | null;
  runner: string;
  url: string;
}

export interface ActionsReport {
  configured: boolean;
  now: number;
  /** Only those that are queued for this machine, the oldest first. */
  jobs: ActionJob[];
  errors: string[];
}

export interface Costs {
  projects: Project[];
  jobs: CostJob[];
  /** Why the history could not be brought up to date the last time, when it could not. */
  collect_error?: string | null;
  prices: Prices;
  /** The price until another is saved. */
  default: Prices;
  /** GitHub's list price for its standard runner. */
  github: Prices;
  /** Optional for an older server. */
  pricing_model_version?: number;
}

export interface Repositories {
  /** Every known "owner/name", each once. */
  repositories: string[];
  projects: Project[];
  /** The places that could not be read, and why. */
  errors: string[];
}

/** One job of a workflow with how long its runs took, from the saved history. Times are seconds. */
export interface AnalyticsJob {
  repository: string;
  job: string;
  runs: number;
  failed: number;
  total_s: number;
  avg_s: number;
  max_s: number;
  recent: { ended: number; seconds: number; failed: boolean }[];
}

export interface Analytics {
  days: number;
  /** The one that took the most in all first. */
  jobs: AnalyticsJob[];
}

export interface AiSettings {
  configured: boolean;
  model: string;
  /** The last 4 characters of the saved key, or "". The key itself is never sent to the page. */
  key_hint: string;
  models: string[];
}

export interface Suggestion {
  title: string;
  why: string;
  saves_minutes: number;
  change: string;
  effort: "small" | "medium" | "large";
  risk: string;
}

export interface Hotspot {
  kind: "test_program" | "slow_test" | "build" | "quiet_gap";
  name: string;
  seconds: number;
  detail: string;
}

/** What was read from the runs of one job, and what the model said about it. */
export interface Analysis {
  state: "none" | "running" | "done" | "failed";
  error: string | null;
  at: number | null;
  runs_read: number;
  /** `share` is the part of the job's time, from 0 to 1. */
  steps: { name: string; avg_s: number; max_s: number; share: number }[];
  hotspots: Hotspot[];
  log_note: string | null;
  ai: null | { model: string; summary: string; suggestions: Suggestion[] };
}

/** There is no session, or it has ended. */
export class SignedOut extends Error {}

async function call(path: string, init: RequestInit = {}): Promise<Response> {
  const answer = await fetch(`/api/${path}`, { ...init, headers: { "X-Open-Runner": "1" } });
  if (answer.ok) return answer;
  const { message } = (await answer.json().catch(() => ({}))) as { message?: string };
  if (answer.status === 401 && path !== "login") throw new SignedOut(message);
  throw new Error(message ?? `The server answered with error ${answer.status}`);
}

async function get<T>(path: string): Promise<T> {
  return (await (await call(path)).json()) as T;
}

async function post<T = { message: string }>(path: string, body: unknown = null): Promise<T> {
  return (await (await call(path, { method: "POST", body: JSON.stringify(body) })).json()) as T;
}

const part = encodeURIComponent;

export const api = {
  login: (username: string, password: string) => post("login", { username, password }),
  logout: () => post("logout"),
  costs: () => get<Costs>("costs"),
  analytics: (days: number) => get<Analytics>(`analytics?days=${days}`),
  ai: () => get<AiSettings>("ai"),
  setAi: (settings: { key?: string; model: string; remove?: boolean }) =>
    post<AiSettings>("ai", settings),
  analysis: (repository: string, job: string) =>
    get<Analysis>(`analysis?repository=${part(repository)}&job=${part(job)}`),
  analyse: (repository: string, job: string, ai: boolean) =>
    post<Analysis>("analysis", { repository, job, ai }),
  repositories: () => get<Repositories>("repositories"),
  setPrices: (prices: Prices) => post("prices", prices),
  setProjects: (was: Project[], next: Project[]) => post("projects", [was, next]),
  overview: () => get<Overview>("overview"),
  actions: () => get<ActionsReport>("actions"),
  repos: () => get<{ repos: Repo[]; docker: DockerUse[] }>("repos"),
  addRepo: (url: string, name: string, disk: string) =>
    post<{ name: string }>("repos", { url, name, disk }),
  setLimit: (name: string, disk: string) => post(`repos/${part(name)}/limit`, disk),
  cleanRepo: (name: string) => post(`repos/${part(name)}/clean`),
  removeRepo: (name: string) => post(`repos/${part(name)}/remove`),
  cleanDocker: () => post("docker/clean"),
  cache: () => get<PackageCache>("cache"),
  setCache: (url: string) => post<PackageCache>("cache", url),
  startJob: (job: NewJob) => post<{ id: string }>("jobs", job),
  cancel: (id: string) => post(`jobs/${id}/cancel`),
  cleanJobs: () => post("clean"),
  setBudget: (memory: string) => post("budget", memory),
  files: (id: string) => get<ResultFile[]>(`jobs/${id}/files`),
  fileUrl: (id: string, path: string) => `/api/jobs/${id}/file?path=${part(path)}`,
  resultsUrl: (id: string) => `/api/jobs/${id}/results.tar`,
  newUpload: async () => (await post<{ id: string }>("uploads")).id,
  upload: (id: string, path: string, file: File) =>
    call(`uploads/${id}?path=${part(path)}`, { method: "PUT", body: file }),
  /** The log from a byte on, or its last part when `from` is -1. */
  log: async (id: string, from: number) => {
    const answer = await call(`jobs/${id}/log?from=${from}`);
    return {
      start: Number(answer.headers.get("X-Log-Start")),
      bytes: new Uint8Array(await answer.arrayBuffer()),
    };
  },
};
