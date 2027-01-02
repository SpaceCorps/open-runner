import { useState } from "react";
import {
  Button,
  Field,
  Input,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@spacecorps/components/ui";

import { FormDialog } from "./parts.tsx";
import { assign, ruled, type Kind, type Project } from "./projects.ts";

export type Save = (projects: Project[]) => Promise<void>;

/** What is to be given to a project. */
export interface Target {
  kind: Kind;
  value: string;
  /** The project its jobs are in now, "" for none. */
  now: string;
}

const WHAT: Record<Kind, string> = {
  organizations: "organization",
  repositories: "repository",
  folders: "folder",
};

/** A name that is already taken would put the rule into that project, which is not what "New project" says. */
function fresh(projects: Project[], name: string): string {
  if (!name) throw new Error("The project needs a name.");
  // The names of lines and rows that are not a project.
  if (["total", "other", "no project"].includes(name.toLowerCase()))
    throw new Error(`A project can't be called "${name}".`);
  if (projects.some((p) => p.name.toLowerCase() === name.toLowerCase()))
    throw new Error(`There is already a project "${name}".`);
  return name;
}

/** A button that opens the choice of a project for an organization, a repository or a folder. */
export function Assign({ target, pick }: { target: Target; pick: (t: Target) => void }) {
  return (
    <Button
      size="sm"
      variant="outline"
      className="h-6 max-w-full"
      title={`The project of the ${WHAT[target.kind]} ${target.value}`}
      onClick={(e) => {
        e.stopPropagation();
        pick(target);
      }}
    >
      <span className="truncate">{target.now || "Add to project"}</span>
    </Button>
  );
}

export function AssignDialog({
  target,
  projects,
  save,
  close,
}: {
  target: Target;
  projects: Project[];
  save: Save;
  close: () => void;
}) {
  const own = ruled(projects, target.kind, target.value);
  const at = projects.findIndex((p) => p.name === own);
  const [chosen, setChosen] = useState(at >= 0 ? String(at) : projects.length ? "none" : "new");
  const [name, setName] = useState("");
  const [value, setValue] = useState(target.value);
  const what = WHAT[target.kind];
  return (
    <FormDialog
      title={`Project of the ${what}`}
      description={
        target.kind === "folders"
          ? "Jobs sent from this folder or one inside it. Shorten the path to take in more."
          : `${target.value}${target.now && !own ? ` is in ${target.now} by a wider rule.` : ""}`
      }
      button="Save"
      close={close}
      submit={async () => {
        const to =
          chosen === "new"
            ? fresh(projects, name.trim())
            : chosen === "none"
              ? ""
              : projects[Number(chosen)]!.name;
        // A folder's path may have been shortened: the rule that stood for the old one goes.
        const rest =
          value.trim() === target.value
            ? projects
            : assign(projects, target.kind, target.value, "");
        await save(assign(rest, target.kind, value.trim(), to));
      }}
    >
      {target.kind === "folders" ? (
        <Field label="Folder">
          <Input value={value} onChange={(e) => setValue(e.target.value)} verbatim required />
        </Field>
      ) : null}
      <Field label="Project">
        <Select value={chosen} onValueChange={setChosen}>
          <SelectTrigger>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="none">No rule of its own</SelectItem>
            {projects.map((p, i) => (
              <SelectItem key={p.name} value={String(i)}>
                {p.name}
              </SelectItem>
            ))}
            <SelectItem value="new">New project…</SelectItem>
          </SelectContent>
        </Select>
      </Field>
      {chosen === "new" ? (
        <Field label="Name of the new project">
          <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} required />
        </Field>
      ) : null}
    </FormDialog>
  );
}

/** Makes a project, or renames the one given. */
export function NameDialog({
  project,
  projects,
  save,
  close,
  done,
}: {
  project?: string;
  projects: Project[];
  save: Save;
  close: () => void;
  done?: (name: string) => void;
}) {
  return (
    <FormDialog
      title={project ? "Rename the project" : "New project"}
      button="Save"
      close={close}
      submit={async (form) => {
        const name = String(form.get("name")).trim();
        if (name !== project) {
          const others = projects.filter((p) => p.name !== project);
          fresh(others, name);
          await save(
            project
              ? projects.map((p) => (p.name === project ? { ...p, name } : p))
              : [...projects, { name, organizations: [], repositories: [], folders: [] }],
          );
          done?.(name);
        }
      }}
    >
      <Field label="Name" name="name">
        <Input defaultValue={project} maxLength={80} required />
      </Field>
    </FormDialog>
  );
}
