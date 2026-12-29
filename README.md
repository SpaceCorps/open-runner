# Open Runner

Run builds, tests and other jobs on your own machine instead of your laptop. Open Runner sends a folder over ssh, runs a
command on it in a container with CPU, memory, disk and time limits, and brings back the log and the results. Jobs that
don't fit in memory wait in a queue, and what builds leave behind is deleted before a repository goes over its disk limit.

![The web page: two repositories, with the disk each one uses and may use](docs/web.png)

Use it from the command line or from a web page. The page has nothing that the command line can't do.

```sh
open-runner run -- 'cargo test --workspace'                      # uses the image and limits of open-runner.toml
open-runner run --cpu 16 --mem 12G --out dist -- ./build.sh      # brings dist back into open-runner-out/<id>/
open-runner run --detach --priority low -- ./long-test.sh        # returns at once
open-runner list
open-runner logs -f last
open-runner cancel 1f3a                                          # a unique part of the id is enough
open-runner status                                               # how busy the machine is
open-runner web                                                  # the web page
```

To let Claude Code on your computer use it for heavy builds and tests, see [docs/claude-code.md](docs/claude-code.md).

`Ctrl-C` leaves the job running; `open-runner cancel` stops it. `open-runner run` exits with the command's own exit code.
`list` and `status` take `--json` for scripts.

## Setting up

The box needs Linux, an ssh server, Docker, and a user in the `docker` group. That user can do anything on the machine
through Docker, so give the box, or the VM, no other secrets. Log in with an ssh key.

On your computer:

```sh
cargo install --git https://github.com/SpaceCorps/open-runner
mkdir -p ~/.config/open-runner
echo 'host = "builder@box"' > ~/.config/open-runner/config.toml
open-runner check
open-runner budget 12G      # the memory all jobs together may use, or "auto": see "How the limits work"
```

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

The web page shows worker availability, CPU and memory reservations, and the worker for each job.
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
  Fetching other paths needs the worker and its working copy to still be available.
- Each worker keeps its own caches and job copies under `~/.open-runner-worker`. Repository limits
  apply separately on each machine, with the current limit sent at dispatch. Cleanup commands and
  repository disk reports cover the coordinator. Workers reclaim old jobs on subsequent runs.
  Removing a worker leaves its files intact.
- A disconnected running job is polled again. After 15 consecutive failed checks the coordinator
  marks it lost. The worker may still finish it. Check the worker or use `cancel` before manually
  retrying. Jobs are never automatically launched a second time after an uncertain start.

## Repositories and their disk

```sh
open-runner repo add https://github.com/owner/app --disk 60G     # 50G when you don't say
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
jobs go, then the caches, then the logs and results of ended jobs, oldest first. While a job runs only leftovers of other
jobs go, and if it still doesn't fit, the job is stopped as `disk-full`.

A folder you send has a limit too, under the folder's name: 50 GB until you change it with `repo set`.

The box clones with its own access. For a private repository, give its user a deploy key or a git credential helper. An
address with a token in it is refused. Submodules are fetched, Git LFS files are not.

## The web page

```sh
open-runner set-login <username>      # asks for a password; run it again to change it
open-runner web
```

It listens on your own computer, at http://127.0.0.1:7878. Only a hash of the password is kept, in
`~/.config/open-runner/login.toml`, and there is no login until you set one. The page shows the jobs, the live log and how
busy the machine is. It can start a job on a repository or a folder you pick, stop jobs, download results, add repositories
and change their disk limits, set the memory budget and clean up.

To have it always on, run both on the box itself, and give it an address in your private network (for example Tailscale):

```sh
open-runner --host local web --listen 100.64.0.5:7878
```

**Whoever can sign in can run any command on the box**, so pick a password that is hard to guess. The page speaks plain
HTTP: don't put it on the open internet.

## GitHub Actions

The web page and `open-runner actions` (`--json` for scripts) show what GitHub Actions is doing: every queued and running
job, and those of each repository's 10 newest runs, with the branch, runner, waiting time and running time. It only reads.

1. List the repositories in `~/.config/open-runner/config.toml`, above any `[table]`:

   ```toml
   actions = ["owner/app", "owner/other"]
   ```

2. Create a [fine-grained token](https://github.com/settings/personal-access-tokens/new) for those repositories with
   **Actions: read-only** and nothing else. Put it in `~/.config/open-runner/github-token` (readable by you only), or in
   `OPEN_RUNNER_GITHUB_TOKEN`.

Do this on the computer that serves the page or runs the command. It needs `curl`. The token never reaches the browser.
GitHub is asked at most once a minute. One token covers the repositories of one owner.

### GitHub runners on the box

If [self-hosted runners](https://docs.github.com/actions/hosting-your-own-runners) are services on the box, the start page
lists their jobs of the last week too. No token is needed: they come from the system log, which the user must be able to read
(group `adm` or `systemd-journal`). That log lacks the repository. To show it, with a link to the full log on GitHub, save this
as a script and name it in the runner's `.env` as `ACTIONS_RUNNER_HOOK_JOB_STARTED=/path/to/job-started.sh`:

```sh
#!/bin/sh
logger -t open-runner-ci "$RUNNER_NAME | $GITHUB_REPOSITORY | $GITHUB_RUN_ID | ${GITHUB_HEAD_REF:-$GITHUB_REF_NAME} | $GITHUB_WORKFLOW"
```

## Settings

`open-runner.toml` in a project, or `~/.config/open-runner/config.toml` for all of them. Options on
the command line win. Only the second file may set `host` or pass on a variable by its name alone (`env = ["TOKEN"]`), so
a repository can't choose where your files go or ask for your secrets.

```toml
image = "rust:1.98"
cpu = 16
mem = "12G"
disk = "80G"
timeout = "2h"
priority = "normal"                                # low, normal or high
cache = ["target", "/usr/local/cargo/registry"]    # kept between this project's jobs
out = ["dist"]
```

Without settings a job gets 4 CPU threads, 8 GB of memory, 40 GB of disk, 2 hours and `debian:stable-slim`.

## How the limits work

- **Memory** is a hard limit per job, without swap. Jobs together stay under the budget (75 % of the machine until you
  set one): a job that doesn't fit waits.
- `open-runner budget auto` looks at what is really in use instead: a job starts when a quarter of the machine's memory and
  half of what the job may use are free, however much the running jobs have reserved. That takes
  other containers and GitHub runners into account too. A full CPU holds back a second job, never the first. Jobs that all grow to their limit at once can then run out of
  memory. It is for the coordinator; other workers keep their budget. A job sent by an older open-runner still goes by the
  last fixed budget, so update every computer that sends jobs.
- **Priority** decides who leaves the queue first, and who gets more CPU when the box is busy (4 times per step). The
  first job in the queue is never overtaken by a smaller one of the same or lower priority.
- **Disk** is measured every few seconds and the job is stopped when it is over, so a fast writer can overshoot. A
  job has its own limit, for its folder, log and container, and its repository has one for everything together. Docker
  images are shared, so no limit counts them: `open-runner clean --docker` deletes those older than a week that nothing
  uses, also ones that Open Runner didn't get.
- A fixed budget covers only what Open Runner starts, not other containers or GitHub runners.

## What is sent

What git tracks, plus new files that `.gitignore` doesn't name. `.git` stays behind unless you add `--git`. A secret in a
file that git doesn't ignore is sent.

Variables given with `--env` are deleted from the box when the job ends. Ended jobs are deleted after 7 days, or with
`open-runner clean`.

A result inside a cache folder, such as `target/release/app`, comes back only when `--out` names it before the run.

Each run sends the whole folder again. The Docker socket is not passed in, so `docker build` does not work inside a job;
build images with a GitHub runner.

## Working on it

The page is in [web](web): React, [Vite+](https://viteplus.dev) and the
[SpaceCorps component library](https://github.com/SpaceCorps/storybook), which is in `web/vendor` because its package
registry asks for a login. `pnpm install`, then `pnpm dev` next to a running `open-runner web`. Commit `web/dist` after
`pnpm build`: with it, cargo alone can build the program.


Tests: `cargo test`, `pnpm test run` in `web`, and `OPEN_RUNNER_HOST=user@box tests/e2e.sh` against a machine with Docker that is not in use.

Run `bash tests/pool.sh /path/to/open-runner` on Linux with Docker for the multi-worker suite.
It uses separate temporary home directories. Pass an extra dedicated SSH destination to test a real worker.

## Licence

MIT, see [LICENSE](LICENSE).
