import { useCallback, useEffect, useState } from "react";
import {
  Button,
  Callout,
  Card,
  cn,
  Field,
  Input,
  StackedProgress,
  typeScale,
} from "@spacecorps/components/ui";
import { FolderGit2, Play, Plus } from "lucide-react";

import { api, type Box, type DockerUse, type Repo } from "./api.ts";
import { gb } from "./format.ts";
import { PackageCacheCard } from "./PackageCacheCard.tsx";
import { Confirm, FormDialog, Loading, text } from "./parts.tsx";

type Open = { what: "add" | "docker" } | { what: "limit" | "clean" | "remove"; repo: Repo };

/** What the box last said, shown at once when the page is opened again while it is measured anew. */
let last: Awaited<ReturnType<typeof api.repos>> | undefined;

export function Repos({ box, startJob }: { box: Box; startJob: (repo: string) => void }) {
  const [repos, setRepos] = useState<Repo[] | undefined>(last?.repos);
  const [docker, setDocker] = useState<DockerUse[]>(last?.docker ?? []);
  const [error, setError] = useState("");
  /** What the last clean-up said. */
  const [done, setDone] = useState("");
  const [open, setOpen] = useState<Open>();
  const close = () => setOpen(undefined);

  const refresh = useCallback(async () => {
    try {
      const found = await api.repos();
      last = found;
      setRepos(found.repos);
      setDocker(found.docker);
      setError("");
    } catch (e) {
      setError(text(e));
    }
  }, []);
  // Measuring takes the box a moment, so this is asked less often than the jobs are.
  useEffect(() => {
    void refresh();
    const timer = setInterval(() => !document.hidden && void refresh(), 20_000);
    return () => clearInterval(timer);
  }, [refresh]);

  const act = async (work: Promise<{ message: string }>) => {
    setDone((await work).message);
    await refresh();
  };
  const given = repos?.reduce((sum, r) => sum + r.limit_mb, 0) ?? 0;

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      <section aria-labelledby="repos" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 id="repos" className={typeScale.section}>
              Disk per repository
            </h2>
            <p className={cn(typeScale.body, "text-muted-foreground")}>
              Old jobs and caches are deleted before a repository reaches its limit.
            </p>
          </div>
          <Button size="sm" variant="outline" onClick={() => setOpen({ what: "add" })}>
            <Plus />
            Add repository
          </Button>
        </div>
        {error ? <Callout variant="error">{error}</Callout> : null}
        {!repos && !error ? <Loading what="Measuring the repositories…" /> : null}
        {done ? (
          <Callout variant="success" onDismiss={() => setDone("")}>
            {done}
          </Callout>
        ) : null}
        {given > box.disk_mb ? (
          <Callout variant="warning">
            {`The limits add up to ${gb(given)}, more than the ${gb(box.disk_mb)} the disk has.`}
          </Callout>
        ) : null}
        {repos?.length === 0 ? (
          <Card className="p-8 text-center text-muted-foreground">
            No repositories yet. Add one and choose how much disk it may use.
          </Card>
        ) : null}
        {repos?.map((r) => (
          <Card key={r.name} className="flex flex-col gap-3 p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 items-center gap-3">
                <FolderGit2 className="size-5 shrink-0 text-muted-foreground" />
                <div className="min-w-0">
                  <h3 className={typeScale.title}>{r.name}</h3>
                  <p className={cn(typeScale.caption, "truncate text-muted-foreground")}>
                    {r.url || "Folders that were sent"}
                  </p>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-1">
                {r.url ? (
                  <Button size="sm" variant="outline" onClick={() => startJob(r.name)}>
                    <Play />
                    Run
                  </Button>
                ) : null}
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => setOpen({ what: "limit", repo: r })}
                >
                  Change limit
                </Button>
                <Button
                  size="sm"
                  variant="destructive"
                  onClick={() => setOpen({ what: "clean", repo: r })}
                >
                  Clean up
                </Button>
                <Button
                  size="sm"
                  variant="destructive"
                  onClick={() => setOpen({ what: "remove", repo: r })}
                >
                  Remove
                </Button>
              </div>
            </div>
            <StackedProgress
              aria-label={`Disk used by ${r.name}`}
              total={Math.max(r.limit_mb, r.used_mb)}
              segments={[
                { label: "Caches", value: r.cache_mb, color: "info" },
                { label: "Jobs and code", value: r.used_mb - r.cache_mb, color: "primary" },
                {
                  label: "Free",
                  value: Math.max(0, r.limit_mb - r.used_mb),
                  className: "bg-transparent",
                },
              ]}
            />
            <p className={cn(typeScale.caption, "text-muted-foreground")}>
              <span className="font-medium text-foreground">
                {gb(r.used_mb)} of {gb(r.limit_mb)}
              </span>
              {`, of which ${gb(r.cache_mb)} caches. ${r.jobs} ${r.jobs === 1 ? "job" : "jobs"} kept.`}
            </p>
          </Card>
        ))}
      </section>

      <PackageCacheCard />

      {docker.length ? (
        <section aria-labelledby="docker" className="flex flex-col gap-3">
          <h2 id="docker" className={typeScale.section}>
            Docker
          </h2>
          <Card className="flex flex-wrap items-center justify-between gap-4 p-4">
            <dl className="flex flex-wrap gap-x-10 gap-y-3">
              {docker.map((d) => (
                <div key={d.kind}>
                  <dt className={cn(typeScale.caption, "text-muted-foreground")}>{d.kind}</dt>
                  <dd className={typeScale.body}>{`${d.size}, not in use: ${d.unused}`}</dd>
                </div>
              ))}
            </dl>
            <Button size="sm" variant="destructive" onClick={() => setOpen({ what: "docker" })}>
              Delete old ones
            </Button>
          </Card>
        </section>
      ) : null}

      {open?.what === "add" ? (
        <FormDialog
          title="Add a repository"
          description="The box keeps a copy of it and gets the newest commits for each job."
          button="Add"
          busy="Cloning"
          close={close}
          submit={async (form) => {
            const field = (name: string) => String(form.get(name));
            await api.addRepo(field("url"), field("name"), field("disk"));
            await refresh();
          }}
        >
          <Field
            label="Address"
            name="url"
            hint="For a private repository, the box needs its own access, such as a deploy key."
          >
            <Input required placeholder="https://github.com/owner/name" verbatim />
          </Field>
          <Field label="Name" name="name">
            <Input placeholder="the last part of the address" verbatim />
          </Field>
          <Field
            label="Most disk it may use"
            name="disk"
            hint={`With caches, jobs and all else builds leave behind. ${gb(box.disk_free_mb)} is free now.`}
          >
            <Input required defaultValue="100G" verbatim />
          </Field>
        </FormDialog>
      ) : null}
      {open?.what === "limit" ? (
        <FormDialog
          title={`Disk for ${open.repo.name}`}
          description="A lower limit takes effect at the next job."
          button="Save"
          close={close}
          submit={async (form) => {
            await api.setLimit(open.repo.name, String(form.get("disk")));
            await refresh();
          }}
        >
          <Field
            label="Most disk it may use"
            name="disk"
            hint={`It uses ${gb(open.repo.used_mb)} now.`}
          >
            <Input
              required
              defaultValue={
                open.repo.limit_mb % 1024
                  ? `${open.repo.limit_mb}M`
                  : `${open.repo.limit_mb / 1024}G`
              }
              verbatim
            />
          </Field>
        </FormDialog>
      ) : null}
      {open?.what === "clean" ? (
        <Confirm
          title={`Clean up ${open.repo.name}?`}
          button="Delete them"
          close={close}
          action={() => act(api.cleanRepo(open.repo.name))}
        >
          Its caches and ended jobs go, with their logs and results. The next build starts from
          nothing, so it takes longer.
        </Confirm>
      ) : null}
      {open?.what === "remove" ? (
        <Confirm
          title={`Remove ${open.repo.name} from the box?`}
          button="Remove it"
          close={close}
          action={() => act(api.removeRepo(open.repo.name))}
        >
          Its caches, jobs, logs and results go as well. The repository itself, where the box got it
          from, is not touched.
        </Confirm>
      ) : null}
      {open?.what === "docker" ? (
        <Confirm
          title="Delete old Docker images?"
          button="Delete them"
          close={close}
          action={() => act(api.cleanDocker())}
        >
          Images that no container uses and build cache go when they are older than a week, whoever
          made them. Docker gets an image again when a job needs it.
        </Confirm>
      ) : null}
    </div>
  );
}
