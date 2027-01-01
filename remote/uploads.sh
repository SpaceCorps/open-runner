# Read-only stage receipts. No timeout guesses or signals.
# New folder IDs are disjoint from the four-hex suffix used by legacy senders.
upload_id() {
    case "$1" in
        [0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]-[0-9][0-9][0-9][0-9][0-9][0-9]-????????????????) ;;
        *) return 1 ;;
    esac
    case "${1##*-}" in *[!0-9a-f]*) return 1 ;; esac
}
upload_state() (
    lock=$root/uploads/$1.lock
    stage=$root/uploads/$1
    [ -d "$stage" ] && [ ! -L "$stage" ] || exit 1
    [ -f "$lock" ] && [ ! -L "$lock" ] || { echo unknown; exit; }
    exec 9<"$lock" || { echo unknown; exit; }
    flock -n -E 75 9
    rc=$?
    # Check after lock probe: a completed atomic rename removes the stage.
    [ -d "$stage" ] && [ ! -L "$stage" ] || exit 1
    case $rc in
        0) echo interrupted ;; # receiver and inherited extractor no longer hold the lease
        75) echo receiving ;;
        *) echo unknown ;;
    esac
)
upload_records() {
    [ ! -L "$root/uploads" ] || return 0
    for stage in "$root"/uploads/*/; do
        stage=${stage%/}
        [ -d "$stage" ] && [ ! -L "$stage" ] || continue
        id=${stage##*/}
        upload_id "$id" || continue
        reading=$(upload_state "$id") || continue
        printf 'upload %s %s\n' "$id" "$reading"
    done
    # Complete extraction but no scheduler state yet. This isn't an admission.
    for job in "$root"/jobs/*/; do
        job=${job%/}
        [ -d "$job" ] && [ ! -L "$job" ] && [ -f "$job/source-complete" ] &&
            [ ! -L "$job/source-complete" ] && [ ! -e "$job/state" ] || continue
        id=${job##*/}
        upload_id "$id" || continue
        printf 'upload %s received\n' "$id"
    done
}
# Called only by explicit new-client clean. Neither uncertain nor live stages
# are touched; keep empty lock files to avoid inode replacement races.
clean_uploads() {
    [ -d "$root/uploads" ] && [ ! -L "$root/uploads" ] || return 0
    uploads_real=$(realpath -- "$root/uploads") || return 0
    for stage in "$root"/uploads/*/; do
        stage=${stage%/}
        [ -d "$stage" ] && [ ! -L "$stage" ] || continue
        id=${stage##*/}
        upload_id "$id" || continue
        lock=$root/uploads/$id.lock
        [ -f "$lock" ] && [ ! -L "$lock" ] || continue
        (
            exec 9<"$lock" || exit 0
            flock -n -E 75 9 || exit 0
            [ -d "$stage" ] && [ ! -L "$stage" ] &&
                [ "$(realpath -- "$stage")" = "$uploads_real/$id" ] || exit 0
            rm -rf --one-file-system -- "$stage" &&
                [ ! -e "$stage" ] && [ ! -L "$stage" ] &&
                printf 'removed interrupted upload %s\n' "$id"
        )
    done
    return 0
}
