import type { Job } from "./api.ts";

export const isActive = (state: string) => ["starting", "queued", "running"].includes(state);

/** "512 MB", "1.5 GB" */
export function gb(mb: number): string {
  if (mb < 1024) return `${mb} MB`;
  const n = mb / 1024;
  return `${n < 100 ? n.toFixed(1).replace(/\.0$/, "") : n.toFixed(0)} GB`;
}

export function bytes(n: number): string {
  if (n < 1000) return `${n} bytes`;
  if (n < 1e6) return `${(n / 1e3).toFixed(1)} kB`;
  return n < 1e9 ? `${(n / 1e6).toFixed(1)} MB` : `${(n / 1e9).toFixed(1)} GB`;
}

/** "45s", "3m 20s", "2h 5m" */
export function span(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
  return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
}

/** How long a job has run. `now` is the box's clock, as the browser's may be off. */
export function took(job: Pick<Job, "started" | "ended">, now: number): string {
  return job.started === null ? "" : span((job.ended ?? now) - job.started);
}

export function ago(time: number, now: number): string {
  const s = now - time;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return `${Math.floor(s / 86400)} d ago`;
}

export const words = (state: string) => state.replaceAll("-", " ").replaceAll("_", " ");

/** How long a GitHub job waited for a runner and how long it has run, "" where there is nothing to say. */
export function actionTimes(
  job: { done: boolean; created: number | null; started: number | null; ended: number | null },
  now: number,
): { waited: string; ran: string } {
  const until = job.started ?? (job.done ? null : now);
  return {
    waited: job.created === null || until === null ? "" : span(until - job.created),
    ran: job.started === null ? "" : span((job.ended ?? now) - job.started),
  };
}

/** The lines of a text field that have something in them. */
export const lines = (text: string) =>
  text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);

/** A log has bare line feeds, and a terminal goes back to the first column only for a carriage return. */
export function forTerminal(log: Uint8Array): Uint8Array {
  const feeds = log.reduce((n, b) => n + (b === 10 ? 1 : 0), 0);
  const out = new Uint8Array(log.length + feeds);
  let to = 0;
  for (const b of log) {
    if (b === 10) out[to++] = 13;
    out[to++] = b;
  }
  return out;
}
