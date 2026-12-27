import { useState } from "react";
import { Button, Callout, Card, cn, Field, Input, typeScale } from "@spacecorps/components/ui";

import { api } from "./api.ts";
import { text } from "./parts.tsx";

export function Login({ done }: { done: () => void }) {
  const [error, setError] = useState("");
  const [working, setWorking] = useState(false);
  const submit = async (form: FormData) => {
    setWorking(true);
    try {
      await api.login(String(form.get("username")), String(form.get("password")));
      done();
    } catch (e) {
      setError(text(e));
      setWorking(false);
    }
  };
  return (
    <main className="flex min-h-full items-center justify-center bg-sidebar p-4">
      <Card className="w-full max-w-sm p-6">
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            void submit(new FormData(e.currentTarget));
          }}
        >
          <div className="flex items-center gap-3">
            <img src="/icon.svg" alt="" className="size-8" />
            <h1 className={cn(typeScale.heading)}>Open Runner</h1>
          </div>
          <Field label="Username" name="username">
            <Input autoComplete="username" autoCapitalize="none" autoFocus required />
          </Field>
          <Field label="Password" name="password">
            <Input type="password" autoComplete="current-password" required />
          </Field>
          {error ? <Callout variant="error">{error}</Callout> : null}
          <Button type="submit" disabled={working}>
            Sign in
          </Button>
        </form>
      </Card>
    </main>
  );
}
