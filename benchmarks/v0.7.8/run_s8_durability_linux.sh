#!/usr/bin/env bash
# Run from the project root on the filesystem being measured.
set -euo pipefail
out=${1:?usage: bash benchmarks/v0.7.8/run_s8_durability_linux.sh NEW_OUTPUT_DIR [EXISTING_100000_FRAME_FIXTURE]}
initial=${2:-}
mkdir -- "$out"
out=$(realpath -- "$out")
target=${CARGO_TARGET_DIR:-"$out/target"}
stage=$(mktemp -d "${S8_STAGE_DIR:-/tmp}/dwe-s8-durability.XXXXXX")
writer_pid=
cleanup() {
    if [[ -n "$writer_pid" ]]; then
        kill -KILL "$writer_pid" 2>/dev/null || true
        wait "$writer_pid" 2>/dev/null || true
    fi
}
trap cleanup EXIT

seed=42
entities=250000
frames=200000
tail=10000
online_kib=786432
archive_kib=1048576
cargo build --manifest-path rust/Cargo.toml --locked --offline --release --target-dir "$target" --example s8_wal
wal="$target/release/examples/s8_wal"

printf 'seed,frames,segments,wal_bytes,hot_state_bytes,hot_index_bytes,build_us,build_peak_kib,base_bytes,entities,accounts,lots\n' > "$out/fixture.csv"
if [[ -n "$initial" ]]; then
    cp -a -- "$initial" "$stage/db"
    "$wal" extend "$stage/db" "$frames" "$seed" "$entities" "$tail" >> "$out/fixture.csv"
else
    "$wal" build "$stage/db" "$frames" "$seed" "$entities" "$tail" >> "$out/fixture.csv"
fi
db="$out/db"
cp -a -- "$stage/db" "$db"
rm -r -- "$stage"
sync -f "$out"
echo 'Prepared 200000 durable frames'

printf -v marker '%s/hot-%020d.ref' "$db" "$((frames - tail))"
test -f "$marker"
for old in "$db"/hot-*.ref; do
    if [[ "$old" != "$marker" ]]; then
        mv -- "$old" "$old.hidden"
    fi
done
active=$(find "$db" -maxdepth 1 -name 'wal-*.seg' | LC_ALL=C sort | tail -n 1)
test -f "$active"
bytes=$(stat -c %s -- "$active")
printf 'online_kib,archive_kib,first_eligible_frames,interval_frames\n%s,%s,65000,%s\n' "$online_kib" "$archive_kib" "$tail" > "$out/budgets.csv"

donor=$(mktemp -d "$out/donor.XXXXXX")
cp -a --reflink=auto -- "$db/." "$donor/"
"$wal" frame "$donor" "$frames" "$seed" "$entities" "$tail" "$out/donor.frame"
frame_bytes=$(stat -c %s -- "$out/donor.frame")
test "$(stat -c %s -- "$donor/${active##*/}")" -eq "$((bytes + frame_bytes))"
rm -r -- "$donor"

printf 'mode,repeat,seed,frames,hot,replayed,skipped_bytes,open_us,open_peak_kib\n' > "$out/open.csv"
printf 'repeat,publish_us,before_rss_kib,publish_peak_kib,state_bytes,index_bytes\n' > "$out/publish.csv"
printf 'fault,mode,repeat,seed,frames,replayed,discarded_bytes,repair_us,repair_peak_kib\n' > "$out/repair.csv"
printf 'fault,exit_code,frame_bytes,complete_prefix_bytes,segment_before_bytes,segment_after_bytes\n' > "$out/faults.csv"
printf 'fault,mode,seed,frames,verify_us,verify_peak_kib\n' > "$out/verify.csv"

select_point() {
    local chosen=$1 mode=$2
    if [[ "$mode" == base && -f "$chosen" ]]; then
        mv -- "$chosen" "$chosen.hidden"
    elif [[ "$mode" == hot && ! -f "$chosen" ]]; then
        mv -- "$chosen.hidden" "$chosen"
    fi
}

for repeat in 0 1 2 3 4 5; do
    modes=(hot base)
    if (( repeat % 2 )); then modes=(base hot); fi
    for mode in "${modes[@]}"; do
        select_point "$marker" "$mode"
        row=$("$wal" open "$db" "$frames" "$seed" "$entities" "$tail")
        printf '%s,%s,%s\n' "$mode" "$repeat" "$row" >> "$out/open.csv"
    done
done
select_point "$marker" hot
echo 'Measured clean recovery'

for repeat in 0 1 2 3 4 5; do
    work=$(mktemp -d "$out/pub.XXXXXX")
    cp -a --reflink=auto -- "$db/." "$work/"
    row=$("$wal" publish "$work" "$frames" "$seed" "$entities" "$tail")
    printf '%s,%s\n' "$repeat" "$row" >> "$out/publish.csv"
    if (( repeat == 0 )); then
        "$wal" open "$work" "$frames" "$seed" "$entities" 0 > "$out/publish-reopen.csv"
    fi
    rm -r -- "$work"
done
echo 'Measured fresh publication at the head'

for fault in payload footer; do
    broken="$out/broken-$fault"
    cp -a --reflink=auto -- "$db" "$broken"
    if [[ "$fault" == payload ]]; then
        prefix=$((44 + (frame_bytes - 44 - 8) / 2))
    else
        prefix=$((frame_bytes - 4))
    fi
    "$wal" tear "$broken" "$frames" "$seed" "$entities" "$tail" "$fault" "$out/donor.frame" &
    writer_pid=$!
    for ((poll=0; poll<600; poll++)); do
        [[ -f "$broken/tear-ready" ]] && break
        kill -0 "$writer_pid"
        sleep 0.1
    done
    test -f "$broken/tear-ready"
    kill -KILL "$writer_pid"
    status=0
    wait "$writer_pid" || status=$?
    writer_pid=
    test "$status" -eq 137
    torn=$(stat -c %s -- "$broken/${active##*/}")
    test "$torn" -eq "$((bytes + prefix))"
    printf '%s,%s,%s,%s,%s,%s\n' "$fault" "$status" "$frame_bytes" "$prefix" "$bytes" "$torn" >> "$out/faults.csv"

    for repeat in 0 1 2 3 4 5; do
        modes=(hot base)
        if (( repeat % 2 )); then modes=(base hot); fi
        for mode in "${modes[@]}"; do
            work=$(mktemp -d "$out/repair.XXXXXX")
            cp -a --reflink=auto -- "$broken/." "$work/"
            select_point "$work/${marker##*/}" "$mode"
            expected_tail=0
            if [[ "$mode" == hot ]]; then expected_tail=$tail; fi
            row=$("$wal" repair "$work" "$frames" "$seed" "$entities" "$expected_tail" "$prefix")
            printf '%s,%s,%s,%s\n' "$fault" "$mode" "$repeat" "$row" >> "$out/repair.csv"
            test "$(stat -c %s -- "$work/${active##*/}")" -eq "$bytes"
            if (( repeat == 0 )) && [[ "$mode" == hot ]]; then
                row=$("$wal" verify "$work" "$frames" "$seed" "$entities" "$tail")
                printf '%s,%s,%s\n' "$fault" "$mode" "$row" >> "$out/verify.csv"
            fi
            rm -r -- "$work"
        done
    done
    echo "Measured recovery after SIGKILL inside $fault"
done

awk -F, -v max="$online_kib" 'FNR>1 && $9>max {bad=1} END{exit bad}' "$out/open.csv"
awk -F, -v max="$online_kib" 'FNR>1 && $4>max {bad=1} END{exit bad}' "$out/publish.csv"
awk -F, -v max="$online_kib" 'FNR>1 && $9>max {bad=1} END{exit bad}' "$out/repair.csv"
awk -F, -v max="$archive_kib" 'FNR>1 && $6>max {bad=1} END{exit bad}' "$out/verify.csv"
echo 'Resource budgets passed'
