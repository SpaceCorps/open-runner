import { useEffect, useState, type FormEvent } from "react";
import {
  Button,
  Callout,
  Card,
  cn,
  Field,
  Input,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  typeScale,
} from "@spacecorps/components/ui";

import { api, type AiSettings } from "./api.ts";
import { Confirm, Loading, text } from "./parts.tsx";

export function Settings() {
  const [ai, setAi] = useState<AiSettings>();
  const [model, setModel] = useState("");
  /** Only what is being typed: a saved key is never put here. */
  const [key, setKey] = useState("");
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const [saving, setSaving] = useState(false);
  const [removing, setRemoving] = useState(false);

  const take = (next: AiSettings) => {
    setAi(next);
    setModel(next.model || next.models[0] || "");
  };
  useEffect(() => {
    api.ai().then(take, (e: unknown) => setError(text(e)));
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError("");
    setDone("");
    try {
      take(await api.setAi({ key: key.trim() || undefined, model }));
      setKey("");
      setDone("Saved.");
    } catch (failed) {
      setError(text(failed));
    } finally {
      setSaving(false);
    }
  };

  // A model saved earlier stays a choice, also when the list has moved on.
  const models = ai ? [...new Set([...ai.models, ai.model].filter(Boolean))] : [];

  return (
    <div className="flex flex-col gap-6 p-4 md:p-6">
      <section aria-labelledby="ai" className="flex max-w-2xl flex-col gap-3">
        <div>
          <h2 id="ai" className={typeScale.section}>
            AI connection
          </h2>
          <p className={cn(typeScale.body, "text-muted-foreground")}>
            With an Anthropic API key, Analytics can have a model look at a slow GitHub Actions job
            and suggest changes. The job's log and workflow file are then sent to Anthropic, and the
            calls are billed to your key.
          </p>
        </div>
        {error ? <Callout variant="error">{error}</Callout> : null}
        {done ? (
          <Callout variant="success" onDismiss={() => setDone("")}>
            {done}
          </Callout>
        ) : null}
        {!ai && !error ? <Loading what="Asking the box…" /> : null}
        {ai ? (
          <Card className="p-4">
            <form className="flex flex-col gap-4" onSubmit={(e) => void save(e)}>
              <p className={typeScale.body}>
                {ai.configured ? `A key ending in ${ai.key_hint} is saved.` : "No key is saved."}
              </p>
              <Field
                label="API key"
                hint={ai.configured ? "Leave it empty to keep the saved key." : undefined}
              >
                <Input
                  type="password"
                  name="anthropic-key"
                  autoComplete="new-password"
                  required={!ai.configured}
                  value={key}
                  onChange={(e) => setKey(e.target.value)}
                  verbatim
                />
              </Field>
              <Field label="Model">
                <Select value={model} onValueChange={setModel}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {models.map((m) => (
                      <SelectItem key={m} value={m}>
                        {m}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
              {location.protocol === "https:" ? null : (
                <Callout variant="warning">
                  This page is served over plain HTTP, so the key crosses your local network
                  unencrypted when you save it.
                </Callout>
              )}
              <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={saving}>
                  {saving ? "Saving…" : "Save"}
                </Button>
                {ai.configured ? (
                  <Button type="button" variant="destructive" onClick={() => setRemoving(true)}>
                    Remove key
                  </Button>
                ) : null}
              </div>
            </form>
          </Card>
        ) : null}
      </section>
      {removing && ai ? (
        <Confirm
          title="Remove the API key?"
          button="Remove it"
          close={() => setRemoving(false)}
          action={async () => {
            take(await api.setAi({ model: ai.model || model, remove: true }));
            setKey("");
            setDone("The key is removed.");
          }}
        >
          Analytics can no longer ask the model until another key is saved. What it has already
          written stays.
        </Confirm>
      ) : null}
    </div>
  );
}
