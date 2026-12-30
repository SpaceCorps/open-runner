/** The calls of `open-runner web`. The fields are those of the Rust structs, in src/jobs.rs and src/repos.rs. */
import type { CostJob, Prices } from "./pricing.ts";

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
}

export interface Box {
  /** The box's own host name. */
  name: string;
  workers: Worker[];
  now: number;
  load: number;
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
  jobs: CostJob[];
  prices: Prices;
  /** The price until another is saved. */
  default: Prices;
  /** GitHub's list price for its standard runner. */
  github: Prices;
}

/** What `rtm` of RustTaskManager says, see its crates/rtm-cli/src/json.rs. Sizes are bytes, rates bytes per second, and
 * what the system denies is null. */
export interface TaskProcess {
  pid: number;
  parent: number;
  name: string;
  command: string;
  user: string;
  state: string;
  threads: number;
  cpu_percent: number | null;
  memory: number | null;
  read_rate: number | null;
  write_rate: number | null;
}

export interface TaskPort {
  protocol: string;
  local: string;
  remote: string | null;
  /** Empty for UDP. */
  state: string;
  pid: number | null;
  name: string;
}

export interface TaskStatus {
  cpu_percent: number;
  cores_percent: number[];
  memory: { total: number; used: number; swap_total: number; swap_used: number };
  disks: { name: string; read_rate: number; write_rate: number }[];
  networks: { name: string; receive_rate: number; send_rate: number }[];
  volumes: { mount: string; total: number; free: number }[];
}

export type Tasks =
  | { missing: true; host: string }
  | {
      missing?: false;
      host: string;
      status: TaskStatus;
      processes: TaskProcess[];
      ports: TaskPort[];
    };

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
  setPrices: (prices: Prices) => post("prices", prices),
  overview: () => get<Overview>("overview"),
  actions: () => get<ActionsReport>("actions"),
  tasks: (machine: string) => get<Tasks>(`tasks/${part(machine)}`),
  repos: () => get<{ repos: Repo[]; docker: DockerUse[] }>("repos"),
  addRepo: (url: string, name: string, disk: string) =>
    post<{ name: string }>("repos", { url, name, disk }),
  setLimit: (name: string, disk: string) => post(`repos/${part(name)}/limit`, disk),
  cleanRepo: (name: string) => post(`repos/${part(name)}/clean`),
  removeRepo: (name: string) => post(`repos/${part(name)}/remove`),
  cleanDocker: () => post("docker/clean"),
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
