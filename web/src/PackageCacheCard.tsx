import { useCallback, useEffect, useState } from "react";
import {
  Badge,
  Button,
  Callout,
  Card,
  cn,
  Field,
  Input,
  typeScale,
} from "@spacecorps/components/ui";

import { api, type PackageCache } from "./api.ts";
import { FormDialog, Loading, text } from "./parts.tsx";

/** Which shared package cache the box's jobs use. */
export function PackageCacheCard() {
  const [cache, setCache] = useState<PackageCache>();
  const [error, setError] = useState("");
  const [editing, setEditing] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setCache(await api.cache());
      setError("");
    } catch (e) {
      setError(text(e));
    }
  }, []);
  useEffect(() => {
    void refresh();
    const timer = setInterval(() => !document.hidden && void refresh(), 20_000);
    return () => clearInterval(timer);
  }, [refresh]);

  return (
    <section aria-labelledby="cache" className="flex flex-col gap-3">
      <h2 id="cache" className={typeScale.section}>
        Package cache
      </h2>
      {error ? <Callout variant="error">{error}</Callout> : null}
      {!cache && !error ? <Loading what="Asking the box…" /> : null}
      {cache ? (
        <Card className="flex flex-col gap-3 p-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 flex-wrap items-center gap-3">
              <span className={cn(typeScale.body, "[overflow-wrap:anywhere]")}>
                {cache.url || "Jobs use no package cache."}
              </span>
              {cache.url ? (
                <Badge variant={cache.answers ? "success" : "warning"}>
                  {cache.answers ? "Answers" : "Does not answer"}
                </Badge>
              ) : null}
            </div>
            <Button size="sm" variant="outline" onClick={() => setEditing(true)}>
              Change address
            </Button>
          </div>
          <p className={cn(typeScale.caption, "text-muted-foreground")}>
            Jobs get crates and npm packages from it instead of downloading them again. Lock files
            stay the same, and jobs use the public registries while it does not answer. To run one,
            on this box or another computer with Docker:{" "}
            <code className="font-mono text-foreground">
              open-runner cache start --dir &lt;folder&gt; --size 50G
            </code>
          </p>
        </Card>
      ) : null}
      {editing && cache ? (
        <FormDialog
          title="Package cache"
          description="The address of a cache that the box and its workers can reach. Leave it empty to use none."
          button="Save"
          close={() => setEditing(false)}
          submit={async (form) => {
            setCache(await api.setCache(String(form.get("url"))));
          }}
        >
          <Field label="Address" name="url" hint="For example http://192.168.1.10:7879">
            <Input defaultValue={cache.url} verbatim />
          </Field>
        </FormDialog>
      ) : null}
    </section>
  );
}
