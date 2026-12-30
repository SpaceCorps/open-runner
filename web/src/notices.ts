/** What went wrong lately that someone can do something about, and what to suggest. Nothing here touches the box. */
import type { Job, Overview } from "./api.ts";

export type Fix =
  | { do: "limit"; project: string; gb: number }
  | { do: "clean"; project: string }
  | { do: "auto-budget" }
  | { do: "docker" };

export interface Notice {
  /** What is kept when it is dismissed. */
  key: string;
  title: string;
  advice: string;
  /** The job it is about, "" for one about the machine. */
  job: string;
  fixes: Fix[];
}

/** A job older than this is history, not news. */
const RECENT = 24 * 3600;

/** Under this part of the disk free, the machine says so. */
const LOW_DISK = 0.1;

/** Percent of the time waiting for the disk from which the machine says so. */
const BUSY_DISK = 50;

function about(job: Job, autoBudget: boolean): Omit<Notice, "key" | "job"> | undefined {
  const project = job.project;
  switch (job.state) {
    case "disk-full": {
      // Two limits can stop a job: its project's, with caches and old jobs, or its own --disk.
      const repo = /^repo:(\d+)$/.exec(job.why ?? "")?.[1];
      if (repo) {
        const gb = Math.round(Number(repo) / 1024);
        return {
          title: `${project} ran out of disk`,
          advice: `The project may use ${gb} GB with its caches and jobs. Give it more, or delete the old ones, then run the job again.`,
          fixes: [
            { do: "limit", project, gb: gb * 2 },
            { do: "clean", project },
          ],
        };
      }
      return {
        title: `${project} ran out of disk`,
        advice: `The job may use ${Math.round(job.disk_mb / 1024)} GB. Run it again with a higher --disk.`,
        fixes: [{ do: "clean", project }],
      };
    }
    case "out-of-memory":
      return {
        title: `${project} ran out of memory`,
        advice: `It asked for ${Math.round(job.mem_mb / 1024)} GB. Run it again with a higher --mem.`,
        fixes: [],
      };
    case "timeout":
      return {
        title: `${project} ran out of time`,
        advice: "Run it again with a longer --timeout.",
        fixes: [],
      };
    case "rejected":
      return {
        title: `${project} was rejected`,
        advice: autoBudget
          ? "It asked for more than this machine can give. Run it again with a smaller --mem or --cpu."
          : "It asked for more than the memory set aside for jobs.",
        fixes: autoBudget ? [] : [{ do: "auto-budget" }],
      };
    default:
      return undefined;
  }
}

/** The newest first, one for each project and reason. `dismissed` are keys that are not to come back. */
export function notices({ box, jobs }: Overview, dismissed: ReadonlySet<string>): Notice[] {
  const found = new Map<string, Notice>();
  const newest = [...jobs].sort((a, b) => (b.ended ?? 0) - (a.ended ?? 0));
  for (const job of newest) {
    const same = `${job.project} ${job.state}`;
    if (job.ended === null || box.now - job.ended > RECENT || found.has(same)) continue;
    const its = about(job, box.budget_auto);
    if (its) found.set(same, { ...its, key: job.id, job: job.id });
  }
  const list = [...found.values()];
  if ((box.disk_wait ?? 0) >= BUSY_DISK) {
    list.unshift({
      key: `io ${Math.floor(box.now / 3600)}`,
      title: "Jobs are waiting for the disk",
      advice: `Everything stood still for the disk ${box.disk_wait}% of the last seconds, usually from too many links at once. Jobs go on, but slowly; limit them with -j or CARGO_BUILD_JOBS.`,
      job: "",
      fixes: [],
    });
  }
  if (box.disk_free_mb < box.disk_mb * LOW_DISK) {
    list.unshift({
      // Comes back the next day, if it is still so.
      key: `disk ${Math.floor(box.now / RECENT)}`,
      title: "The machine's disk is nearly full",
      advice: "Delete old Docker images and build cache, or clean a repository.",
      job: "",
      fixes: [{ do: "docker" }],
    });
  }
  return list.filter((n) => !dismissed.has(n.key));
}

export function label(fix: Fix): string {
  switch (fix.do) {
    case "limit":
      return `Raise its limit to ${fix.gb} GB`;
    case "clean":
      return "Clean up its storage";
    case "auto-budget":
      return "Set the memory to auto";
    case "docker":
      return "Delete old Docker images";
  }
}
