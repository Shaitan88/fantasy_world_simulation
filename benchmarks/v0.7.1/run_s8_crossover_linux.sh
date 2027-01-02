#!/usr/bin/env bash
# Run from the project root on the filesystem being measured.
set -euo pipefail
out=${1:?usage: bash benchmarks/v0.7.1/run_s8_crossover_linux.sh NEW_OUTPUT_DIR [EXISTING_FIXTURE] [FIXTURE_FRAMES] [FRAME_COUNT ...]}
initial=${2:-}
anchor=${3:-10000}
lengths=(10000 30000 45000 60000 100000)
if (( $# > 3 )); then
    lengths=("${@:4}")
fi
mkdir -- "$out"
out=$(realpath -- "$out")
target=${CARGO_TARGET_DIR:-"$out/target"}
cargo build --manifest-path rust/Cargo.toml --locked --offline --release --target-dir "$target" --example s8_wal

wal="$target/release/examples/s8_wal"
db="$out/sweep-db"
seed=42
extras=250000
printf 'seed,frames,segments,wal_bytes,hot_state_bytes,hot_index_bytes,build_us,build_peak_kib,base_bytes,entities,accounts,lots\n' > "$out/growth.csv"
printf 'repeat,seed,frames,hot,replayed,skipped_bytes,open_us,open_peak_kib,lock_base_read_us,base_decode_us,base_index_us,hot_checkpoint_us,hot_index_checksum_us,hot_state_decode_us,hot_boundaries_us,scan_select_us,replay_us,audit_us,writer_ready_us\n' > "$out/phases.csv"
printf 'seed,frames,verify_us,verify_peak_kib\n' > "$out/verify.csv"

if [[ -n "$initial" ]]; then
    cp -a --reflink=auto -- "$initial" "$db"
else
    "$wal" build "$db" "$anchor" "$seed" "$extras" >> "$out/growth.csv"
fi

for frames in "${lengths[@]}"; do
    if (( frames != anchor )); then
        "$wal" extend "$db" "$frames" "$seed" "$extras" >> "$out/growth.csv"
    fi
    printf -v marker '%s/hot-%020d.ref' "$db" "$((frames - 128))"
    test -f "$marker"
    for old in "$db"/hot-*.ref; do
        if [[ "$old" != "$marker" ]]; then
            mv -- "$old" "$old.hidden"
        fi
    done
    if (( frames == 45000 )); then
        checkpoint=${marker%.ref}
        mkdir "$out/anchor-45000"
        cp --reflink=auto -- "$db/base.snap" "$db/wal.log" "$db"/wal-*.seg \
            "$marker" "$checkpoint.state" "$checkpoint.index" "$out/anchor-45000/"
    fi

    for repeat in 0 1 2 3 4 5; do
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
            row=$("$wal" profile "$db" "$frames" "$seed" "$extras")
            printf '%s,%s\n' "$repeat" "$row" >> "$out/phases.csv"
        done
    done
    if [[ ! -f "$marker" ]]; then
        mv -- "$marker.hidden" "$marker"
    fi
    echo "Measured $frames frames"
done

"$wal" verify "$db" "$frames" "$seed" "$extras" >> "$out/verify.csv"
