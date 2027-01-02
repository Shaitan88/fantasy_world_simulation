#!/usr/bin/env bash
# Run from the project root on the filesystem being measured.
set -euo pipefail
out=${1:?usage: bash benchmarks/v0.7.1/run_s8_large_base_linux.sh NEW_OUTPUT_DIRECTORY}
mkdir -- "$out"
out=$(realpath -- "$out")
work=$(mktemp -d "$out/wal.XXXXXX")
target=${CARGO_TARGET_DIR:-"$out/target"}
cargo build --manifest-path rust/Cargo.toml --locked --offline --release --target-dir "$target" --example s8_wal

wal="$target/release/examples/s8_wal"
frames=10000
seed=42
printf 'extras,seed,frames,segments,wal_bytes,hot_state_bytes,hot_index_bytes,build_us,build_peak_kib,base_bytes,entities,accounts,lots\n' > "$out/base-growth.csv"
printf 'extras,repeat,load_us,load_peak_kib\n' > "$out/base-load.csv"
printf 'extras,repeat,seed,frames,hot,replayed,skipped_bytes,open_us,open_peak_kib\n' > "$out/base-open.csv"
printf 'extras,seed,frames,verify_us,verify_peak_kib\n' > "$out/base-verify.csv"
printf 'extras,seed,frames,replayed,discarded_bytes,repair_us,repair_peak_kib\n' > "$out/base-repair.csv"

for extras in 0 250000; do
    db="$work/db-$extras"
    row=$("$wal" build "$db" "$frames" "$seed" "$extras")
    printf '%s,%s\n' "$extras" "$row" >> "$out/base-growth.csv"
    markers=("$db"/hot-*.ref)
    marker=${markers[0]}
    test "${#markers[@]}" -eq 1
    test -f "$marker"

    for repeat in 0 1 2 3 4 5 6 7; do
        row=$("$wal" snapshot "$db" "$frames" "$seed" "$extras")
        printf '%s,%s,%s\n' "$extras" "$repeat" "$row" >> "$out/base-load.csv"
        modes=(hot base)
        if (( repeat % 2 == 1 )); then
            modes=(base hot)
        fi
        for mode in "${modes[@]}"; do
            if [[ "$mode" == base && -f "$marker" ]]; then
                mv -- "$marker" "$marker.hidden"
            elif [[ "$mode" == hot && ! -f "$marker" ]]; then
                mv -- "$marker.hidden" "$marker"
            fi
            row=$("$wal" open "$db" "$frames" "$seed" "$extras")
            printf '%s,%s,%s\n' "$extras" "$repeat" "$row" >> "$out/base-open.csv"
        done
    done

    if [[ ! -f "$marker" ]]; then
        mv -- "$marker.hidden" "$marker"
    fi
    row=$("$wal" verify "$db" "$frames" "$seed" "$extras")
    printf '%s,%s\n' "$extras" "$row" >> "$out/base-verify.csv"

    if (( extras != 0 )); then
        active=$(find "$db" -maxdepth 1 -name 'wal-*.seg' | LC_ALL=C sort | tail -n 1)
        test -f "$active"
        bytes=$(stat -c %s -- "$active")
        printf 'DWE2REC1' >> "$active"
        sync -d -- "$active"
        row=$("$wal" repair "$db" "$frames" "$seed" "$extras")
        printf '%s,%s\n' "$extras" "$row" >> "$out/base-repair.csv"
        test "$(stat -c %s -- "$active")" -eq "$bytes"
        "$wal" open "$db" "$frames" "$seed" "$extras" > "$out/base-after-repair.csv"
    fi
done
