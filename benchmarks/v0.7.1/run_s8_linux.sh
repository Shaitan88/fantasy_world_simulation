#!/usr/bin/env bash
# Run from the project root. Supply a new directory on the filesystem being measured.
set -euo pipefail
out=${1:?usage: bash benchmarks/v0.7.1/run_s8_linux.sh NEW_OUTPUT_DIRECTORY}
mkdir -- "$out"
out=$(realpath -- "$out")
work=$(mktemp -d "$out/wal.XXXXXX")
target="$out/target"
cargo build --manifest-path rust/Cargo.toml --locked --offline --release \
    --target-dir "$target" --example economy_scheduler --example s8_wal

"$target/release/examples/economy_scheduler" --s8 > "$out/scheduler.csv"
wal="$target/release/examples/s8_wal"
printf 'seed,frames,segments,wal_bytes,hot_state_bytes,hot_index_bytes,build_us,build_peak_kib\n' > "$out/wal-growth.csv"
printf 'repeat,seed,frames,hot,replayed,skipped_bytes,open_us,open_peak_kib\n' > "$out/wal-open.csv"
printf 'seed,frames,verify_us,verify_peak_kib\n' > "$out/wal-verify.csv"
printf 'seed,frames,replayed,discarded_bytes,repair_us,repair_peak_kib\n' > "$out/wal-repair.csv"

for frames in 1000 10000 100000; do
    db="$work/db-$frames"
    "$wal" build "$db" "$frames" 42 >> "$out/wal-growth.csv"
    markers=("$db"/hot-*.ref)
    marker=${markers[0]}
    test "${#markers[@]}" -eq 1
    test -f "$marker"

    for repeat in 0 1 2 3 4 5 6 7; do
        if (( repeat % 2 == 0 )); then
            modes=(hot base)
        else
            modes=(base hot)
        fi
        for mode in "${modes[@]}"; do
            if [[ "$mode" == base && -f "$marker" ]]; then
                mv -- "$marker" "$marker.hidden"
            elif [[ "$mode" == hot && ! -f "$marker" ]]; then
                mv -- "$marker.hidden" "$marker"
            fi
            row=$("$wal" open "$db" "$frames" 42)
            printf '%s,%s\n' "$repeat" "$row" >> "$out/wal-open.csv"
        done
    done

    if [[ ! -f "$marker" ]]; then
        mv -- "$marker.hidden" "$marker"
    fi
    "$wal" verify "$db" "$frames" 42 >> "$out/wal-verify.csv"
    if (( frames == 100000 )); then
        active=$(find "$db" -maxdepth 1 -name 'wal-*.seg' | LC_ALL=C sort | tail -n 1)
        test -f "$active"
        printf 'DWE2REC1' >> "$active"
        sync -d -- "$active"
        "$wal" repair "$db" "$frames" 42 >> "$out/wal-repair.csv"
        "$wal" open "$db" "$frames" 42 > "$out/wal-after-repair.csv"
    fi
done
