# Folder upload receipts

New folder submissions use a per-ID nonblocking receiver flock and a private staging
directory outside the jobs directory. Only successful extraction with the final sender
completion member and same mounted filesystem permits a no-clobber rename into jobs.
Repository-commit submissions retain their existing path. The sender prints the ID
before sending the folder.

`open-runner status` (and `status --json`) reports separately:

- receiving: receiver/extractor still holds the kernel lock;
- interrupted: a retained stage no longer has a receiver lock holder, irrespective
  of elapsed time (could be disconnect, extraction error or other receiver failure);
- unknown: lock observation failed, so no liveness claim;
- received: complete folder extraction is published, but scheduler state is not
  present yet. This does not claim admission or execution.

No staged transfer reserves scheduler resources or becomes a job. New receipt records
are optional; older clients ignore them and do not see staging as a job. No timeout,
signal, automatic deletion or cleanup is introduced for a retained failed stage.
Operators must separately review retained stages before deleting them, because
they can contain private source and environment metadata. This changes neither
normal job retention nor pricing. The new sender depends on Linux GNU tar/mv and
util-linux flock/findmnt; if same-mount atomic publication cannot be proved it fails
closed. A separate SSH start/admission command still follows extraction, so a
disconnect after extraction can leave a received-but-not-admitted job; existing
legacy STARTING/lost fallback remains for this case and for older senders.
