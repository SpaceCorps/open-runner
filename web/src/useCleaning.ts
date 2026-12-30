import { useState } from "react";

import { api, type Job } from "./api.ts";
import { isActive } from "./format.ts";
import { text } from "./parts.tsx";

/**
 * Deletes the ended jobs without holding up the page: the box can take a while over their files. Kept above the pages,
 * so that it goes on when another page is opened.
 */
export function useCleaning(refresh: () => Promise<void>) {
  const [deleting, setDeleting] = useState<ReadonlySet<string>>(new Set());
  const [error, setError] = useState("");

  const clean = async (jobs: Job[]) => {
    setError("");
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

  return { deleting, error, clean: (jobs: Job[]) => void clean(jobs) };
}

export type Cleaning = ReturnType<typeof useCleaning>;
