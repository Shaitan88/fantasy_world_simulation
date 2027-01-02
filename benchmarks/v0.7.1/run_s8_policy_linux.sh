#!/usr/bin/env bash
# Run from the repository root. The output directory must be new.
set -euo pipefail
out=${1:?usage: bash benchmarks/v0.7.1/run_s8_policy_linux.sh NEW_OUTPUT_DIRECTORY}
mkdir -- "$out"
out=$(realpath -- "$out")
target=${CARGO_TARGET_DIR:-"$out/target"}
stage=$(mktemp -d "${S8_STAGE_DIR:-/tmp}/dwe-s8-policy.XXXXXX")
writer_pid=
cleanup() {
    if [[ -n "$writer_pid" ]]; then
        kill -KILL "$writer_pid" 2>/dev/null || true
        wait "$writer_pid" 2>/dev/null || true
    fi
}
trap cleanup EXIT
printf 'Fixture staging: %s\n' "$stage"

cargo build --manifest-path rust/Cargo.toml --locked --offline --release --target-dir "$target" --example s8_wal
wal="$target/release/examples/s8_wal"
seed=42
mkdir "$out/medium" "$out/large"
"$wal" matrix "$stage/medium" 32000 "$seed" 50000 "$out/medium" 6000 14000 22000 32000
"$wal" matrix "$stage/large" 100000 "$seed" 250000 "$out/large" 32000 45000 55000 65000 100000
sync -f "$out"
rm -r -- "$stage"

printf 'extras,tail,repeat,seed,frames,hot,replayed,skipped_bytes,open_us,open_peak_kib\n' > "$out/open.csv"
printf 'extras,frames,repeat,publish_us,before_rss_kib,publish_peak_kib,state_bytes,index_bytes\n' > "$out/publish.csv"
printf 'extras,tail,repeat,seed,frames,replayed,discarded_bytes,repair_us,repair_peak_kib\n' > "$out/repair.csv"
printf 'extras,base_bytes,fixture_wal_frames\n' > "$out/fixtures.csv"

select_point() {
    local db=$1 frames=$2 mode=$3 visible marker
    for visible in "$db"/hot-*.ref; do
        if [[ -f "$visible" ]]; then
            mv -- "$visible" "$visible.hidden"
        fi
    done
    if (( mode != 0 )); then
        printf -v marker '%s/hot-%020d.ref' "$db" "$((frames - mode))"
        mv -- "$marker.hidden" "$marker"
    fi
}

measure_shape() {
    local root=$1 extras=$2
    shift 2
    local frames db repeat row offset tail
    for frames in "$@"; do
        db="$root/$frames"
        tails=(0 128)
        if (( frames > 10000 )); then
            tails+=(10000)
        fi
        for repeat in 0 1 2 3 4 5; do
            for (( offset=0; offset<${#tails[@]}; offset++ )); do
                tail=${tails[$(((repeat + offset) % ${#tails[@]}))]}
                select_point "$db" "$frames" "$tail"
                row=$("$wal" open "$db" "$frames" "$seed" "$extras" "$tail")
                printf '%s,%s,%s,%s\n' "$extras" "$tail" "$repeat" "$row" >> "$out/open.csv"
            done
        done
        echo "Measured $extras additional entities, $frames frames"
    done
}

measure_publish() {
    local db=$1 extras=$2 frames=$3
    local repeat work row
    select_point "$db" "$frames" 128
    printf '%s,%s,%s\n' "$extras" "$(stat -c %s -- "$db/base.snap")" "$frames" >> "$out/fixtures.csv"
    for repeat in 0 1 2 3 4 5; do
        work=$(mktemp -d "$out/pub.XXXXXX")
        cp -a --reflink=auto -- "$db/." "$work/"
        row=$("$wal" publish "$work" "$frames" "$seed" "$extras" 128)
        printf '%s,%s,%s,%s\n' "$extras" "$frames" "$repeat" "$row" >> "$out/publish.csv"
        if (( repeat == 0 )); then
            "$wal" open "$work" "$frames" "$seed" "$extras" 0 > "$out/publish-reopen-$extras-$frames.csv"
        fi
        rm -r -- "$work"
    done
    echo "Measured checkpoint publication for $extras additional entities"
}

measure_shape "$out/medium" 50000 6000 14000 22000 32000
measure_shape "$out/large" 250000 45000 55000 65000 100000
measure_publish "$out/medium/32000" 50000 32000
measure_publish "$out/large/32000" 250000 32000
measure_publish "$out/large/100000" 250000 100000

db="$out/large/100000"
broken="$out/crash-fixture"
cp -a --reflink=auto -- "$db" "$broken"
active=$(find "$broken" -maxdepth 1 -name 'wal-*.seg' | LC_ALL=C sort | tail -n 1)
bytes=$(stat -c %s -- "$active")
"$wal" tear "$broken" 100000 "$seed" 250000 128 &
writer_pid=$!
for (( poll=0; poll<600; poll++ )); do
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
test "$(stat -c %s -- "$active")" -eq "$((bytes + 8))"
printf 'writer_exit=%s\nbytes_before=%s\nbytes_after_tear=%s\n' "$status" "$bytes" "$((bytes + 8))" > "$out/crash-evidence.txt"

tails=(0 128 10000)
for repeat in 0 1 2 3 4 5; do
    for offset in 0 1 2; do
        tail=${tails[$(((repeat + offset) % 3))]}
        work=$(mktemp -d "$out/repair.XXXXXX")
        cp -a --reflink=auto -- "$broken/." "$work/"
        select_point "$work" 100000 "$tail"
        row=$("$wal" repair "$work" 100000 "$seed" 250000 "$tail")
        printf '250000,%s,%s,%s\n' "$tail" "$repeat" "$row" >> "$out/repair.csv"
        test "$(stat -c %s -- "$work/${active##*/}")" -eq "$bytes"
        if (( repeat == 0 )); then
            "$wal" open "$work" 100000 "$seed" 250000 "$tail" > "$out/repair-reopen-$tail.csv"
        fi
        rm -r -- "$work"
    done
done
echo 'Measured recovery after SIGKILL'
