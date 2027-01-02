import { useCallback, useEffect, useState } from "react";
import { useTheme } from "@spacecorps/components/theme";
import { AppShell, Button, Callout, IconButton } from "@spacecorps/components/ui";
import {
  Activity,
  ChartLine,
  CircleDollarSign,
  FolderGit2,
  FolderKanban,
  ListVideo,
  LogOut,
  Moon,
  Plus,
  Settings as SettingsIcon,
  Sun,
} from "lucide-react";

import { Analytics } from "./Analytics.tsx";
import { Costs } from "./Costs.tsx";
import { api, SignedOut, type ActionsReport, type Overview } from "./api.ts";
import { isActive } from "./format.ts";
import { allJobs } from "./rows.ts";
import { JobPage } from "./JobPage.tsx";
import { Jobs } from "./Jobs.tsx";
import { Login } from "./Login.tsx";
import { NewJob } from "./NewJob.tsx";
import { Loading, text } from "./parts.tsx";
import { Projects } from "./Projects.tsx";
import { Repos } from "./Repos.tsx";
import { Settings } from "./Settings.tsx";
import { TaskManager } from "./Tasks.tsx";
import { useCleaning } from "./useCleaning.ts";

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
  const [github, setGithub] = useState<ActionsReport>();
  const [githubTrouble, setGithubTrouble] = useState("");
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

  const cleaning = useCleaning(refresh);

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

  // Apart from the rest, as GitHub can take a while. The server asks it at most once a minute.
  useEffect(() => {
    if (!signedIn) return;
    let timer = 0;
    let over = false;
    const look = async () => {
      if (!document.hidden) {
        try {
          const found = await api.actions();
          if (!over) {
            setGithub(found);
            setGithubTrouble(found.errors.join("; "));
          }
        } catch (e) {
          if (!over && !(e instanceof SignedOut)) setGithubTrouble(text(e));
        }
      }
      if (!over) timer = window.setTimeout(() => void look(), 10_000);
    };
    void look();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [signedIn]);

  if (signedIn === undefined) return null;
  if (!signedIn) return <Login done={() => setSignedIn(true)} />;

  const id = /^#\/jobs\/([\w-]+)$/.exec(hash)?.[1];
  const machine = /^#\/tasks(?:\/([a-z0-9-]+))?$/.exec(hash);
  const projectsTab = /^#\/projects(\/repositories)?$/.exec(hash);
  const page = machine
    ? "tasks"
    : projectsTab
      ? "projects"
      : hash === "#/repos"
        ? "repos"
        : hash === "#/costs"
          ? "costs"
          : hash === "#/analytics"
            ? "analytics"
            : hash === "#/settings"
              ? "settings"
              : "jobs";
  const rows = overview && allJobs(overview, github?.jobs);
  const active = rows?.filter((j) => isActive(j.state)).length;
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
                id: "repos",
                label: "Repositories",
                icon: <FolderGit2 />,
                href: "#/repos",
                active: page === "repos",
              },
              {
                id: "projects",
                label: "Projects",
                icon: <FolderKanban />,
                href: "#/projects",
                active: page === "projects",
              },
              {
                id: "costs",
                label: "Costs",
                icon: <CircleDollarSign />,
                href: "#/costs",
                active: page === "costs",
              },
              {
                id: "analytics",
                label: "Analytics",
                icon: <ChartLine />,
                href: "#/analytics",
                active: page === "analytics",
              },
              {
                id: "tasks",
                label: "Task Manager",
                icon: <Activity />,
                href: "#/tasks",
                active: page === "tasks",
              },
              {
                id: "settings",
                label: "Settings",
                icon: <SettingsIcon />,
                href: "#/settings",
                active: page === "settings",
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
            : page === "tasks"
              ? "Task Manager"
              : page === "costs"
                ? "Costs"
                : page === "projects"
                  ? "Projects"
                  : page === "analytics"
                    ? "Analytics"
                    : page === "settings"
                      ? "Settings"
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
        {page === "costs" ? (
          <Costs />
        ) : page === "analytics" ? (
          <Analytics />
        ) : page === "settings" ? (
          <Settings />
        ) : projectsTab ? (
          <Projects tab={projectsTab[1] ? "repositories" : "projects"} />
        ) : !overview || !rows ? (
          <Loading what="Asking the box…" />
        ) : machine ? (
          <TaskManager overview={overview} machine={machine[1] ?? "local"} />
        ) : id ? (
          <JobPage key={id} id={id} overview={overview} refresh={refresh} />
        ) : page === "repos" ? (
          <Repos box={overview.box} startJob={setStarting} />
        ) : (
          <Jobs
            overview={overview}
            rows={rows}
            trouble={githubTrouble}
            refresh={refresh}
            cleaning={cleaning}
          />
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
