import { useEffect, useState } from "react";
import {
  Badge,
  Callout,
  Card,
  cn,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  typeScale,
} from "@spacecorps/components/ui";

import { api, type ActionsReport } from "./api.ts";
import { actionTimes, words } from "./format.ts";
import { text } from "./parts.tsx";

function variant(state: string) {
  if (state === "success") return "success";
  if (state === "in_progress") return "info";
  if (["queued", "waiting", "pending", "requested"].includes(state)) return "secondary";
  if (["cancelled", "skipped", "neutral"].includes(state)) return "warning";
  return "destructive";
}

export function Actions() {
  const [report, setReport] = useState<ActionsReport>();
  const [error, setError] = useState("");

  // The server asks GitHub at most once a minute, so looking more often costs nothing there.
  useEffect(() => {
    let timer = 0;
    let over = false;
    const look = async () => {
      if (!document.hidden) {
        try {
          const found = await api.actions();
          if (!over) {
            setReport(found);
            setError("");
          }
        } catch (e) {
          if (!over) setError(text(e));
        }
      }
      if (!over) timer = window.setTimeout(() => void look(), 10_000);
    };
    void look();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, []);

  return (
    <div className="flex flex-col gap-3 p-4 md:p-6">
      <h2 className={typeScale.section}>GitHub Actions</h2>
      {error ? <Callout variant="error">{error}</Callout> : null}
      {report?.errors.map((e) => (
        <Callout key={e} variant="error">
          {e}
        </Callout>
      ))}
      {!report ? null : !report.configured ? (
        <Card className="p-8 text-center text-muted-foreground">
          No repositories are listed. Add <code>actions = ["owner/name"]</code> to{" "}
          <code>~/.config/open-runner/config.toml</code>.
        </Card>
      ) : report.jobs.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">No runs to show.</Card>
      ) : (
        <Card>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Job</TableHead>
                <TableHead>State</TableHead>
                <TableHead className="max-md:hidden">Runner</TableHead>
                <TableHead className="max-sm:hidden">Waited</TableHead>
                <TableHead className="max-sm:hidden">Ran</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {report.jobs.map((j) => {
                const times = actionTimes(j, report.now);
                const name = j.job ? `${j.workflow} / ${j.job}` : j.workflow;
                return (
                  <TableRow key={`${j.url} ${j.job}`} className="relative">
                    <TableCell className="w-full max-w-0">
                      <a
                        href={j.url}
                        target="_blank"
                        rel="noreferrer"
                        title={name}
                        className={cn(
                          typeScale.body,
                          "block truncate after:absolute after:inset-0 focus-visible:outline-hidden focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset",
                        )}
                      >
                        {name}
                      </a>
                      <p className={cn(typeScale.caption, "truncate text-muted-foreground")}>
                        {`${j.repo} · ${j.branch}`}
                      </p>
                    </TableCell>
                    <TableCell>
                      <Badge variant={variant(j.state)}>{words(j.state)}</Badge>
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-md:hidden">{j.runner}</TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {times.waited}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {times.ran}
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        </Card>
      )}
    </div>
  );
}
