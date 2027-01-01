# Bundled by the sender. id and root are assigned before this script.
# Staging is outside jobs, where legacy clean/scheduler commands cannot see it.
umask 077
upload_id "$id" || exit 1
stage=$root/uploads/$id
dest=$root/jobs/$id
lock=$root/uploads/$id.lock
mkdir -p "$root/uploads" "$root/jobs" || exit 1
[ ! -L "$root/uploads" ] && [ ! -L "$lock" ] || exit 1
# A stable per-ID flock protects both the receiver and its observed lifetime.
# Inherited FD9 also protects the stage if the shell dies while tar remains.
# Never truncate/unlink a lock or reuse an abandoned staging directory.
exec 9>>"$lock" || exit 1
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
# Exact kernel no-replace, never a copy or userspace fallback.
atomic_upload move "$stage" "$dest"
