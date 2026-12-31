# Counter-driven utilization over the last minute, sampled only by existing status/health requests.
# Monotonic uptime, boot ID, total/idle jiffies, CPU count. Exclude guest fields already included in user/nice.
cpu_sample() {
    read -r up rest < /proc/uptime || return 1
    boot=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null) || return 1
    ticks=$(awk '/^cpu /{ total=0; for(i=2;i<=9;i++) total+=$i; printf "%.0f %.0f\n", total, $5+$6; exit }' /proc/stat) || return 1
    [ -n "$ticks" ] || return 1
    printf '%s %s %s %s\n' "$up" "$boot" "$ticks" "$(nproc)"
}

# Per-machine bounded history. Two real counter readings are required. No fabricated zero, no load-average substitution.
# Interpolate only a close (<=10s) bracket at the 60s cutoff; otherwise report the actual shorter observed window.
cpu_record() (
    history=$1; shift
    [ "$#" -eq 5 ] || exit 0
    umask 077
    flock -w 1 9 || exit 0
    [ -f "$history" ] || : > "$history"
    new=$history.new.$$
    awk -v t="$1" -v boot="$2" -v total="$3" -v idle="$4" -v threads="$5" -v file="$new" '
        function valid(t,b,a,i,n) { return t ~ /^[0-9]+([.][0-9]+)?$/ && b ~ /^[a-fA-F0-9-]+$/ && a ~ /^[0-9]+$/ && i ~ /^[0-9]+$/ && n ~ /^[0-9]+$/ && n>0 && a>=i }
        function append(t,a,i) { ts[++n]=t+0; all[n]=a+0; rest[n]=i+0 }
        BEGIN { if(!valid(t,boot,total,idle,threads)) exit 1 }
        NF==5 && valid($1,$2,$3,$4,$5) && $2==boot && $5==threads {
            if(n && ($1<=ts[n] || $3<all[n] || $4<rest[n] || $4-rest[n]>$3-all[n])) n=0
            append($1,$3,$4)
        }
        END {
            if(!valid(t,boot,total,idle,threads)) exit 1
            if(n && (t<ts[n] || total<all[n] || idle<rest[n] || idle-rest[n]>total-all[n])) n=0
            if(!n || t-ts[n]>=1) append(t,total,idle)
            # Always keep at most 64 readings, including the sample just before the cutoff.
            cut=ts[n]-60; start=1
            while(start<n && ts[start+1]<=cut) start++
            if(n-start>63) start=n-63
            for(i=start;i<=n;i++) printf "%.2f %s %.0f %.0f %d\n",ts[i],boot,all[i],rest[i],threads > file
            # No stale sample: at most one second old because every call tries to append.
            if(n<=start || t-ts[n]>2 || ts[n]-ts[start]<1) exit 0
            base=start; when=ts[base]; a=all[base]; b=rest[base]
            if(when<cut) {
                nexti=base+1
                if(ts[nexti]-when<=10) { frac=(cut-when)/(ts[nexti]-when); a+=(all[nexti]-a)*frac; b+=(rest[nexti]-b)*frac; when=cut }
                else { when=ts[nexti]; a=all[nexti]; b=rest[nexti] }
            }
            elapsed=ts[n]-when; da=all[n]-a; di=rest[n]-b
            if(elapsed>=1 && elapsed<=60.01 && da>0 && di>=0 && di<=da) printf "%.3f %.2f\n", threads*(1-di/da), elapsed
        }
    ' "$history" && mv "$new" "$history"
) 9> "$1.lock"
