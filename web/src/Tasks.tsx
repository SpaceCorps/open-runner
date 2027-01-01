import { Button, cn, typeScale } from "@spacecorps/components/ui";

import type { Overview } from "./api.ts";

/** RustTaskManager's own interface for one machine of the box. It is a page of its own in a frame, as it is compiled to
 * WebAssembly and draws itself; see web/public/taskmanager. */
export function TaskManager({ overview, machine }: { overview: Overview; machine: string }) {
  const workers = overview.box.workers;
  const label = (name: string) => (name === "local" ? `${overview.box.name} (the box)` : name);

  return (
    <div className="flex h-full min-h-[36rem] flex-col gap-3 p-4 md:p-6">
      <nav aria-label="Machine" className="flex flex-wrap items-center gap-2">
        <span className={cn(typeScale.caption, "text-muted-foreground")}>Machine</span>
        {(workers.length ? workers.map((w) => w.name) : ["local"]).map((name) => (
          <Button key={name} asChild size="sm" variant={name === machine ? "default" : "outline"}>
            <a href={`#/tasks/${name}`} aria-current={name === machine ? "page" : undefined}>
              {label(name)}
              {workers.find((w) => w.name === name)?.online === false ? " (offline)" : null}
            </a>
          </Button>
        ))}
      </nav>
      <div className="min-h-0 flex-1 overflow-hidden rounded-lg border">
        {/* Another machine starts with its own readings and history. */}
        <iframe
          key={machine}
          title={`Task manager of ${label(machine)}`}
          src={`/taskmanager/index.html?machine=${encodeURIComponent(machine)}`}
          // As wide as there is room for: the app lays itself out for a narrow frame.
          className="block h-full w-full border-0"
        />
      </div>
    </div>
  );
}
