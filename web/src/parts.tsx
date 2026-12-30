import { useState, type ReactNode } from "react";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  Badge,
  Button,
  Callout,
  Card,
  cn,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Progress,
  typeScale,
} from "@spacecorps/components/ui";
import { LoaderCircle } from "lucide-react";

import { DIED, stateName } from "./format.ts";

export const text = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function State({ state, why, exit }: { state: string; why?: string; exit?: number | null }) {
  const variant =
    state === "done"
      ? "success"
      : state === "running"
        ? "info"
        : ["queued", "starting", "deleting"].includes(state)
          ? "secondary"
          : state === "cancelled" || DIED.includes(state)
            ? "warning"
            : "destructive";
  return (
    <Badge variant={variant}>
      {stateName(state, why)}
      {state === "failed" && exit ? ` (exit code ${exit})` : null}
    </Badge>
  );
}

/** Shown while the box is asked, so that a page that waits doesn't look empty. */
export function Loading({ what }: { what: string }) {
  return (
    <div role="status" className="flex items-center justify-center gap-2 p-8 text-muted-foreground">
      <LoaderCircle className="size-5 animate-spin" />
      {what}
    </div>
  );
}

/** A job's repository or folder. Pointing at it shows the whole of it. */
export function Place({ label, detail }: { label: string; detail: string }) {
  return (
    <span title={detail} className="block max-w-48 truncate">
      {label}
    </span>
  );
}

/** Who created a job. */
export function Source({ name }: { name: string }) {
  return name ? <Badge variant="outline">{name}</Badge> : <>—</>;
}

export function Meter(props: { name: string; value: string; part?: number; action?: ReactNode }) {
  return (
    <Card className="flex flex-col gap-2 p-4">
      <div className="flex min-h-7 items-center justify-between gap-2">
        <span className={cn(typeScale.caption, "text-muted-foreground")}>{props.name}</span>
        {props.action}
      </div>
      <span className={typeScale.title}>{props.value}</span>
      {props.part === undefined ? null : (
        <Progress aria-label={props.name} value={Math.min(100, Math.max(0, props.part * 100))} />
      )}
    </Card>
  );
}

/** A dialog with a form. `submit` does the work; the dialog closes when it is done, and shows the error if it fails. */
export function FormDialog(props: {
  title: string;
  description?: ReactNode;
  button: string;
  /** Shown on the button while it works. */
  busy?: string;
  submit: (form: FormData) => Promise<void>;
  close: () => void;
  children: ReactNode;
}) {
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const submit = async (form: FormData) => {
    setWorking(true);
    setError("");
    try {
      await props.submit(form);
      props.close();
    } catch (e) {
      setError(text(e));
      setWorking(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && props.close()}>
      <DialogContent {...(props.description ? {} : { "aria-describedby": undefined })}>
        <DialogHeader>
          <DialogTitle>{props.title}</DialogTitle>
          {props.description ? <DialogDescription>{props.description}</DialogDescription> : null}
        </DialogHeader>
        <form
          className="flex min-h-0 flex-1 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            void submit(new FormData(e.currentTarget));
          }}
        >
          <DialogBody className="flex flex-col gap-4">
            {props.children}
            {error ? (
              <Callout variant="error" className="whitespace-pre-wrap">
                {error}
              </Callout>
            ) : null}
          </DialogBody>
          <DialogFooter>
            <Button type="button" variant="outline" disabled={working} onClick={props.close}>
              Cancel
            </Button>
            <Button type="submit" disabled={working}>
              {working ? (props.busy ?? props.button) : props.button}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Asks before something is deleted. */
export function Confirm(props: {
  title: string;
  children: ReactNode;
  button: string;
  action: () => Promise<void>;
  close: () => void;
}) {
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const act = async () => {
    setWorking(true);
    setError("");
    try {
      await props.action();
      props.close();
    } catch (e) {
      setError(text(e));
      setWorking(false);
    }
  };
  return (
    <AlertDialog open onOpenChange={(open) => !open && !working && props.close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{props.title}</AlertDialogTitle>
          <AlertDialogDescription>{props.children}</AlertDialogDescription>
        </AlertDialogHeader>
        {error ? <Callout variant="error">{error}</Callout> : null}
        <AlertDialogFooter>
          <AlertDialogCancel disabled={working}>Keep</AlertDialogCancel>
          <Button variant="destructive" disabled={working} onClick={() => void act()}>
            {props.button}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
