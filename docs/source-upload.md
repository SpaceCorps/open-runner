# Folder upload receipts

New folder IDs have a 16-hex random suffix, disjoint from the four-hex suffix of
legacy senders. A new sender first checks Python3, flock and Linux libc/kernel
`renameat2(RENAME_NOREPLACE)` on the actual source/destination filesystems using
private empty probe directories (no installation or source transfer on failure).
It then uses a per-ID nonblocking receiver flock and a private staging directory
outside jobs. Only successful extraction with the final sender completion member
permits the atomic no-replace rename. There is no userspace copy or overwrite
fallback. Repository-commit submissions retain their existing path and ID format.
The sender prints the ID before sending the folder.

`open-runner status` (and `status --json`) reports separately:

- receiving: receiver/extractor still holds the kernel lock;
- interrupted: a retained stage no longer has a receiver lock holder, irrespective
  of elapsed time (could be disconnect, extraction error or other receiver failure);
- unknown: lock observation failed, so no liveness claim;
- received: complete folder extraction is published, but scheduler state is not
  present yet. This does not claim admission or execution.

No staged transfer reserves scheduler resources or becomes a job. New receipt records
are optional; older clients ignore them and do not see staging as a job. No timeout,
signal or automatic deletion is introduced. After a confirmed interruption, an
explicit **new-client** `open-runner clean` can remove the exact staging directory only
while holding its exclusive lease; active, unknown, symlink, legacy and unrelated
paths are skipped. Stages may contain private source and environment metadata until
this explicit action. Empty lock files remain to avoid inode replacement races.
No change to normal job retention or pricing. A separate SSH start/admission command
still follows extraction; a disconnect after extraction can leave a received-but-
not-admitted job. Existing legacy STARTING/lost fallback remains in this case and
for older senders. On hosts without the required atomic primitive, continue using
the older client or upgrade the host deliberately; the new sender never falls
back to unsafe publication.
