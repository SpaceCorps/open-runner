import { useState } from "react";
import { Button, Callout } from "@spacecorps/components/ui";

import { api, type Overview } from "./api.ts";
import { label, notices, type Fix } from "./notices.ts";
import { Confirm, text } from "./parts.tsx";

const KEPT = "open-runner-dismissed";

const work = (fix: Fix) => {
  switch (fix.do) {
    case "limit":
      return api.setLimit(fix.project, `${fix.gb}G`);
    case "clean":
      return api.cleanRepo(fix.project);
    case "auto-budget":
      return api.setBudget("auto");
    case "docker":
      return api.cleanDocker();
  }
};

/** What went wrong lately, each with what can be done about it. */
export function Notices({
  overview,
  refresh,
}: {
  overview: Overview;
  refresh: () => Promise<void>;
}) {
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(
    () => new Set(JSON.parse(localStorage.getItem(KEPT) ?? "[]") as string[]),
  );
  /** The notice whose fix is being made, and how each fix went. */
  const [busy, setBusy] = useState("");
  const [said, setSaid] = useState<Record<string, string>>({});
  /** A fix that deletes something is asked about first. */
  const [asked, setAsked] = useState<{ key: string; fix: Fix }>();

  const dismiss = (key: string) => {
    const next = [...dismissed, key].slice(-200);
    localStorage.setItem(KEPT, JSON.stringify(next));
    setDismissed(new Set(next));
  };
  const make = async (key: string, fix: Fix) => {
    setBusy(key);
    try {
      const { message } = await work(fix);
      setSaid((s) => ({ ...s, [key]: message.trim() || "Done." }));
      await refresh();
    } catch (e) {
      setSaid((s) => ({ ...s, [key]: text(e) }));
    } finally {
      setBusy("");
    }
  };

  const list = notices(overview, dismissed);
  if (!list.length) return null;
  return (
    <section aria-label="Notifications" className="flex flex-col gap-2">
      {list.map((n) => (
        <Callout key={n.key} variant="warning" title={n.title} onDismiss={() => dismiss(n.key)}>
          <p>{n.advice}</p>
          {said[n.key] ? <p className="font-medium">{said[n.key]}</p> : null}
          <div className="mt-2 flex flex-wrap gap-2">
            {n.fixes.map((fix) => (
              <Button
                key={fix.do}
                size="sm"
                variant={fix.do === "clean" || fix.do === "docker" ? "destructive" : "default"}
                disabled={busy === n.key}
                onClick={() =>
                  fix.do === "clean" || fix.do === "docker"
                    ? setAsked({ key: n.key, fix })
                    : void make(n.key, fix)
                }
              >
                {label(fix)}
              </Button>
            ))}
            {n.job ? (
              <Button
                size="sm"
                variant="outline"
                onClick={() => (location.hash = `#/jobs/${n.job}`)}
              >
                Open the job
              </Button>
            ) : null}
          </div>
        </Callout>
      ))}
      {asked ? (
        <Confirm
          title={`${label(asked.fix)}?`}
          button={asked.fix.do === "docker" ? "Delete them" : "Clean up"}
          close={() => setAsked(undefined)}
          // Not waited for, so the dialog closes at once.
          action={async () => void make(asked.key, asked.fix)}
        >
          {asked.fix.do === "clean"
            ? `The caches and ended jobs of ${asked.fix.project} go. The next job builds from nothing.`
            : "Docker images and build cache that nothing uses go."}
        </Confirm>
      ) : null}
    </section>
  );
}
