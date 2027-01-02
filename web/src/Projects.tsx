import { useCallback, useEffect, useRef, useState } from "react";
import {
  Badge,
  Button,
  Callout,
  Card,
  cn,
  Input,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  typeScale,
} from "@spacecorps/components/ui";
import { Plus, X } from "lucide-react";

import { api, type Repositories } from "./api.ts";
import { members, membership, ownerOf, owners, search } from "./catalog.ts";
import { Confirm, Loading, text } from "./parts.tsx";
import { NameDialog, type Save } from "./ProjectDialogs.tsx";
import { assign, ruled, type Kind, type Project } from "./projects.ts";

/** What the box last said, shown at once when the page is opened again while it is read anew. */
let last: Repositories | undefined;

/** The most rows of repositories that are added at once: each has a choice of its own. */
const PAGE = 100;

/** The saves, counted as they start and as they end, and the reads: to tell a read that is out of date. */
let saves = 0;
let reads = 0;
let newest = 0;

/** A choice is shut while its change is saved, which loses the keyboard's place. This gives it back afterwards. */
function useRefocus(saving: boolean) {
  const held = useRef("");
  useEffect(() => {
    if (saving || !held.current) return;
    if (document.activeElement === document.body)
      document.querySelector<HTMLElement>(`[aria-label="${CSS.escape(held.current)}"]`)?.focus();
    held.current = "";
  }, [saving]);
  return (label: string) => {
    held.current = label;
  };
}

export function Projects({ tab }: { tab: "projects" | "repositories" }) {
  const [report, setReport] = useState(last);
  const [trouble, setTrouble] = useState("");
  /** Why the last change was not saved. */
  const [refused, setRefused] = useState("");
  const [saving, setSaving] = useState(false);

  const read = useCallback(async () => {
    const at = saves;
    const mine = ++reads;
    try {
      const next = await api.repositories();
      if (mine < newest) return;
      newest = mine;
      // After a save in the meantime, the projects of this answer may be the old ones.
      last = at === saves || !last ? next : { ...next, projects: last.projects };
      setReport(last);
      setTrouble("");
    } catch (e) {
      setTrouble(text(e));
    }
  }, []);
  useEffect(() => void read(), [read]);

  if (!report)
    return (
      <div className="p-4 md:p-6">
        {trouble ? (
          <Callout variant="error" title="Can't read the repositories">
            <p>{trouble}</p>
            <Button size="sm" variant="outline" className="mt-2" onClick={() => void read()}>
              Try again
            </Button>
          </Callout>
        ) : (
          <Loading what="Asking GitHub and the box…" />
        )}
      </div>
    );

  const { projects } = report;
  /** Fails when the server refuses, such as after a change made elsewhere. The projects are then read anew. */
  const save: Save = async (next) => {
    setSaving(true);
    setRefused("");
    saves++;
    try {
      await api.setProjects(projects, next);
      saves++;
      last = { ...(last ?? report), projects: next };
      setReport(last);
    } catch (e) {
      saves++;
      await read();
      throw e;
    } finally {
      setSaving(false);
    }
  };
  /** For a change made without a dialog, which would show why it failed. */
  const change = (next: Project[]) => void save(next).catch((e: unknown) => setRefused(text(e)));

  return (
    <div className="flex flex-col gap-4 p-4 md:p-6">
      {trouble ? (
        <Callout variant="error" title="Can't read the repositories">
          {trouble}
        </Callout>
      ) : null}
      {refused ? (
        // Stays in sight, as the change may have been made far down the list.
        <div className="sticky top-2 z-20 rounded-lg bg-background shadow-md">
          <Callout variant="error" title="Not saved" onDismiss={() => setRefused("")}>
            {refused}
          </Callout>
        </div>
      ) : null}
      {report.errors.length ? (
        <Callout variant="warning" title="The list of repositories may not be whole">
          {report.errors.join("; ")}
        </Callout>
      ) : null}
      <Tabs
        value={tab}
        onValueChange={(next) =>
          (location.hash = next === "projects" ? "#/projects" : "#/projects/repositories")
        }
      >
        <TabsList aria-label="Projects or repositories">
          <TabsTrigger value="projects">Projects</TabsTrigger>
          <TabsTrigger value="repositories">Repositories</TabsTrigger>
        </TabsList>
        <TabsContent value="projects">
          <ProjectList report={report} save={save} change={change} saving={saving} />
        </TabsContent>
        <TabsContent value="repositories">
          <RepositoryList report={report} change={change} saving={saving} />
        </TabsContent>
      </Tabs>
    </div>
  );
}

/** A rule of a project, with the button that takes it out. */
function Chip({ label, remove, saving }: { label: string; remove: () => void; saving: boolean }) {
  return (
    <li className="flex max-w-full items-center gap-1 rounded-md border pl-2">
      <span className="min-w-0 break-all">{label}</span>
      <Button
        size="sm"
        variant="ghost"
        disabled={saving}
        aria-label={`Remove ${label}`}
        onClick={remove}
      >
        <X />
      </Button>
    </li>
  );
}

function ProjectList({
  report,
  save,
  change,
  saving,
}: {
  report: Repositories;
  save: Save;
  change: (next: Project[]) => void;
  saving: boolean;
}) {
  const { projects, repositories } = report;
  /** The project being renamed, or "" for a new one. */
  const [naming, setNaming] = useState<string>();
  const [removing, setRemoving] = useState<string>();
  const keep = useRefocus(saving);
  const known = owners(repositories, projects);
  const muted = cn(typeScale.caption, "text-muted-foreground");

  return (
    <div className="flex flex-col gap-3 pt-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className={muted}>
          A project takes in every repository of its organizations, unless a repository has its own.
        </p>
        <Button size="sm" variant="outline" onClick={() => setNaming("")}>
          <Plus />
          New project
        </Button>
      </div>
      {projects.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">There are no projects yet.</Card>
      ) : null}
      {projects.map((p) => {
        const { byOrganization, explicit } = members(p, repositories, projects);
        const remove = (kind: Kind, value: string) => () =>
          change(assign(projects, kind, value, ""));
        const others = known.filter((o) => ruled(projects, "organizations", o) !== p.name);
        const count = byOrganization.length + explicit.length;
        return (
          <Card key={p.name} className="flex flex-col gap-3 p-4" role="region" aria-label={p.name}>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className={cn(typeScale.title, "min-w-0 break-all")}>{p.name}</h2>
              <div className="flex gap-1">
                <Button size="sm" variant="ghost" onClick={() => setNaming(p.name)}>
                  Rename
                </Button>
                <Button size="sm" variant="destructive" onClick={() => setRemoving(p.name)}>
                  Delete
                </Button>
              </div>
            </div>

            <div className="flex flex-col gap-2">
              <h3 className={typeScale.section}>Organizations</h3>
              {p.organizations.length ? (
                <ul className="flex flex-wrap gap-2">
                  {p.organizations.map((o) => (
                    <Chip key={o} label={o} saving={saving} remove={remove("organizations", o)} />
                  ))}
                </ul>
              ) : null}
              <div className="w-full sm:w-72">
                {/* Always empty, so that it offers the next one. */}
                <Select
                  value=""
                  disabled={saving || !others.length}
                  onValueChange={(o) => {
                    if (!o) return;
                    keep(`Add an organization to ${p.name}`);
                    change(assign(projects, "organizations", o, p.name));
                  }}
                >
                  <SelectTrigger aria-label={`Add an organization to ${p.name}`}>
                    <SelectValue placeholder="Add an organization…" />
                  </SelectTrigger>
                  <SelectContent>
                    {others.map((o) => {
                      const now = ruled(projects, "organizations", o);
                      return (
                        <SelectItem key={o} value={o}>
                          {now ? `${o} (moves from ${now})` : o}
                        </SelectItem>
                      );
                    })}
                  </SelectContent>
                </Select>
              </div>
            </div>

            <h3 className={typeScale.section}>Repositories ({count})</h3>
            {byOrganization.length ? (
              <details open={byOrganization.length <= 12}>
                <summary className={cn(muted, "cursor-pointer")}>
                  {byOrganization.length} from its organizations
                </summary>
                <ul className="mt-2 flex max-h-60 flex-wrap gap-2 overflow-y-auto">
                  {byOrganization.map((r) => (
                    <li key={r} className="max-w-full">
                      <Badge variant="secondary" className="break-all">
                        {r}
                      </Badge>
                    </li>
                  ))}
                </ul>
              </details>
            ) : null}
            {explicit.length ? (
              <div className="flex flex-col gap-2">
                <p className={muted}>{explicit.length} set explicitly</p>
                <ul className="flex flex-wrap gap-2">
                  {explicit.map((r) => (
                    <Chip key={r} label={r} saving={saving} remove={remove("repositories", r)} />
                  ))}
                </ul>
              </div>
            ) : null}
            {!count ? (
              <p className={muted}>
                None yet. Add an organization here, or choose this project for a repository under
                Repositories.
              </p>
            ) : null}

            {p.folders.length ? (
              <div className="flex flex-col gap-2">
                <h3 className={typeScale.section}>Folders</h3>
                <ul className="flex flex-wrap gap-2">
                  {p.folders.map((f) => (
                    <Chip key={f} label={f} saving={saving} remove={remove("folders", f)} />
                  ))}
                </ul>
              </div>
            ) : null}
          </Card>
        );
      })}

      {naming === undefined ? null : (
        <NameDialog
          project={naming || undefined}
          projects={projects}
          save={save}
          close={() => setNaming(undefined)}
        />
      )}
      {removing === undefined ? null : (
        <Confirm
          title={`Delete the project ${removing}?`}
          button="Delete"
          close={() => setRemoving(undefined)}
          action={() => save(projects.filter((p) => p.name !== removing))}
        >
          Its jobs and their costs stay. They only no longer count as this project.
        </Confirm>
      )}
    </div>
  );
}

function RepositoryList({
  report,
  change,
  saving,
}: {
  report: Repositories;
  change: (next: Project[]) => void;
  saving: boolean;
}) {
  const { projects, repositories } = report;
  const [words, setWords] = useState("");
  const [owner, setOwner] = useState("all");
  const [most, setMost] = useState(PAGE);
  const keep = useRefocus(saving);
  const found = search(repositories, words, owner === "all" ? "" : owner);
  const muted = cn(typeScale.caption, "text-muted-foreground");
  const explicitly = repositories.filter((r) => membership(projects, r).explicit).length;

  return (
    <div className="flex flex-col gap-3 pt-2">
      <div className="flex flex-col gap-2 sm:flex-row">
        <Input
          type="search"
          aria-label="Search the repositories"
          placeholder="Search repositories…"
          value={words}
          onChange={(e) => setWords(e.target.value)}
          verbatim
          className="sm:flex-1"
        />
        <div className="sm:w-60">
          <Select value={owner} onValueChange={setOwner}>
            <SelectTrigger aria-label="Organization">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">All organizations</SelectItem>
              {owners(repositories, []).map((o) => (
                <SelectItem key={o} value={o}>
                  {o}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>
      <p className={muted} role="status">
        {found.length === repositories.length
          ? `${repositories.length} repositories`
          : `${found.length} of ${repositories.length} repositories`}
        , {explicitly} set explicitly. A folder rule of a project still goes first for the jobs sent
        from that folder.
      </p>
      {projects.some((p) => p.organizations.length) ? (
        <p className={muted}>
          A repository of an organization that is in a project can be given another project, but
          can't be left without one.
        </p>
      ) : null}
      {found.length === 0 ? (
        <Card className="p-8 text-center text-muted-foreground">
          {repositories.length ? "No repository matches." : "No repositories are known yet."}
        </Card>
      ) : (
        <Card>
          <ul className="divide-y">
            {found.slice(0, most).map((r) => {
              const { explicit, inherited } = membership(projects, r);
              const at = projects.findIndex((p) => p.name === explicit);
              return (
                <li
                  key={r}
                  className="flex flex-col gap-2 p-3 sm:flex-row sm:items-center sm:justify-between"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="min-w-0 break-all">
                      <span className="text-muted-foreground">{ownerOf(r)}/</span>
                      <span className="font-medium">{r.slice(ownerOf(r).length + 1)}</span>
                    </span>
                    {explicit ? <Badge>Explicit</Badge> : null}
                  </div>
                  <div className="w-full shrink-0 sm:w-72">
                    <Select
                      value={at < 0 ? "inherit" : String(at)}
                      disabled={saving}
                      onValueChange={(v) => {
                        // Radix says "" when the items change under it.
                        if (!v) return;
                        const name = v === "inherit" ? "" : projects[Number(v)]!.name;
                        keep(`Project of ${r}`);
                        change(assign(projects, "repositories", r, name));
                      }}
                    >
                      <SelectTrigger
                        aria-label={`Project of ${r}`}
                        className={cn(!explicit && "text-muted-foreground")}
                      >
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="inherit">
                          {inherited ? `${inherited} (from ${ownerOf(r)})` : "No project"}
                        </SelectItem>
                        {projects.map((p, i) => (
                          <SelectItem key={p.name} value={String(i)}>
                            {p.name}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                </li>
              );
            })}
          </ul>
        </Card>
      )}
      {found.length > most ? (
        <Button variant="outline" className="self-center" onClick={() => setMost(most + PAGE)}>
          Show more ({found.length - most} left)
        </Button>
      ) : null}
    </div>
  );
}
