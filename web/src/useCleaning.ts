import { useState } from "react";

import { api, type Job } from "./api.ts";
import { isActive } from "./format.ts";
import { text } from "./parts.tsx";
import type { Row } from "./rows.ts";

/**
 * Deletes the ended jobs without holding up the page: the box can take a while over their files. Kept above the pages,
 * so that it goes on when another page is opened.
 */
const KEPT = "open-runner-cleared";

/**
 * The finished jobs of GitHub's runners are not the box's to delete. This browser hides those that had ended when the
 * list was last cleared.
 */
export const isCleared = (row: Row, cleared: number) =>
  row.github && !isActive(row.state) && row.ended !== null && row.ended <= cleared;

export function useCleaning(refresh: () => Promise<void>) {
  const [deleting, setDeleting] = useState<ReadonlySet<string>>(new Set());
  const [error, setError] = useState("");
  const [cleared, setCleared] = useState(() => Number(localStorage.getItem(KEPT)) || 0);

  const clean = async (jobs: Job[], now: number) => {
    setError("");
    setCleared(now);
    localStorage.setItem(KEPT, String(now));
    setDeleting(new Set(jobs.filter((j) => !isActive(j.state)).map((j) => j.id)));
    try {
      await api.cleanJobs();
      await refresh();
    } catch (e) {
      setError(text(e));
    } finally {
      setDeleting(new Set());
    }
  };

  return { deleting, cleared, error, clean: (jobs: Job[], now: number) => void clean(jobs, now) };
}

export type Cleaning = ReturnType<typeof useCleaning>;
