# Security

## Report a vulnerability

[Send a private vulnerability report](https://github.com/SpaceCorps/open-runner/security/advisories/new)
with the affected version, client and worker platforms, impact and a minimal reproduction.
Remove tokens, private repository names and production logs. Keep security reports out of public issues.

## Operate a trusted worker pool

- Use dedicated Linux hosts or VMs. Treat anyone who can submit jobs as a trusted operator.
  Docker access gives the coordinator account control of the host. Resource limits do not isolate hostile tenants.
- Verify SSH host keys before the first job. Restrict access to the coordinator and every worker.
  A worker receives the command, source files and environment for its jobs.
- Review project settings, build scripts, tracked files and unignored files before upload.
  Keep credentials outside the working directory. Commands and their output may be visible in job logs.
- Keep the dashboard on loopback. Use a strong, unique password and an SSH tunnel or an encrypted
  private network for remote access. The dashboard serves plain HTTP and allows command execution.
- Limit optional GitHub tokens to Actions read access for the repositories you need (and Contents read access only
  if the analysis is to read workflow files).
  Run public pull request checks on GitHub-hosted runners.
- The AI analysis sends log lines and the workflow file to Anthropic. Do not use it on logs that print secrets that
  GitHub does not mask. Both are untrusted input to the model: read a suggested change before you make it.
- The API key (`ai.json`) and parts of job logs (`ci-cache/`) are kept in the settings folder. On Windows they are
  protected only by the permissions of your profile folder.
