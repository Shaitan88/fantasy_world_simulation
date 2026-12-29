# S1 / v0.7.1 — implementation report (historical before native acceptance)

**Update 28.12.2026:** Windows v0.7.1 mandatory gate passed, 61 tests per profile, 47 Python, 8 demos, profiles 13/13 and 69/69. See NATIVE_ACCEPTANCE_V071.md. Remaining work: fmt, MSRV/Linux, broader diagnostic/fuzz scope, S2+. Original implementation-time statements below are historical.
28.12.2026. S0 baseline v0.7.0 passed on Windows: 54 Rust tests each debug/release,
47 Python tests, 8 demos, 37 of 38 runner steps PASS + 1 formatting advisory.
Clippy exit 0 with 20 library warnings (21 lib test including duplicates).
Native baseline scheduler 20k entities: 104.585 / 103.693 / 98.550 / 98.878 ms
(1/2/4/8 workers); ~1.06x at best. 7k/35k integrated commits:
282601 / 272690 commits/s on that host; not a complete world simulation.

## Delivered
- Central checked runtime lease allocation, relaxed CAS with no wrap and same return semantics.
- Reviewed independent ifs, map lookups, suspicious assignment and test ordering.
  No blanket lint suppression; large enum and signatures await evidence and S2 design.
- 18 bounded opt-in phase histograms (64 buckets each), count/sum/min/max and approximate
  p50/p95/p99 upper bounds. Scheduler planning/projection/dispatch/worker timings/merge/commit,
  Simulation prepare (agenda/world/economy), commit, audit, checkpoint encode/decode.
  Parent/child timings overlap; worker timings are sums, never wall time. No clocks read on
  plain engine API path and no profiling state in wire format. Counters track rows, jobs,
  proposals, commits and accepted/rejected transactions. Benchmark intent construction separately.
- 7 added Rust tests: 3 unit (histogram, 2 lease), 4 integration (scheduler profile parity,
  transaction/codec parity, checksummed 256-payload mutation corpus, mixed hold model).
  Mutation corpus allows valid altered snapshots: every accepted payload must audit and reencode exactly.
- Separate repeatable profile runner: warm-ups, plain vs diagnostic runs, 20k/100k entities,
  light/heavy draws, worker counts capped by detected logical processors by default, 1k/5k
  economic cycles, raw logs, JSON metrics/medians, timeout and ZIP. Speedup only on uninstrumented runs.
- S2 architecture draft, no composable transaction behavior implemented yet. Updated CI workflow for Windows/Linux acceptance and a separate Rust 1.70 job (not executed).

## Verified locally
47 Python reference tests, all 8 demos and 12 tool tests (8 previous runner + 4 profile parser) passed.
Rust compiler/cargo/rustfmt not present in authoring environment. Native source and tests not compiled;
no new Rust timings or new Clippy counts claimed. All prior checks must pass. Checkpoint v1 bytes unchanged.

## Open (not hidden)
Rustfmt full tree, native lint review, MSRV 1.70 execution and Linux CI; native S1 regression/profiles;
high-conflict and million-entity workloads, allocation counters/RSS/bytes copied/queue high-water,
I/O sync metrics when durable mode exists; broader resource-budget fuzzing and fault injection.
Large EconomicPrepared layout and long signatures deliberately not refactored without measurement.
S2 composition, S3 WAL/replay, S4 economic scheduler, S5/S6 lifecycle/legal rules and S7 domain slice still open.
Do not interpret v0.7.1 as an accepted production release.

## Windows gate
From extracted directory:
```powershell
python run_native_checks.py --full --python-reference --clippy --format-check
python run_profiles.py --quick
# after smoke passes, optional representative diagnostics:
python run_profiles.py --workers 1,2,4,8,12
```
Runner logs ZIP path at completion; keep native_check_logs and profile_runs archives separate.
Formatting is advisory until a native rustfmt-only pass (run cargo fmt --all from rust/ separately).
The new source is intentionally not claimed rustfmt-clean. No strict timing gate or promised speedup.
