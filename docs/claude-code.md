# Using Open Runner from Claude Code

Claude Code on your computer can send heavy builds and tests to the box. It runs `open-runner` like any other command,
gets the log and the exit code back, and finds the results in `open-runner-out/`.

## Once per computer

1. Install Open Runner and set the box, as in [Setting up](../README.md#setting-up).
2. Make sure that `ssh` gets in without asking anything (`ssh builder@box true`), because Claude Code can't type a
   passphrase. An ssh agent does that.
3. Check it: `open-runner check`.

## Once per project

Put an `open-runner.toml` in the project, so that nobody has to repeat the image and the limits:

```toml
image = "rust:1.98"
cpu = 16
mem = "12G"
cache = ["target", "/usr/local/cargo/registry"]
```

Add this to its `CLAUDE.md`, with the project's own commands:

```markdown
## Heavy builds and tests

Run these on the build box, not on this computer:

- Tests: `open-runner run -- cargo test --workspace`
- Release build: `open-runner run --out target/release/app -- cargo build --release`

It sends the working folder as it is, with changes that are not committed, and ends with the command's own exit code.
Name every result you need with `--out`; it comes back in `open-runner-out/<id>/`.

For anything that may take more than a few minutes, start it with `open-runner run --detach -- <command>`, which prints
the job's id. Then use `open-runner list` for its state, `open-runner logs <id>` for its log and `open-runner fetch <id>`
for its results. Small checks, such as formatting or one test, are quicker here.
```

To stop Claude Code from asking each time, allow the commands in the project's `.claude/settings.json`:

```json
{
  "permissions": {
    "allow": [
      "Bash(open-runner run *)",
      "Bash(open-runner list *)",
      "Bash(open-runner logs *)",
      "Bash(open-runner status *)",
      "Bash(open-runner fetch *)"
    ]
  }
}
```

With the first line, Claude Code can run any command on the box without asking. That is fine for a box that holds nothing
but builds. `clean`, `cancel` and `repo` are left out on purpose, so it still asks before those.

## Good to know

- Jobs run on Linux. A build that needs macOS or Windows still needs such a machine.
- The computer has to reach the box over ssh. Away from home that takes a private network such as Tailscale or WireGuard.
- Each run sends the whole folder, without what git ignores. For a big project on a slow line, push the commit and use
  `open-runner run --repo <name> --ref <commit> -- <command>`: the box then gets it itself.
- Several sessions can use the box at once. Jobs that don't fit in memory wait in the queue.
