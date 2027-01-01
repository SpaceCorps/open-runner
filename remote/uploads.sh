# Read-only stage receipts. No timeout guesses, unlink, signals or cleanup.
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
    for stage in "$root"/uploads/*/; do
        stage=${stage%/}
        [ -d "$stage" ] && [ ! -L "$stage" ] || continue
        id=${stage##*/}
        case "$id" in ''|*[!0-9a-f-]*) continue ;; esac
        reading=$(upload_state "$id") || continue
        printf 'upload %s %s\n' "$id" "$reading"
    done
    # Complete extraction but no scheduler state yet. This isn't an admission.
    for job in "$root"/jobs/*/; do
        job=${job%/}
        [ -d "$job" ] && [ ! -L "$job" ] && [ -f "$job/source-complete" ] &&
            [ ! -L "$job/source-complete" ] && [ ! -e "$job/state" ] || continue
        id=${job##*/}
        case "$id" in ''|*[!0-9a-f-]*) continue ;; esac
        printf 'upload %s received\n' "$id"
    done
}
