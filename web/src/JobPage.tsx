import { useEffect, useRef, useState } from "react";
import { Button, Callout, Card, cn, typeScale } from "@spacecorps/components/ui";
import { Terminal, type TerminalHandle } from "@spacecorps/components/workbench";
import { ArrowLeft, Download, Square } from "lucide-react";

import { api, type Overview, type ResultFile } from "./api.ts";
import { bytes, forTerminal, gb, isActive, span, took } from "./format.ts";
import { State, text } from "./parts.tsx";

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

export function JobPage(props: { id: string; overview: Overview; refresh: () => Promise<void> }) {
  const { id, overview, refresh } = props;
  const job = overview.jobs.find((j) => j.id === id);
  const terminal = useRef<TerminalHandle>(null);
  const [empty, setEmpty] = useState(true);
  const [files, setFiles] = useState<ResultFile[]>([]);
  const [error, setError] = useState("");
  const ended = useRef(false);
  ended.current = !job || !isActive(job.state);

  useEffect(() => {
    let over = false;
    const follow = async () => {
      let from = -1;
      while (!over) {
        // Looked at before the log: a job that had ended by then has nothing to add after it.
        const last = ended.current;
        let got = 0;
        try {
          const log = await api.log(id, from);
          if (over) return;
          if (from === -1 && log.start > 0) {
            terminal.current?.write("[earlier lines are left out; open-runner logs shows all]\r\n");
          }
          got = log.bytes.length;
          from = log.start + got;
          if (got) {
            terminal.current?.write(forTerminal(log.bytes));
            setEmpty(false);
          }
        } catch {
          // The page says elsewhere that the box can't be reached. Try again, but not for a job that is gone.
          if (last) return;
        }
        if (last && !got) break;
        if (!got) await wait(1000);
      }
      const found = await api.files(id).catch(() => []);
      if (!over) setFiles(found);
    };
    void follow();
    return () => {
      over = true;
      terminal.current?.clear();
    };
  }, [id]);

  const stop = async () => {
    try {
      await api.cancel(id);
      setError("");
    } catch (e) {
      setError(text(e));
    }
    await refresh();
  };
  const back = (
    <Button asChild size="sm" variant="ghost" className="-ml-2 self-start">
      <a href="#/">
        <ArrowLeft />
        All jobs
      </a>
    </Button>
  );
  if (!job) {
    return (
      <div className="flex flex-col gap-4 p-4 md:p-6">
        {back}
        <p>This job is gone.</p>
      </div>
    );
  }
  const facts: [string, string][] = [
    ...(job.repository ? [["Repository", job.repository] as [string, string]] : []),
    ...(job.folder ? [["Folder", job.folder] as [string, string]] : []),
    ["Project", job.commit ? `${job.project} at ${job.commit.slice(0, 10)}` : job.project],
    ["Took", took(job, overview.box.now)],
    ["Worker", job.worker ?? "Unassigned"],
    ["Requested", `worker ${job.requested_worker}, OS ${job.os}, arch ${job.arch}`],
    ["Image", job.image],
    [
      "Limits",
      `${job.cpu} CPU, ${gb(job.mem_mb)} memory, ${gb(job.disk_mb)} disk, ${span(job.timeout)}`,
    ],
    ["Priority", job.priority],
    ["Id", job.id],
  ];

  const phaseLabels: Record<string, string> = {
    admission_s: "Admission wait (after upload)",
    coordinator_setup_s: "Coordinator setup",
    dispatch_s: "Worker dispatch",
    setup_s: "Runner setup",
    attached_s: "Docker attached (includes startup)",
    container_s: "Container execution (within attached)",
    artifact_copy_s: "Artifact copy (within teardown)",
    teardown_s: "Runner teardown",
    coordinator_return_s: "Coordinator return",
  };
  for (const [key, label] of Object.entries(phaseLabels)) {
    const value = job.phases?.[key];
    if (value !== undefined) facts.push([label, span(value)]);
  }
  return (
    <div className="flex h-full min-h-[32rem] flex-col gap-4 p-4 md:p-6">
      {back}
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col items-start gap-2">
          <h2 className="max-h-24 overflow-y-auto font-mono text-sm font-medium [overflow-wrap:anywhere] whitespace-pre-wrap">
            {job.command}
          </h2>
          <State state={job.state} why={job.why} exit={job.exit} />
        </div>
        {isActive(job.state) ? (
          <Button size="sm" variant="destructive" onClick={() => void stop()}>
            <Square />
            Stop job
          </Button>
        ) : null}
      </div>
      {error ? <Callout variant="error">{error}</Callout> : null}
      <dl className="flex flex-wrap gap-x-8 gap-y-2">
        {facts
          .filter(([, value]) => value)
          .map(([name, value]) => (
            <div key={name}>
              <dt className={cn(typeScale.caption, "text-muted-foreground")}>{name}</dt>
              <dd className={cn(typeScale.body, "tabular-nums [overflow-wrap:anywhere]")}>
                {value}
              </dd>
            </div>
          ))}
      </dl>
      {files.length ? (
        <Card className="flex max-h-48 shrink-0 flex-col gap-1 overflow-y-auto p-3">
          <div className="flex items-center justify-between">
            <h3 className={typeScale.title}>Results</h3>
            <Button asChild size="sm" variant="outline">
              <a href={api.resultsUrl(id)} download>
                <Download />
                Download all
              </a>
            </Button>
          </div>
          <ul>
            {files.map((f) => (
              <li key={f.path} className="flex justify-between gap-4 text-sm">
                <a
                  href={api.fileUrl(id, f.path)}
                  download
                  className="min-w-0 truncate underline underline-offset-4"
                >
                  {f.path}
                </a>
                <span className="shrink-0 text-muted-foreground tabular-nums">
                  {bytes(f.bytes)}
                </span>
              </li>
            ))}
          </ul>
        </Card>
      ) : null}
      <section aria-label="Log" className="relative min-h-64 flex-1 overflow-hidden rounded-box">
        <Terminal ref={terminal} readOnly theme={{ cursor: "#0a0a0a" }} />
        {empty ? (
          <p className="absolute top-3 left-4 font-mono text-sm text-zinc-400">
            {job.state === "queued"
              ? "Waiting for a compatible worker with free capacity."
              : isActive(job.state)
                ? "No output yet."
                : "This job printed nothing."}
          </p>
        ) : null}
      </section>
    </div>
  );
}
