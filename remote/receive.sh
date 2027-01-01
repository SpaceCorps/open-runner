# Bundled by the sender. id and root are assigned before this script.
# Staging is outside jobs, where legacy clean/scheduler commands cannot see it.
umask 077
stage=$root/uploads/$id
dest=$root/jobs/$id
lock=$root/uploads/$id.lock
mkdir -p "$root/uploads" "$root/jobs" || exit 1
# A stable per-ID flock protects both the receiver and its observed lifetime.
# Never truncate/unlink a lock or reuse an abandoned staging directory.
(
    flock -n -E 75 9 || exit $?
    [ ! -e "$dest" ] && [ ! -L "$dest" ] || exit 1
    mkdir "$stage" || exit 1
    mkdir "$stage/work" || exit 1
    start=$(awk '{print int($1); exit}' /proc/uptime 2>/dev/null) || start=
    tar -xf - -C "$stage" || exit $?
    # GNU tar can report successful early EOF; require the sender's last member.
    # This member is written only after packing every source file without error.
    [ -f "$stage/source-complete" ] && [ ! -L "$stage/source-complete" ] &&
        printf 'open-runner-source-v1\n' | cmp -s - "$stage/source-complete" || exit 1
    chmod 755 "$stage/work" || exit 1
    end=$(awk '{print int($1); exit}' /proc/uptime 2>/dev/null) || end=
    case "$start:$end" in *[!0-9:]*|:*|*:) ;; *)
        if [ "$end" -ge "$start" ]; then
            printf 'source_receive_s\t%s\n' "$((end - start))" >> "$stage/phases" || :
        fi ;;
    esac
    # GNU mv -T prevents accidentally nesting under a concurrent destination.
    # -n never overwrites; a skipped rename leaves staging intact and fails below.
    # Require the same actual mounted filesystem: mv must never fall back to a
    # non-atomic cross-filesystem copy into the legacy visible jobs directory.
    stage_mount=$(findmnt -n -o ID -T "$stage") || exit 1
    jobs_mount=$(findmnt -n -o ID -T "$root/jobs") || exit 1
    [ -n "$stage_mount" ] && [ "$stage_mount" = "$jobs_mount" ] || exit 1
    mv -T -n -- "$stage" "$dest" || exit $?
    [ ! -e "$stage" ] && [ -f "$dest/source-complete" ] || exit 1
) 9>>"$lock"
