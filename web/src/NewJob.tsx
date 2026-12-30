import { useEffect, useRef, useState } from "react";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
  Button,
  Field,
  Input,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Textarea,
} from "@spacecorps/components/ui";
import { ChevronDown } from "lucide-react";

import { api, type JobOptions, type Repo } from "./api.ts";
import { lines } from "./format.ts";
import { FormDialog } from "./parts.tsx";

/** Folders that are made on the box anyway. The server applies .gitignore before the box gets the files. */
const SKIPPED = [".git", "node_modules", "target", "open-runner-out"];
const FOLDER = " folder";
const NOTHING = " nothing";

function picked(files: FileList | null | undefined) {
  return [...(files ?? [])]
    .map((file) => ({ file, path: file.webkitRelativePath.split("/").slice(1).join("/") }))
    .filter(({ path }) => !path.split("/").some((p) => SKIPPED.includes(p)));
}

export function NewJob(props: {
  repo: string;
  close: () => void;
  started: (id: string) => Promise<void>;
}) {
  const [repos, setRepos] = useState<Repo[]>([]);
  const [source, setSource] = useState(props.repo || FOLDER);
  const [count, setCount] = useState(0);
  const [progress, setProgress] = useState("Starting");
  const folder = useRef<HTMLInputElement>(null);

  useEffect(() => {
    api.repos().then(
      (r) => setRepos(r.repos.filter((x) => x.url)),
      () => undefined,
    );
  }, []);

  const send = async (): Promise<{ upload: string; project: string }> => {
    const files = folder.current?.files;
    const todo = picked(files);
    if (!todo.length) throw new Error("Pick a folder with files in it.");
    const upload = await api.newUpload();
    let left = todo.length;
    const worker = async () => {
      for (let next = todo.shift(); next; next = todo.shift()) {
        await api.upload(upload, next.path, next.file);
        setProgress(`Sending, ${--left} left`);
      }
    };
    await Promise.all([worker(), worker(), worker(), worker()]);
    setProgress("Starting");
    return { upload, project: files?.[0]?.webkitRelativePath.split("/")[0] ?? "web" };
  };

  const submit = async (form: FormData) => {
    const field = (name: string) => String(form.get(name) ?? "").trim();
    const options: JobOptions = {
      command: [field("command")],
      out: lines(field("out")),
      cache: lines(field("cache")),
      env: lines(field("env")),
    };
    for (const name of ["image", "mem", "disk", "timeout", "os", "arch", "worker"] as const) {
      if (field(name)) options[name] = field(name);
    }
    if (field("priority")) options.priority = field("priority");
    if (field("cpu")) options.cpu = Number(field("cpu"));
    const work =
      source === FOLDER
        ? await send()
        : source === NOTHING
          ? { project: "web" }
          : { repo: source, ref: field("ref") };
    await props.started((await api.startJob({ ...work, options })).id);
  };

  const names = [...new Set([...repos.map((r) => r.name), ...(props.repo ? [props.repo] : [])])];
  const settings = "What you leave empty comes from the project's open-runner.toml.";
  return (
    <FormDialog
      title="New job"
      button="Start job"
      busy={progress}
      close={props.close}
      submit={submit}
    >
      <Field label="Run it on">
        <Select value={source} onValueChange={setSource}>
          <SelectTrigger>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {names.map((name) => (
              <SelectItem key={name} value={name}>
                {name}
              </SelectItem>
            ))}
            <SelectItem value={FOLDER}>A folder from this computer</SelectItem>
            <SelectItem value={NOTHING}>An empty folder</SelectItem>
          </SelectContent>
        </Select>
      </Field>
      {source === FOLDER ? (
        <Field
          label="Folder"
          hint={
            count
              ? `${count} ${count === 1 ? "file" : "files"} will be sent, without folders named ${SKIPPED.join(", ")}.`
              : undefined
          }
        >
          <Input
            ref={folder}
            type="file"
            {...{ webkitdirectory: "" }}
            onChange={(e) => setCount(picked(e.target.files).length)}
          />
        </Field>
      ) : source === NOTHING ? null : (
        <Field label="Branch, tag or commit" name="ref">
          <Input placeholder="the main branch" verbatim />
        </Field>
      )}
      <Field label="Command" name="command">
        <Textarea
          required
          rows={2}
          className="font-mono"
          placeholder="cargo test --workspace"
          spellCheck={false}
        />
      </Field>
      <Collapsible>
        <CollapsibleTrigger asChild>
          <Button type="button" variant="ghost" size="sm" className="-ml-2">
            <ChevronDown />
            Worker, image, limits and results
          </Button>
        </CollapsibleTrigger>
        {/* Kept in the form while closed, so that what was typed is not lost. */}
        <CollapsibleContent forceMount className="data-[state=closed]:hidden">
          <div className="grid grid-cols-1 gap-4 pt-3 sm:grid-cols-2">
            <p className="text-sm text-muted-foreground sm:col-span-2">{settings}</p>
            <Field label="Host OS" name="os" hint="Linux distribution or any">
              <Input placeholder="ubuntu" verbatim />
            </Field>
            <Field label="Architecture" name="arch" hint="Host architecture or any">
              <Input placeholder="x86_64" verbatim />
            </Field>
            <Field
              label="Worker"
              name="worker"
              hint="Leave blank for automatic placement unless the project specifies a worker."
              className="sm:col-span-2"
            >
              <Input placeholder="any" verbatim />
            </Field>
            <Field label="Image" name="image">
              <Input placeholder="rust:1.98" verbatim />
            </Field>
            <Field label="CPU threads" name="cpu">
              <Input type="number" min="0.1" step="any" placeholder="4" />
            </Field>
            <Field label="Memory" name="mem">
              <Input placeholder="8G" verbatim />
            </Field>
            <Field label="Disk for this job" name="disk">
              <Input placeholder="40G" verbatim />
            </Field>
            <Field label="Time limit" name="timeout">
              <Input placeholder="4h" verbatim />
            </Field>
            <Field label="Priority" name="priority">
              <Select>
                <SelectTrigger>
                  <SelectValue placeholder="normal" />
                </SelectTrigger>
                <SelectContent>
                  {["low", "normal", "high"].map((p) => (
                    <SelectItem key={p} value={p}>
                      {p}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Field label="Results to keep" name="out" hint="Files or folders, one on each line.">
              <Textarea rows={2} className="font-mono" placeholder="dist" spellCheck={false} />
            </Field>
            <Field
              label="Folders to cache"
              name="cache"
              hint="Kept between jobs of the same project."
            >
              <Textarea rows={2} className="font-mono" placeholder="target" spellCheck={false} />
            </Field>
            <Field
              label="Variables"
              name="env"
              hint="KEY=VALUE, one on each line. Deleted when the job ends."
              className="sm:col-span-2"
            >
              <Textarea rows={2} className="font-mono" spellCheck={false} />
            </Field>
          </div>
        </CollapsibleContent>
      </Collapsible>
    </FormDialog>
  );
}
