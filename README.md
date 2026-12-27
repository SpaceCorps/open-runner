# Open Runner

Run builds, tests and other jobs on your own machine instead of your laptop. Open Runner sends a folder over ssh, runs a
command on it in a container with CPU, memory, disk and time limits, and brings back the log and the results. Jobs that
don't fit in memory wait in a queue.

![The web page: jobs on the left, the live log of one on the right](docs/web.png)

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
open-runner budget 12G      # the memory all jobs together may use; leave room for whatever else runs there
```

## The web page

`open-runner web` serves it on your own computer and prints a link with a token. It shows the jobs, the live log and how
busy the machine is, and it can start a job with a folder you pick, stop jobs, download results, set the memory budget and
delete ended jobs.

To have it always on, run it on the box itself, and give it an address in your private network (for example Tailscale):

```sh
OPEN_RUNNER_TOKEN=<16 or more letters and digits> open-runner --host local web --listen 100.64.0.5:7878
```

**Whoever has the token can run any command on the box.** The page speaks plain HTTP, so don't put it on the open
internet.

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
- **Priority** decides who leaves the queue first, and who gets more CPU when the box is busy (4 times per step). The
  first job in the queue is never overtaken by a smaller one of the same or lower priority.
- **Disk** is measured every few seconds and the job is stopped when it is over, so a fast writer can overshoot. It
  counts the job's folder, log and container. **Caches and images are not counted**: they are Docker volumes and images,
  so look at `docker system df` now and then.
- The budget covers only what Open Runner starts, not other containers or GitHub runners.

## What is sent

What git tracks, plus new files that `.gitignore` doesn't name. `.git` stays behind unless you add `--git`. A secret in a
file that git doesn't ignore is sent.

Variables given with `--env` are deleted from the box when the job ends. Ended jobs are deleted after 7 days, or with
`open-runner clean`.

A result inside a cache folder, such as `target/release/app`, comes back only when `--out` names it before the run.

Each run sends the whole folder again. The Docker socket is not passed in, so `docker build` does not work inside a job;
build images with a GitHub runner.

## Tests

`cargo test`, and `OPEN_RUNNER_HOST=user@box tests/e2e.sh` against a machine with Docker that is not in use.

## Licence

MIT, see [LICENSE](LICENSE).
