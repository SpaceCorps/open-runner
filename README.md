# Open Runner · Self-hosted build and test runner

[![CI](https://github.com/SpaceCorps/open-runner/actions/workflows/ci.yml/badge.svg)](https://github.com/SpaceCorps/open-runner/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/SpaceCorps/open-runner)](https://github.com/SpaceCorps/open-runner/releases/latest)
[![License MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Run a build on your Linux server without committing or pushing your work. Open Runner sends your working
directory over SSH, queues the job, and runs it in Docker. The Rust CLI streams the log, returns the
command’s exit code and downloads the files you request. You can also start jobs and watch them in the web dashboard.

[Quickstart](#setting-up) · [Worker pools](#one-queue-for-several-machines) · [Dashboard](#the-web-page) ·
[GitHub Actions monitoring](#github-actions) · [Configuration](#settings) · [Claude Code](docs/claude-code.md)

## Setting up

**Client** — Install SSH and [download Open Runner](https://github.com/SpaceCorps/open-runner/releases/latest).
Choose the archive for the computer you type commands on.

| Client | Archive suffix |
| --- | --- |
| Linux x64 | `x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `aarch64-unknown-linux-gnu.tar.gz` |
| macOS on Apple silicon | `aarch64-apple-darwin.tar.gz` |
| Windows x64 | `x86_64-pc-windows-msvc.zip` |

Compare the archive’s SHA-256 digest with the matching line in `SHA256SUMS`. Use `sha256sum` on Linux,
`shasum -a 256` on macOS or `Get-FileHash` in PowerShell. Extract it and put the executable on your `PATH`.
You can also build from source with Rust and Cargo.

```sh
cargo install --locked --git https://github.com/SpaceCorps/open-runner
```

**Server** — Use a dedicated Linux machine or VM with Docker and an SSH server.
Set up key-based login and verify the host key. The SSH user needs permission to run Docker,
which gives it control of the host. Keep unrelated secrets off the machine.
Open Runner sends its scripts with each job, so you only install the CLI on the client.

### Run your first remote job

Replace `builder@box` with your SSH destination. Start in an empty directory so you can see exactly what gets sent.

```sh
mkdir runner-demo
cd runner-demo
open-runner --host builder@box check
open-runner --host builder@box run --cpu 1 --mem 256M --out result.txt -- 'echo hello > result.txt'
```

Look for `hello` in `open-runner-out/<job-id>/result.txt`. To omit `--host` on future runs,
add `host = "builder@box"` at the top of `~/.config/open-runner/config.toml` or set
`OPEN_RUNNER_HOST`. On the Linux server itself you can use `--host local`.

### Build and test a project

From a Rust workspace, run tests with a toolchain image or bring back a release binary.
For other languages, choose an image with your project’s tools.

```sh
open-runner run --image rust:1 -- cargo test --workspace
open-runner run --image rust:1 --out target/release/app -- cargo build --release --bin app
open-runner run --detach --priority low --image rust:1 -- cargo test
open-runner list
open-runner logs -f last
open-runner status --json
```

Pressing Ctrl-C leaves the remote job running. Use `open-runner cancel <id>` to stop it.
A unique prefix of the job ID works. Use `open-runner list --json` in scripts.

**Use trusted projects only.** Check [what gets sent](#what-is-sent) before submitting a folder.
Jobs can share caches and run code you supply. Keep the dashboard private and never run unreviewed
fork pull requests on a trusted worker. See [security guidance](SECURITY.md).

![Open Runner dashboard showing repository disk usage, build caches and cleanup controls](docs/web.png)

To change the default memory budget after setup, run the following commands.

```sh
open-runner check
open-runner budget 12G      # the memory all jobs together may use, or "auto": see "How the limits work"
```

### Don't pile up a queue

With `max_queued` in `~/.config/open-runner/config.toml`, `open-runner run` refuses to submit when the job would
have to wait and more than that many jobs are queued on the box already:

```toml
max_queued = 0     # run only if it starts now, or nothing else is waiting
```

Nothing is submitted then. The exit code is **75**, and the message says how many jobs are queued, so run the command
on your own computer instead, or add `--queue` to queue it anyway. A job that can start at once is always accepted,
and the box decides under its lock, so many clients that submit at the same moment can't all get in. The queue itself
is not changed. Without `max_queued` every job is queued, as before. A project's `open-runner.toml` can't set it, the
web page is not bound by it, and a job's own exit code 75 is passed on like any other.

## One queue for several machines

Keep the same `host` on every client. That Linux box coordinates all jobs and runs jobs itself as
`local`. Add another Linux machine with Docker and SSH. No Open Runner installation or web server
is needed there. The coordinator must be able to log in with a key, without prompts. Verify the
worker's SSH host key on the coordinator before adding it. For example, from the coordinator run
`ssh builder@mini-02 docker info`. Use a dedicated account on each trusted machine. A worker
receives the job's source, environment and command. Register each machine once, under one name,
with one coordinator.

From your usual client:

```sh
open-runner worker add mini-02 builder@mini-02 --budget 24G
open-runner worker list
open-runner run -- cargo test                           # any compatible machine
open-runner run --os ubuntu -- cargo test               # an Ubuntu host
open-runner run --arch aarch64 -- cargo test            # the architecture from uname -m
open-runner run --worker mini-02 -- cargo test          # one particular machine
open-runner run --worker local -- cargo test            # the coordinator
open-runner status --json                              # includes workers and reservations
open-runner worker remove mini-02                       # when idle
```

The web page shows worker availability, CPU and memory reservations, and the worker for each job. `status` and
`status --json` also show `cpu_busy_1m` (mean busy threads) and `cpu_window_s` (actual observed seconds up to 60),
calculated from cumulative Linux CPU counters on existing status and worker health requests. First readings, reboots,
and gaps in sampling show a shorter measured window or no value until enough samples arrive. It does not conflate Linux
load (including disk wait) with CPU busy threads, and starts no additional polling daemon. Older payloads may only
supply an instantaneous `cpu_busy` reading, explicitly labelled as such.
You can set the same filters under **New job → Worker, image, limits and results** or in
`open-runner.toml`:

```toml
os = "ubuntu"
arch = "x86_64"
worker = "any"
```

Each filter defaults to `any`. Use `--os any` to clear an inherited OS requirement. The coordinator
matches all filters against registered workers. OS is the host's Linux distribution ID from
`/etc/os-release`, or `linux` for any distribution. The container still uses the selected image.
For Ubuntu userspace on any Linux worker use `--image ubuntu:24.04`. Native Windows and macOS
workers are unsupported.

- In a pool, jobs reserve CPU threads and memory per machine. Among eligible machines the scheduler
  prefers the lowest combined fraction of reserved CPU and memory. Priority and queue order apply
  per eligible worker, so a busy Ubuntu worker doesn't stall Debian-only work. If no registered
  worker can fit a request it is rejected. A busy or temporarily offline match stays in the queue.
- `budget` controls the coordinator's own memory. Each extra worker defaults to 75% of RAM.
  To change its budget, remove and re-add the idle worker. Health is checked over SSH on demand
  and cached for five seconds. Use `worker list --json` for scripts.
- Repository checkout happens on the coordinator. Work goes to the chosen worker, and logs and
  declared results come back to the coordinator. Use `--out` for results you need to keep.
  Fetching other paths needs `--keep-work`, and the worker and its working copy to still be available.
- Each worker keeps its own caches and job copies under `~/.open-runner-worker`. Repository limits
  apply separately on each machine, with the current limit sent at dispatch. Cleanup commands and
  repository disk reports cover the coordinator. Workers reclaim old jobs on subsequent runs.
  Removing a worker leaves its files intact.
- A disconnected running job is polled again. After 15 consecutive failed checks the coordinator
  marks it lost. The worker may still finish it. Check the worker or use `cancel` before manually
  retrying. Jobs are never automatically launched a second time after an uncertain start.

## Repositories and their disk

```sh
open-runner repo add https://github.com/owner/app --disk 60G     # 100G when you don't say
open-runner run --repo app -- cargo test                         # the newest commit of the main branch
open-runner run --repo app --ref v1.2 -- cargo build             # a branch, tag or commit
open-runner repo list                                            # what each one uses, and its limit
open-runner repo set app --disk 100G
open-runner repo clean app                                       # its caches and ended jobs
open-runner repo remove app
open-runner clean --docker                                       # images and build cache that are old and not in use
```

The limit counts everything on the box that belongs to the repository: its copy, its caches, and the folders, logs and
results of its jobs. When a job starts and more than 80 % is in use, Open Runner makes room: first the folders of ended
jobs go, then the caches of folders that no running job builds in (see [Caches](#caches)), then all caches, then the
logs and results of ended jobs, oldest first. While a job runs only leftovers of other
jobs go, and if it still doesn't fit, the job is stopped as `disk-full`.

Disk accounting runs in an independent bounded probe, so an unresponsive Docker daemon or file walk
can't indefinitely hide an exited job. Incomplete readings are unknown, not zero. A running job
without verified disk usage for 60 seconds is stopped fail-closed; if Docker does not confirm the
stop, its reservation stays until the attached job actually exits. Optional teardown has a bounded
deadline; failed cleanup is logged and left for a later safe sweep.

A folder you send belongs to its GitHub repository (of the remote `origin`, or the first one on GitHub), also from a
subfolder or a linked worktree: all of them share one entry `owner--name`, with its limit and its download caches. A
folder whose repository is not known, and a folder picked on the web page, goes by the folder's name. Either has a limit
of 100 GB until you change it with `repo set`. While several jobs of one repository run, each is checked against the
limit with what is kept and what it uses itself, not with the other running jobs' files, so together they can use more.
A repository added with `repo add` keeps its own entry, under the name it was given.

An entry that was not added with `repo add` and has no limit set disappears, caches included, once its last job is gone
(7 days after it ended, or with `open-runner clean`), when the next job starts or `clean` runs.

The box clones with its own access. For a private repository, give its user a deploy key or a git credential helper. An
address with a token in it is refused. Submodules are fetched, Git LFS files are not.

### Measured job phases

`list --json`, `list`, and the dashboard job details show completed phase receipts where available.
Admission wait is measured after upload, including admission checks but not the deletion of old
leftovers; setup covers runner-side preparation before launching Docker. Docker attached time
includes image/startup and container execution. Container execution is independently reported only if Docker provides valid start and
finish timestamps. Teardown starts when the attached client exits; artifact-copy time is included
in teardown, not additive. Remote workers report their own durations (no cross-machine clock
subtraction), plus coordinator setup, dispatch and return. Missing/older receipts remain absent;
phase sums are not a performance estimate or replacement for billing. Completed receipts remain
in history and are optionally sent as phase counters to OBOP.

## Caches

A cache folder is kept between the jobs of its project (build output only on request, see below). A cache inside the folder (`dist`, `.next`, `target`), and a
`target` folder anywhere, belongs to the folder the job was sent from, so that jobs of two worktrees don't wait for each
other or mix their results. Jobs from the web page or on an added repository share theirs.

Caches outside the folder are shared by all jobs of the project, also jobs that run at once. For cargo's downloads in
`/usr/local/cargo` Open Runner shares cargo's lock files too. rustup has no lock, and two installs into one folder can
break it, so jobs that run at once get a toolchain cache (a folder with `rustup` in its name) each.

Build output is the exception: a `target` cache (also `target-tests` and the like inside the folder), or `node_modules`
in the folder, is deleted when the job ends, as it fills a disk fast, so the next job compiles anew. That of a folder goes
once no job of it builds, what jobs share once no job of the project runs. Crate downloads go then too while the shared
package cache below is in use, and stay otherwise. What a job that was cut off left behind goes when the next job starts,
whatever its project, or with `open-runner clean`.

`--env OPEN_RUNNER_KEEP_BUILD=1` keeps the build output (and those downloads), so that the next job of the folder starts
warm. The last job of a folder to end decides for it, and the last job of the project for what jobs share. What is kept still counts against the project's limit: when a
project nears it, the caches of folders that no running job builds in go first, the longest unused before the others,
which is how the kept output of a deleted worktree is reclaimed. `=0` is the same as leaving it unset.

Cargo locks a shared target directory. Jobs of two folders have one each. Jobs of one folder that run at once share one;
if actual logs show a target lock, give them separate caches. For example,
`--cache target-tests --env CARGO_TARGET_DIR=target-tests -- cargo test` versus
`--cache target-release --env CARGO_TARGET_DIR=target-release -- cargo build --release`. This trades more disk for less
lock contention; never assume every workload benefits. No scheduling or parallelism changes are made from a single CPU
snapshot.

## Metrics to obop

`open-runner web` can send what ended jobs used to the Observability module of an obop instance: for each job the
counters `jobs`, `cpu_seconds` and `cost_usd`, tagged `org` with the repository's owner and, for a job in a
[project](#projects), `project` with its name. Make a source there, issue its
write key, and on the computer that runs the web page:

```sh
open-runner metrics use https://HOST/hooks/observe/SOURCE_ID    # asks for the key
open-runner metrics                                             # where they go
open-runner metrics off
```

Only jobs that end afterwards are sent. In obop, group a tile by `day` and filter by `org`.

## Shared package cache

Every project downloads its own copy of the same packages. A package cache keeps one for all of them: a small read-only
server (nginx in Docker) that gets crates and npm packages from crates.io and the npm registry the first time someone
asks, and answers from what it kept after that. It can run on the box, on a worker or on any other computer with Docker.

```sh
open-runner cache start --dir /srv/packages --size 50G --listen 192.168.1.10:7879   # on the computer that keeps them
open-runner cache use http://192.168.1.10:7879       # from any client: the box's jobs use it
open-runner cache                                    # which one, and whether it answers from the box
open-runner cache off                                # none
open-runner cache stop                               # on the computer that keeps them; the packages stay
```

The address is also on the web page, under **Repositories**. `cache start` acts on the computer it is typed on, needs
Docker there and restarts with it. It listens on every address unless `--listen` names one, speaks plain HTTP and asks for
no login, so keep it inside a private network and let the computer's firewall admit its port only from there.

- A job asks the cache's `/health` as it starts. If it doesn't answer, the job uses the public registries as before. A
  cache that goes away while a job downloads fails that download.
- Lock files don't change. cargo gets a source replacement in `/.cargo/config.toml`, which a project's own settings win
  over, and keeps checking the checksums in `Cargo.lock`. pnpm gets `pnpm_config_registry` (and `npm_config_registry`
  when `pnpm-lock.yaml` is the only lock file, for pnpm 10 and older). npm and Yarn projects are left as they are.
- Jobs can't put anything into the cache: it takes `GET` and `HEAD` only, passes nothing of a request but its path to the
  registry, and jobs don't have its folder.
- cargo keeps packages from another source in another folder, so the first build after the cache is switched on (or off)
  compiles the dependencies again.
- `--env OPEN_RUNNER_NO_CACHE=1` leaves one job out. Use it for `cargo publish`.
- Jobs sent by an older open-runner don't use the cache: update the computers that send them.

For self-hosted GitHub runners on the box, add [scripts/github-runner-cache.sh](scripts/github-runner-cache.sh) to their
job-started hook; it says how.

## The web page

```sh
open-runner set-login <username>      # asks for a password; run it again to change it
open-runner web
```

It listens on your own computer, at http://127.0.0.1:7878. Only a hash of the password is kept, in
`~/.config/open-runner/login.toml`, and the server requires a login before it starts. The page shows the jobs, the live log and how
busy the machine is. It can start a job on a repository or a folder you pick, stop jobs, download results, add repositories
and change their disk limits, set the memory budget and clean up.

A browser stays signed in, also when it or the server is restarted or updated, until you sign out or it has not opened the
page for 90 days. The browser keeps a random token, not your password, and `~/.config/open-runner/sessions.toml` has only
hashes of those tokens. Running `set-login` again signs every browser out. To keep the password too, let your browser's
password manager save it.

In the list, "Repository / folder" says what a job belongs to: the name of the GitHub repository of the folder it was
sent from, also from a subfolder or a linked worktree, and else the last part of the folder's path. Point at it to see
`owner/name` and the whole path on the computer that sent it. Jobs sent before this was kept show their project's name.

To have it always on, run both on the box itself, and give it an address in your private network (for example Tailscale):

```sh
open-runner --host local web --listen 100.64.0.5:7878
```

**Whoever can sign in can run any command on the box**, so pick a password that is hard to guess. The page speaks plain
HTTP: don't put it on the open internet.

### Task Manager

**Task Manager** in the sidebar is [RustTaskManager](https://github.com/SpaceCorps/RustTaskManager) itself, for the box
and for each registered worker: its own interface, compiled to WebAssembly, with its Processes, Performance, History,
Ports, Users, Details and Settings pages (on Linux, Performance also shows each GPU). The machine is read every two seconds (the speed is in its Settings) while the
page is visible. It can end processes (see below); suspending, reprioritizing and starting programs are not offered.
History starts when you open the page, and program icons are the generic one. Each machine needs RustTaskManager's
command line tool, installed once for the user Open Runner logs in as (Rust 1.95 or newer), and `gzip`:

```sh
cargo install --locked --git https://github.com/SpaceCorps/RustTaskManager rtm-cli
```

That user is not root, so disk use of other users' processes, and who owns their ports, show as a dash. Command lines
are shown as they are (the first 2048 characters), including any secret that a program was given as an argument.

**Anyone signed in to the web page can end processes of jobs, with `sudo` where needed.** End task, End task at once
and End process tree first signal as the user Open Runner logs in as. Where that is not permitted, `sudo -n` sends that
one signal, and only to a process of a job: one in the container of an Open Runner job, or one of the user `ghrunner`
(the GitHub runners) that is in no container and belongs to a runner's `actions.runner.*.service` or was started by a
`Runner.Worker`. Where Open Runner logs in as root, only processes of jobs can be ended. Other system services, root processes and other users' processes are answered "not permitted".
Never ended: process 1, the web server and what runs it, Open Runner itself, the supervisors of jobs and what they
started, such as their disk checks, and the GitHub
runner's `Runner.Listener`, `Runner.Worker`, service scripts and updates of itself. Without passwordless `sudo`, only that user's own
processes can be ended. A process is named by its ID and start time, so a reused ID is left alone. Each request is
written to the web server's output (the journal, under systemd) with time, ID, name and outcome. Ending needs a new
enough `rtm` on each machine; repeat the command above with `--force` to update it.

The interface is built from the commit in `web/taskmanager.rev`. To take a newer one, put it there and run
`scripts/taskmanager.sh` (needs Docker), then `pnpm build` in `web/`. The result is committed, about 2 MB compressed,
so that `cargo install` needs no other tools; CI checks that it is what that commit builds.

## GitHub Actions

The jobs table of the web page shows the GitHub Actions jobs that are queued for this machine: those of the listed
repositories that ask for labels its runners have (`self-hosted`, `Linux`, the processor, the machine's name) and whose
owner has a runner on it. `open-runner actions` (`--json` for scripts) shows every queued and running job, and those of
each repository's 10 newest runs, with the branch, runner, waiting time and running time. Both only read.

1. List the repositories in `~/.config/open-runner/config.toml`, above any `[table]`:

   ```toml
   actions = ["owner/app", "owner/other"]
   ```

2. Create a [fine-grained token](https://github.com/settings/personal-access-tokens/new) for those repositories with
   **Actions: read-only** and nothing else (the [analysis](#where-the-time-goes) can also use **Contents: read-only**). Put it in `~/.config/open-runner/github-token` (readable by you only), or in
   `OPEN_RUNNER_GITHUB_TOKEN`.

Do this on the computer that serves the page or runs the command. It needs `curl`. The token never reaches the browser.
GitHub is asked at most once a minute, and less often with so many repositories and runs that this would take more than
a fifth of the hourly call limit. One fine-grained token covers the repositories of one owner.

### Where the time goes

`GET /api/analytics?days=7` sums the time of the GitHub jobs in the saved history by repository and job, without asking
GitHub. It holds the jobs of [runners on the box](#github-runners-on-the-box); the repository is known only with the
`job-started` hook described there.

One job of a repository listed under `actions` can be analysed: Open Runner reads the steps of its last 5 finished runs,
the log of the slowest and the workflow file of that run, and names the slow test programs, tests that ran over 60
seconds, builds and long silences in the log. This takes at most 23 calls to GitHub, and what has ended is kept in
`~/.config/open-runner/ci-cache`. The token needs **Actions: read-only**; with **Contents: read-only** too the workflow
file is read as well. One analysis is made at a time.

With an Anthropic API key, set in the page's settings, a model can be asked why the job is slow and what to change. This
sends the repository and job names, the timings, up to 16,000 characters of log lines and up to 32,000 of the workflow
file to Anthropic, and is billed to that key. Nothing is sent unless you ask for it. The key and model are kept in
`ai.json` in the settings folder, readable by you only; the page is only shown the key's last 4 characters.

### Costs

The page's "Costs" shows what each job would theoretically cost, on a calendar with totals per day, week and month for each
organization (the owner of the job's repository; a sent folder without a known repository is "No repository").

The default commercial estimate (model v2) is **$0.012 per minute for the 2-vCPU reference runner**, or $0.0001
per measured CPU second. The job estimate is the greater of CPU time × $0.0001 and $0.012 × ceil(elapsed seconds/60).
This is twice GitHub's [standard private-repository Linux x64 list rate](https://docs.github.com/en/billing/reference/actions-runner-pricing)
($0.006/min for [2 vCPU/8 GB](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), checked 2026-12-31).
AMD's [Ryzen 9 9955HX](https://www.amd.com/en/products/processors/laptop/ryzen/9000-series/amd-ryzen-9-9955hx.html)
has 16 cores/32 threads. PassMark's submitted single-thread scores for
[9955HX](https://www.cpubenchmark.net/cpu.php?cpu=AMD+Ryzen+9+9955HX&id=6664) (4,393) and
[EPYC 7763](https://www.cpubenchmark.net/cpu.php?cpu=AMD+EPYC+7763) (2,518), as of 2026-12-31, give roughly 1.74x
for that synthetic measure; the latter is an illustrative server CPU, not a guaranteed GitHub host. The 2× rate is a provisional commercial choice, **not**
an established 2× build speedup; GitHub does not promise a specific CPU model. Compare completed like-for-like builds
and test runs before changing the factor. The rate is configurable on Costs; `~/.config/open-runner/prices.toml` stores
an explicit chosen/schema-versioned rate. Existing chosen prices are preserved.

CPU time and peak memory are read from each job's cgroup (cgroup v2, Docker on the worker). A job without a valid CPU
measurement is counted but has **no cost** or CPU estimate; the UI and OBOP use the same policy. Memory, storage and
energy are not separately priced: the wall-time floor accounts for occupying the runner, rather than a measured
full cost of ownership. Started minutes round up; fractional CPU seconds are priced without per-job cent rounding.
The dashboard recalculates historic estimates at the current configured rate. Already delivered OBOP counters retain
their original rate; new cost samples include `pricing_model=2`. This is a theoretical estimate, not actual invoicing.
The history is kept in `~/.open-runner/history` on the box, one small file per job, and stays when jobs are deleted.
The web page collects it every minute and shows what was last saved, so a job that just ended can take a little while
to appear.

#### Projects

Under "Projects" the costs are sorted by projects of your own. A project names organizations, repositories (`owner/name`)
and folders (the start of a path as jobs report it, with either slash; a Windows path in any case). A job is in at most
one project (none can be called Total, Other or No project), and the most specific rule wins: a folder (the longest first), then the repository, then the organization.
Click a row for a side panel that breaks it down by project, repository and folder down to the jobs, and add any of them
to a project there. The graph and the table are grouped by organization or by project, with the buttons at either. In the graph, clicking a
name in the legend shows that line alone, in every period; clicking it again, or "Show all", shows all. The five most
expensive have lines of their own, and the rest are drawn as "Other" until one of them is picked.

The page's "Projects" manages them in one place. Its tab "Projects" creates, renames and deletes projects, adds and
removes whole organizations, and shows what each takes in. Its tab "Repositories" lists every known repository: those in
the job history, under `actions` in your settings, in a project's rules, and those that the
[GitHub token](#github-actions) can see (read at most every ten minutes; give the token access to the repositories
you want listed). Each is either left to its organization's project or given a project of its own.

Projects are kept in `projects.toml` next to the prices. A job's folder is kept in the history from
now on, and for older jobs only while their own folder is still on the box.

For the jobs of GitHub runners on the box, add to the script that the runner's `.env` names as
`ACTIONS_RUNNER_HOOK_JOB_STARTED`, and to the one for `ACTIONS_RUNNER_HOOK_JOB_COMPLETED`, a copy of
[scripts/github-runner-usage.sh](scripts/github-runner-usage.sh):

```sh
sh /usr/local/lib/open-runner/github-runner-usage.sh started      # or: completed
```

It measures the CPU time of the runner's service, not of containers that the job starts in Docker.

### GitHub runners on the box

If [self-hosted runners](https://docs.github.com/actions/hosting-your-own-runners) are services on the box, the jobs table
lists their jobs of the last week too. No token is needed: they come from the system log, which the user must be able to read
(group `adm` or `systemd-journal`). That log lacks the repository. To show it, with a link to the full log on GitHub, save this
as a script and name it in the runner's `.env` as `ACTIONS_RUNNER_HOOK_JOB_STARTED=/path/to/job-started.sh`:

```sh
#!/bin/sh
logger -t open-runner-ci "$RUNNER_NAME | $GITHUB_REPOSITORY | $GITHUB_RUN_ID | ${GITHUB_HEAD_REF:-$GITHUB_REF_NAME} | $GITHUB_WORKFLOW"
```

[Isolated Studio workers](docs/isolated-pool.md) use a separate controller, short-lived reservations and disposable VMs. Keep them separate from the SSH pool.

## Settings

`open-runner.toml` in a project, or `~/.config/open-runner/config.toml` for all of them. Options on
the command line win. Only the second file may set `host` or pass on a variable by its name alone (`env = ["TOKEN"]`), so
a repository can't choose where your files go or ask for your secrets.

```toml
image = "rust:1.98"
cpu = 16
mem = "12G"
disk = "80G"
timeout = "4h"
priority = "normal"                                # low, normal or high
cache = ["target", "/usr/local/cargo/registry"]    # see "Caches" below on what is kept
out = ["dist"]
```

Without settings a job gets 4 CPU threads, 8 GB of memory, 40 GB of disk, 4 hours and `debian:stable-slim`.

### Project priority on the coordinator

Use the exact `project` key from `open-runner list --json`. A GitHub checkout usually has a key like
`owner--name`, shared across worktrees. A repository registered on the box uses its registered name.

```sh
open-runner project-priority acme--game high
open-runner project-priority acme--nightly low
open-runner project-priority acme--game          # show the current rank
open-runner project-priority acme--game normal   # remove the override
```

Among waiting jobs that can use the same worker, project rank comes first, then the job's own priority,
then the order in which the coordinator accepted them. A low-priority job of a high-ranked project goes
before even a high-priority job of a normal project. Free workers with different capabilities can still
start other work. Changes apply on the next scheduling pass to queued and future jobs. Running jobs keep
their resources. A continuous stream of higher-ranked work can delay lower ranks indefinitely.

All projects start at normal. The coordinator stores overrides under `~/.open-runner/project-priorities/`,
independently of cache cleanup. Any trusted operator with SSH access to the runner account can set them.
A repository's `open-runner.toml` can set only job priority, also the value shown by `list`. This policy
assumes trusted clients and project names. It is unsuitable for untrusted tenants. Upgrade every
submitting client and drain jobs sent by older clients first, since each submission carries its scheduler.

## How the limits work

- **Memory**: with a fixed budget `--mem` is a hard limit per job, without swap. Jobs together stay under the budget
  (75 % of the machine until you set one): a job that doesn't fit waits.
- `open-runner budget auto` looks at what is really in use instead: a job starts when a quarter of the machine's memory and
  half of what the job may use are free, however much the running jobs have reserved. That takes
  other containers and GitHub runners into account too. A full CPU holds back a second job, never the first. It is for
  the coordinator; other workers keep their budget and hard limits. A job sent by an older open-runner still goes by the
  last fixed budget and has a hard limit, so update every computer that sends jobs.
- With `auto`, `--mem` is what a job sets aside to start, **not where it dies**. It may grow while the machine has memory,
  up to all but an eighth of it (2 GB at least) and up to 2 GB of swap, or to the number of MB in
  `~/.open-runner/job_max_mb`. When the machine does run out, the kernel kills jobs before other programs. For a job
  that must not grow, pass `--env OPEN_RUNNER_HARD_MEM=1`. The ceiling is per job: to cap all jobs together, set a limit
  once on the systemd slice they run in (it needs root, and Docker's systemd cgroup driver):

  ```sh
  sudo systemctl set-property open-runner.slice MemoryMax=24G MemorySwapMax=4G
  ```
- **Job priority** decides queue order within a project rank, and who gets more CPU when the box is busy
  (4 times per step). Project rank affects waiting jobs only.
- **Disk** is measured every few seconds and the job is stopped when it is over, so a fast writer can overshoot. A
  job has its own limit, for its folder, log and container, and its repository has one for everything together. Docker
  images are shared, so no limit counts them: `open-runner clean --docker` deletes those older than a week that nothing
  uses, also ones that Open Runner didn't get.
- A fixed budget covers only what Open Runner starts, not other containers or GitHub runners.

## What is sent

What git tracks, plus new files that `.gitignore` doesn't name. `.git` stays behind unless you add `--git`. A secret in a
file that git doesn't ignore is sent.

Variables given with `--env` are deleted from the box when the job ends. So is the job's copy of the files: its log, exit
state and the results that `--out` names stay. To `fetch` other files afterwards, start the job with `--keep-work`; that
copy then goes with the job. Ended jobs are deleted after 7 days, or with `open-runner clean`. Work folders of jobs that
were cut off, or were sent by an older open-runner, are deleted when a later job starts.

A result inside a cache folder, such as `target/release/app`, comes back only when `--out` names it before the run.

Each run sends the whole folder again. A folder submission prints the regular source bytes (the historical `MB sent` field), the actual raw tar bytes including headers, and wall time from client connection through confirmed extraction. These are not measured encrypted network bytes. `open-runner list --json` reports `source_receive_s` for completed coordinator receipt on capable Linux boxes, separately from admission wait, worker dispatch and container execution; old or incomplete jobs omit it.

For a slow trusted SSH link, `open-runner run --compress-upload -- cargo test` explicitly asks OpenSSH to negotiate compression on the source upload(s). No extra source copy is retained and the same tar extraction is used; default transport is unchanged. This option is refused with `--repo`, `--git` or any job environment variables (including those from configuration), and is not for folders or commands containing credentials: encrypted compressed sizes may reveal information. Whether compression is negotiated depends on SSH server support; the CLI reports the request, not a measured network compression ratio. Local execution needs no compression. The Docker socket is not passed in, so `docker build` does not work inside a job;
build images with a GitHub runner.

## Working on it

The page is in [web](web): React, [Vite+](https://viteplus.dev) and the
[SpaceCorps component library](https://github.com/SpaceCorps/storybook), which is in `web/vendor` because its package
registry asks for a login. `pnpm install`, then `pnpm dev` next to a running `open-runner web`. Commit `web/dist` after
`pnpm build`: with it, cargo alone can build the program.


Tests: `cargo test`, `pnpm test run` in `web`, and `OPEN_RUNNER_HOST=user@box tests/e2e.sh` against a machine with Docker that is not in use.

Run `bash tests/pool.sh /path/to/open-runner` on Linux with Docker for the multi-worker suite.
It uses separate temporary home directories. Pass an extra dedicated SSH destination to test a real worker.

See the [signed release procedure](docs/releasing.md) for packaging, notarization and verification.

## License

Open Runner uses the [MIT license](LICENSE). See [third-party notices](THIRD-PARTY-NOTICES.txt) for bundled dependencies.
