import { useEffect, useRef, useState } from "react";
import {
  Badge,
  Button,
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
import { Sparkles, Timer } from "lucide-react";

import { KINDS, percent, round, taskPrompt } from "./analytics.ts";
import { api, type AiSettings, type Analysis, type Suggestion } from "./api.ts";
import { CopyText } from "./CopyText.tsx";
import { span } from "./format.ts";
import { Loading, text } from "./parts.tsx";

/**
 * The analysis of one job as the box has it, asked again every few seconds for as long as it runs. Give it a `key` of
 * the job, so that another job starts afresh.
 */
function useAnalysis(repository: string, job: string) {
  const [found, setFound] = useState<Analysis>();
  const [trouble, setTrouble] = useState("");
  const [starting, setStarting] = useState(false);
  /** Counts the starts: an answer that was asked for before one is out of date. */
  const starts = useRef(0);

  useEffect(() => {
    let over = false;
    const asked = starts.current;
    api.analysis(repository, job).then(
      (a) => {
        if (!over && asked === starts.current) setFound(a);
      },
      (e: unknown) => {
        if (!over) setTrouble(text(e));
      },
    );
    return () => {
      over = true;
    };
  }, [repository, job]);

  const running = found?.state === "running";
  useEffect(() => {
    if (!running) return;
    let timer = 0;
    let over = false;
    const look = async () => {
      if (!document.hidden) {
        try {
          const next = await api.analysis(repository, job);
          if (over) return;
          setFound(next);
          setTrouble("");
        } catch (e) {
          if (!over) setTrouble(text(e));
        }
      }
      if (!over) timer = window.setTimeout(() => void look(), 3000);
    };
    timer = window.setTimeout(() => void look(), 3000);
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [running, repository, job]);

  const start = async (ai: boolean) => {
    starts.current++;
    setStarting(true);
    setTrouble("");
    try {
      setFound(await api.analyse(repository, job, ai));
    } catch (e) {
      setTrouble(text(e));
    } finally {
      setStarting(false);
    }
  };

  return { found, trouble, start, busy: starting || running };
}

interface Props {
  repository: string;
  job: string;
  /** Undefined until the box has said whether a key is saved. */
  ai: AiSettings | undefined;
}

export function JobAnalysis(props: Props) {
  if (props.repository) return <Analyse {...props} />;
  return (
    <Callout variant="warning" title="This job can't be analysed">
      Its repository was not recorded. Set up the runner's ACTIONS_RUNNER_HOOK_JOB_STARTED script
      from the README, and later runs will record it.
    </Callout>
  );
}

function Analyse({ repository, job, ai }: Props) {
  const { found, trouble, start, busy } = useAnalysis(repository, job);
  const steps = found?.steps ?? [];
  const hotspots = [...(found?.hotspots ?? [])].sort((a, b) => b.seconds - a.seconds);

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant="outline" disabled={busy} onClick={() => void start(false)}>
            <Timer />
            Read step timings
          </Button>
          <Button
            size="sm"
            disabled={busy || !ai}
            onClick={() => {
              if (ai?.configured) void start(true);
              else location.hash = "#/settings";
            }}
          >
            <Sparkles />
            Analyze with AI
          </Button>
        </div>
        <p className={cn(typeScale.caption, "text-muted-foreground")}>
          Analyze with AI sends this job's log and workflow file to Anthropic with your API key, and
          the calls are billed to that key.
          {ai && !ai.configured ? (
            <>
              {" "}
              No key is saved yet:{" "}
              <a className="underline" href="#/settings">
                add one in Settings
              </a>
              .
            </>
          ) : null}
        </p>
      </div>

      {trouble ? (
        <Callout variant="error" title="Can't get the analysis">
          {trouble}
        </Callout>
      ) : null}
      {!found && !trouble ? <Loading what="Asking the box…" /> : null}
      {found?.state === "running" ? (
        // The box shows steps of a running analysis only once it has turned to the model.
        <Loading
          what={
            steps.length ? "Timings read; waiting for the model…" : "Reading the runs of this job…"
          }
        />
      ) : null}
      {found?.state === "failed" ? (
        <Callout variant="error" title="The analysis failed" className="whitespace-pre-wrap">
          {found.error || "The box did not say why."}
        </Callout>
      ) : null}
      {found?.state === "none" ? (
        <p className={cn(typeScale.body, "text-muted-foreground")}>
          The steps and logs of this job have not been read yet.
        </p>
      ) : null}
      {found?.state === "done" ? (
        <p className={cn(typeScale.caption, "text-muted-foreground")}>
          {`Read ${found.runs_read} ${found.runs_read === 1 ? "run" : "runs"}`}
          {found.at ? `, ${new Date(found.at * 1000).toLocaleString()}` : ""}.
          {found.error ? ` ${found.error}` : ""}
        </p>
      ) : null}
      {found?.log_note ? <Callout variant="info">{found.log_note}</Callout> : null}

      {steps.length ? (
        <section aria-label="Steps" className="flex flex-col gap-2">
          <h3 className={typeScale.title}>Where the time goes in a run</h3>
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Step</TableHead>
                  <TableHead>Share</TableHead>
                  <TableHead>Average</TableHead>
                  <TableHead className="max-sm:hidden">Longest</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {steps.map((s, i) => (
                  <TableRow key={`${i} ${s.name}`}>
                    <TableCell className="w-full max-w-0">
                      <span className="block min-w-32 truncate" title={s.name}>
                        {s.name}
                      </span>
                    </TableCell>
                    <TableCell className="tabular-nums">{percent(s.share)}</TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums">
                      {span(s.avg_s)}
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums max-sm:hidden">
                      {span(s.max_s)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>
        </section>
      ) : null}

      {hotspots.length ? (
        <section aria-label="Slowest tests and builds" className="flex flex-col gap-2">
          <h3 className={typeScale.title}>Slowest tests and builds</h3>
          <Card>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>What</TableHead>
                  <TableHead className="max-sm:hidden">Kind</TableHead>
                  <TableHead>Took</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {hotspots.map((h, i) => (
                  <TableRow key={`${i} ${h.name}`}>
                    <TableCell className="w-full max-w-0">
                      <span className="block min-w-40 [overflow-wrap:anywhere] whitespace-normal">
                        {h.name}
                      </span>
                      <span
                        className={cn(
                          typeScale.caption,
                          "block whitespace-normal text-muted-foreground",
                        )}
                      >
                        <span className="sm:hidden">
                          {KINDS[h.kind] ?? h.kind}
                          {h.detail ? " · " : ""}
                        </span>
                        {h.detail}
                      </span>
                    </TableCell>
                    <TableCell className="whitespace-nowrap max-sm:hidden">
                      <Badge variant="outline">{KINDS[h.kind] ?? h.kind}</Badge>
                    </TableCell>
                    <TableCell className="whitespace-nowrap tabular-nums">
                      {span(h.seconds)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>
        </section>
      ) : null}

      {found?.ai ? (
        <section aria-label="Suggestions" className="flex flex-col gap-3">
          <h3 className={typeScale.title}>Suggested changes</h3>
          <p className={cn(typeScale.body, "whitespace-pre-wrap")}>{found.ai.summary}</p>
          <p className={cn(typeScale.caption, "text-muted-foreground")}>
            Written by {found.ai.model}. Check a change before you use it.
          </p>
          {found.ai.suggestions.map((s, i) => (
            <SuggestionCard
              key={`${i} ${s.title}`}
              suggestion={s}
              prompt={taskPrompt(repository, job, s)}
            />
          ))}
        </section>
      ) : null}
    </div>
  );
}

function SuggestionCard({ suggestion: s, prompt }: { suggestion: Suggestion; prompt: string }) {
  return (
    <Card className="flex min-w-0 flex-col gap-3 p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <h4 className={cn(typeScale.title, "min-w-0 [overflow-wrap:anywhere]")}>{s.title}</h4>
        <div className="flex flex-wrap gap-1">
          {s.saves_minutes > 0 ? (
            <Badge variant="success">Saves about {round(s.saves_minutes * 60)}</Badge>
          ) : null}
          <Badge variant="outline">{s.effort} effort</Badge>
        </div>
      </div>
      <p className={cn(typeScale.body, "whitespace-pre-wrap")}>{s.why}</p>
      {s.change ? (
        <pre className="overflow-x-auto rounded-md border bg-muted/50 p-3 font-mono text-xs whitespace-pre-wrap [overflow-wrap:anywhere]">
          <code>{s.change}</code>
        </pre>
      ) : null}
      {s.risk ? (
        <p className={cn(typeScale.caption, "text-muted-foreground")}>
          <span className="font-medium text-foreground">Risk:</span> {s.risk}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {s.change ? <CopyText text={s.change} label="Copy change" /> : null}
        <CopyText text={prompt} label="Copy as task" />
      </div>
    </Card>
  );
}
