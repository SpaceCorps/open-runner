import { useCallback, useEffect, useState } from "react";
import { useTheme } from "@spacecorps/components/theme";
import { AppShell, Button, Callout, IconButton } from "@spacecorps/components/ui";
import {
  CircleDollarSign,
  FolderGit2,
  ListVideo,
  LogOut,
  Moon,
  Plus,
  Sun,
  Workflow,
} from "lucide-react";

import { Actions } from "./Actions.tsx";
import { Costs } from "./Costs.tsx";
import { api, SignedOut, type Overview } from "./api.ts";
import { isActive } from "./format.ts";
import { allJobs } from "./rows.ts";
import { JobPage } from "./JobPage.tsx";
import { Jobs } from "./Jobs.tsx";
import { Login } from "./Login.tsx";
import { NewJob } from "./NewJob.tsx";
import { text } from "./parts.tsx";
import { Repos } from "./Repos.tsx";

function useHash(): string {
  const [hash, setHash] = useState(location.hash);
  useEffect(() => {
    const changed = () => setHash(location.hash);
    addEventListener("hashchange", changed);
    return () => removeEventListener("hashchange", changed);
  }, []);
  return hash;
}

export function App() {
  const hash = useHash();
  const { resolvedTheme, setTheme } = useTheme();
  const [signedIn, setSignedIn] = useState<boolean>();
  const [overview, setOverview] = useState<Overview>();
  const [trouble, setTrouble] = useState("");
  /** The repository to start a job on, "" for none chosen yet. */
  const [starting, setStarting] = useState<string>();

  const refresh = useCallback(async () => {
    try {
      const o = await api.overview();
      o.jobs.reverse();
      setOverview(o);
      setTrouble("");
      setSignedIn(true);
    } catch (e) {
      if (e instanceof SignedOut) setSignedIn(false);
      else {
        setTrouble(text(e));
        setSignedIn((s) => s ?? true);
      }
    }
  }, []);

  // The next look starts two seconds after the last one was answered, so that a slow box isn't asked twice at once.
  useEffect(() => {
    if (signedIn === false) return;
    let timer = 0;
    let over = false;
    const look = async () => {
      if (!document.hidden) await refresh();
      if (!over) timer = window.setTimeout(() => void look(), 2000);
    };
    void look();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [signedIn, refresh]);

  if (signedIn === undefined) return null;
  if (!signedIn) return <Login done={() => setSignedIn(true)} />;

  const id = /^#\/jobs\/([\w-]+)$/.exec(hash)?.[1];
  const page =
    hash === "#/repos"
      ? "repos"
      : hash === "#/actions"
        ? "actions"
        : hash === "#/costs"
          ? "costs"
          : "jobs";
  const active = overview && allJobs(overview).filter((j) => isActive(j.state)).length;
  const signOut = async () => {
    await api.logout().catch(() => undefined);
    setOverview(undefined);
    setSignedIn(false);
  };

  return (
    <>
      <AppShell
        skipLink
        brandIcon={<img src="/icon.svg" alt="" className="size-6" />}
        brandName="Open Runner"
        nav={[
          {
            items: [
              {
                id: "jobs",
                label: "Jobs",
                icon: <ListVideo />,
                href: "#/",
                active: page === "jobs",
                badge: active || undefined,
              },
              {
                id: "actions",
                label: "GitHub Actions",
                icon: <Workflow />,
                href: "#/actions",
                active: page === "actions",
              },
              {
                id: "repos",
                label: "Repositories",
                icon: <FolderGit2 />,
                href: "#/repos",
                active: page === "repos",
              },
              {
                id: "costs",
                label: "Costs",
                icon: <CircleDollarSign />,
                href: "#/costs",
                active: page === "costs",
              },
            ],
          },
        ]}
        footer={({ collapsed }) => {
          // The icon rail only fits one button across, each as big as a navigation button.
          const button = collapsed
            ? { className: "size-9!", tooltipSide: "right" as const }
            : undefined;
          return (
            <div
              className={collapsed ? "flex flex-col items-center gap-1" : "flex items-center gap-1"}
            >
              <IconButton
                {...button}
                label={resolvedTheme === "dark" ? "Use light colours" : "Use dark colours"}
                onClick={() => setTheme(resolvedTheme === "dark" ? "light" : "dark")}
              >
                {resolvedTheme === "dark" ? <Sun /> : <Moon />}
              </IconButton>
              <IconButton {...button} label="Sign out" onClick={() => void signOut()}>
                <LogOut />
              </IconButton>
            </div>
          );
        }}
        title={
          page === "repos"
            ? "Repositories"
            : page === "actions"
              ? "GitHub Actions"
              : page === "costs"
                ? "Costs"
                : (overview?.host ?? "Jobs")
        }
        headerActions={
          <Button size="sm" onClick={() => setStarting("")}>
            <Plus />
            New job
          </Button>
        }
        banner={
          trouble ? (
            <Callout variant="error" title="Can't reach the box" className="m-4 mb-0">
              {trouble}
            </Callout>
          ) : null
        }
      >
        {page === "actions" ? (
          <Actions />
        ) : page === "costs" ? (
          <Costs />
        ) : !overview ? null : id ? (
          <JobPage key={id} id={id} overview={overview} refresh={refresh} />
        ) : page === "repos" ? (
          <Repos box={overview.box} startJob={setStarting} />
        ) : (
          <Jobs overview={overview} refresh={refresh} />
        )}
      </AppShell>
      {starting === undefined ? null : (
        <NewJob
          repo={starting}
          close={() => setStarting(undefined)}
          started={async (job) => {
            await refresh();
            location.hash = `#/jobs/${job}`;
          }}
        />
      )}
    </>
  );
}
