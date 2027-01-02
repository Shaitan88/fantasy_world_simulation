# Dark World Engine 2.0 — v0.7.8
Separate Rust technical engine; not a full simulator or a Python 1.x save upgrade.
v0.7.0 was accepted on native Windows 28.12.2026 (54 Rust tests each in debug/release,
47 Python tests, 8 demos; formatting advisory). v0.7.1 also passed native Windows acceptance: 61 Rust tests in each profile, 47 Python tests, 8 demos. 37 PASS, fmt advisory; both profile runs passed.

## Current v0.7.8 working tree

- Native Linux x86_64 is the development and acceptance target as of 2027-01-01.
  Windows MSVC results, including the stable and Rust 1.70.0 gates, are historical.
  [S1.1 report](docs/reports/v0.7.1_S1.1.md).
- S2a adds `composite::CompositePlan` and `Simulation::execute_composite` for
  the legacy-representable subset. Windows and Linux-musl passed 71 Rust tests
  per profile. Multi-action owner staging and local-ID resolution are planned
  for S2b/S2c. [S2 contract](docs/COMPOSITE_PLAN_S2.md), [S2a report](docs/reports/v0.7.1_S2a.md).
- Contract preparation uses explicit typed bases and a single settlement
  variant. [Windows acceptance and measurements](docs/reports/v0.7.1_windows_acceptance.md).
- S2b stages independent money, goods and agreement actions together and
  commits their touched-state deltas through one simulation receipt.
  Mixed economic receipts use DWE2SNAP v2. Legacy-only histories keep v1.
  [S2b report](docs/reports/v0.7.1_S2b.md), [snapshot v2](docs/SAVE_V2.md).
- S2c schedules a deadline or inspection watch against an obligation created
  in the same plan. DWE2SNAP v3 stores the local link and resolved effects.
  [S2c report](docs/reports/v0.7.1_S2c.md), [snapshot v3](docs/SAVE_V3.md).
- S2d verifies a secured loan with an actual principal transfer, a lien on a
  separate collateral asset, a title transfer, and a linked deadline in one
  receipt. [S2d report](docs/reports/v0.7.1_S2d.md), [snapshot v4](docs/SAVE_V4.md).
- S3a provides a Windows durable mode through `wal::DurableSimulation`.
  The store syncs journal frames before returning receipts and replays checked
  effects from its opening snapshot after restart.
  [WAL protocol](docs/WAL_S3.md), [Windows recovery report](docs/reports/v0.7.1_S3a.md).
- S3b rotates WAL segments, indexes receipts by revision and parent/child TxId,
  and replays the suffix after the newest valid checkpoint. Earlier generations
  remain available for recovery. [Segment protocol](docs/WAL_SEGMENTS_S3B.md),
  [S3b report](docs/reports/v0.7.1_S3b.md).
- S3c adds Windows hot checkpoints. A restart restores owner state and reads
  the WAL suffix. Archived receipts and full-history deduplication remain
  available. See the [storage contract](docs/WAL_S3C.md) and
  [S3c report](docs/reports/v0.7.1_S3c.md).

- S4 schedules economic intents from scoped projections with a shared worker
  pool and a single authoritative commit. On Windows the same intents can
  commit through WAL. [S4 contract](docs/ECONOMY_SCHEDULER_S4.md),
  [Windows worker sweep](docs/reports/v0.7.1_S4.md).

- S5 adds journaled economic definitions, account and warehouse lifecycle,
  designated successors, source restock, timed production and cargo loss/delay.
  [Lifecycle](docs/LIFECYCLE_S5.md), [definitions and production](docs/S5_DEFINITIONS_PRODUCTION.md),
  [Windows report](docs/reports/v0.7.1_S5_complete.md).

- S6 adds timed reserves, escrow, partial settlement, ownership shares,
  designated inheritance, changes of parties, guarantees and ranked enforcement.
  [Escrow](docs/S6_ESCROW.md), [rights and enforcement](docs/S6_RIGHTS.md),
  [Windows report](docs/reports/v0.7.1_S6_complete.md).

- S7 runs a two-settlement campaign with production, cargo, trade, public
  spending and migration. Standalone snapshots preserve cohorts and named
  membership. Overdue handling charges reduce port capacity until actual
  payments free credit. Linux WAL supports restarting after an interruption,
  including inside a campaign day. [S7 acceptance](docs/reports/v0.7.1_S7_complete_linux.md).

- S8 exercises deterministic economic contention and measures Linux WAL
  recovery with long histories. Run
  `bash benchmarks/v0.7.1/run_s8_linux.sh NEW_OUTPUT_DIRECTORY` from the
  project root on the filesystem being measured.
  [S8 measurements](docs/reports/v0.7.1_S8_linux.md).
  For mixed deals and paired small/large opening snapshots, see the
  [S8 mixed and large-base report](docs/reports/v0.7.1_S8_mixed_large_linux.md).
  To measure recovery phases and the checkpoint crossover, run
  `bash benchmarks/v0.7.1/run_s8_crossover_linux.sh NEW_OUTPUT_DIRECTORY`.
  [Crossover measurements](docs/reports/v0.7.1_S8_wal_crossover_linux.md).
  To compare base sizes and WAL tails, measure publication, and recover after
  a stopped writer, run
  `bash benchmarks/v0.7.1/run_s8_policy_linux.sh NEW_OUTPUT_DIRECTORY`.
  [WAL policy measurements](docs/reports/v0.7.1_S8_wal_policy_linux.md).
  For the 200,000-frame durability and memory-budget run, use
  `bash benchmarks/v0.7.8/run_s8_durability_linux.sh NEW_OUTPUT_DIRECTORY`.
  [Durability report](docs/reports/v0.7.8_S8_durability_linux.md).

Commit version labels and earlier Linux milestones are recorded in [CHANGELOG.md](CHANGELOG.md).

## Release 0.7.1
- Checked runtime leases, focused lint review, bounded optional profiling (scheduler, coordinator, checkpoint).
- Additional deterministic regression tests for mixed holds, valid-checksum snapshot mutations and profile parity.
- `python run_native_checks.py --full --python-reference --clippy --format-check`: native gate.
- `python run_profiles.py --quick`: small diagnostic run; omit `--quick` for repeated standard workloads.
- `python -m unittest test_profiles test_native_runner`: runner-only tests.
- See [S1 report](docs/STABILIZATION_S1.md), [stabilization plan](docs/STABILIZATION_PLAN.md),
  [S2 design](docs/COMPOSITE_PLAN_S2.md), [native checks](docs/NATIVE_CHECKS.md).
- Checkpoint schema v1 and its golden fixtures unchanged; no WAL durability or new gameplay.
- See the [original Windows acceptance](docs/NATIVE_ACCEPTANCE_V071.md) and [active roadmap](ROADMAP_ENGINE2.md).

## Release 0.7.0
R00+.7a: own binary DWE2SNAP v1, World/Agenda and economy checkpoint with complete current journals, restore into fresh runtime, bounds/version/checksum/semantic audit, exclusive new-file save/load, explicit Rust wire layout and Python adapter. Python interrupted/resumed bytes identical; Native fixture and continuation tests passed in later acceptance. [Format ADR](docs/SAVE_V1.md), [release report](docs/SAVE_RELEASE.md). Not durable WAL/recovery or streaming history.

## Previous release 0.6.6
R00+.6g: bootstrap-wide dedup, stronger journal/typed-watch and lifecycle audit, bounded due dispatcher, no duplicate replay journals, borrowed definition/asset iterators, streaming exchange link audit. Synthetic Python reference workload up to 35,000 commits and prior demos executed, native Rust deferred. [Audit and results](docs/AUDIT_ENGINE2.md), [save design](docs/SAVE_DESIGN.md). No gameplay or durable save format yet.

## Previous release 0.6.5
R00+.6f: exclusive Simulation owner, staged ECS lifecycle/component mutations and agenda completion, coordinated monetary/material/contract writes, typed deadline and inspection events, receipts and cross-domain audit. Python demo executed; native candidate and dedicated tests deferred. See [simulation ADR](docs/SIMULATION.md) and [release report](docs/SIMULATION_RELEASE.md). Expected-error atomicity, not durable recovery.

## Previous release 0.6.4
R00+.6e: two-party agreements with several monetary or material promises, actual atomic loan origination and fulfillment, partial payments/delivery, overdue history, rescheduling, waiver and uncollectible status, security links and observed loss, local and exact cross-link audits. Python demo executed; Rust candidate uncompiled and dedicated tests deferred. See [contracts ADR](docs/CONTRACTS.md), [release report](docs/CONTRACTS_RELEASE.md).

## Previous release 0.6.3
R00+.6d: unique item with one protected physical backing lot; separate owner, holder, use grant and lien; named item history, wear and loss tombstone; registered non-item titles; indexed current ownership and custody; local named-item sale, explicit broken material holds on forced physical loss. Python demonstration executed; native candidate uncompiled and dedicated tests deferred. See [property ADR](docs/PROPERTY.md), [release report](docs/PROPERTY_RELEASE.md).

## Previous release 0.6.2
R00+.6c: native money/material reservation books, hold/release/claim, opening-available preflight, partial use, non-reusable IDs, same-transaction claim matching, local delivery-versus-payment coordinator with dual revision validation and joint journal links. Python example executed; Rust candidate uncompiled and dedicated new tests deferred. See [reservation and exchange ADR](docs/EXCHANGE.md) and [release report](docs/EXCHANGE_RELEASE.md). Not a market, escrow agent, legal property or durable commit yet.

## Previous release 0.6.1
R00+.6b: material definitions, finite sources, fixed-point lot quantities, grade/provenance, mass & volume capacity, local movement, explicit loss, mass-conserving recipe transformations, staged atomic commit and audit. Python demo reconciles 120 kg; candidate Rust demo uncompiled, dedicated tests deferred. Monetary/material stores are separate; no atomic purchase, transport scheduling or renewable growth yet. See [material ADR](docs/MATERIALS.md), [release report](docs/MATERIALS_RELEASE.md).
 
## Previous release 0.6.0
First R00+.6a slice: multi-currency ledger, zero-initialized accounts with owners/controllers, explicit issue/destruction, paired debit/credit postings, deterministic atomic prepare/commit, no duplicate execution, replay/total-supply audit. Python demo executed; native demo/source uncompiled, dedicated tests deferred at user request. No material trading, debt, reservations or cross-domain atomicity yet. See [ledger ADR](docs/LEDGER.md) and [release report](docs/LEDGER_RELEASE.md).

## Previous release 0.5.0
Stable DAG waves, explicit candidate scopes, persistent worker pool and atomic expected-error sibling merge on a shared revision. World entity timestamps use Instant seconds; queue + world + ledger transaction still open. **47 Python reference tests passed**; 20k entities, 16 shards, state/wave traces match at 1/2/4/8 Python workers. Native Rust candidate uncompiled. [Scheduler ADR](docs/SCHEDULER.md), [release report](docs/SCHEDULER_RELEASE.md). Old save compatibility not required.

## Previous release 0.4.0
Added typed seconds and configurable civil calendar, deterministic agenda, recurring events, atomic queue batch preflight, ticket/revision check, bounded driver, idle jumps and causality checks. **37 Python reference tests passed**; 500-year synthetic agenda workload (195247 events, identical traces) and dense 100k-queue benchmark. Rust candidate uncompiled. See [Calendar/agenda ADR](docs/TIME_AGENDA.md), [release report](docs/TIME_RELEASE.md). Not yet integrated with World minute fields or full game mechanics.

## Previous release 0.3.0
Added stable versioned catalog, three optional typed component columns, required-component joins, scoped detached projections, access conflict checks and preflight mutation batches. **25 Python reference tests passed**; native candidate and CI not run. See [Component ADR](docs/COMPONENT_ACCESS.md) and [Release report](docs/COMPONENT_RELEASE.md). This is not a full ECS scheduler, save migration or gameplay release.

## Previous release 0.2.0
Added stable EntityId + WorldKey, persistent scoped reference, runtime instance+generation handles, slot recycling/tombstones, typed sparse column, spatial Presence and reverse index, optional unique legacy provenance, checked Money/People primitives. Eleven categories, not full domain models. Python reference: 15 tests, 100000 synthetic subject benchmark; Rust candidate uncompiled. Architecture details in [Entity/storage ADR](docs/ENTITY_STORAGE.md), actual measurements in [Release report](docs/ENTITY_RELEASE.md). Previous probe and bench preserved. No new gameplay mechanics.
 
## Start here
- [Audit (RU)](docs/AUDIT.md)
- [Architecture ADR (RU)](docs/ARCHITECTURE.md)
- [Migration](docs/MIGRATION.md)
- [Architecture roadmap (RU)](ROADMAP_ENGINE2.md)
- AGENTS.md — obligations for the next agent.
- benchmarks/ — raw baseline JSON, reusable timing harness, and synthetic reference results.
- reference/ — standalone deterministic reference, no non-standard Python packages.
- rust/ — dependency-free sample Rust crate, no unsafe; not current fantasy simulator.
- fixtures/reference_v1.json — independent golden transaction example. Rust tests encode its expected deals, RNG vectors and totals.

## Native Linux development and acceptance

From the project root:

```bash
cargo fetch --locked --manifest-path rust/Cargo.toml --target x86_64-unknown-linux-gnu
cargo +1.70.0 fetch --locked --manifest-path rust/Cargo.toml --target x86_64-unknown-linux-gnu
cargo test --manifest-path rust/Cargo.toml --offline --test s7_contract
python run_native_checks.py --full --python-reference --clippy --format-check
cargo +1.70.0 test --manifest-path rust/Cargo.toml --offline
cargo run --manifest-path rust/Cargo.toml --offline --release --example s7_campaign -- --trace
```

The fetch commands prime the dependency cache for each toolchain. The Linux
WAL uses an exclusive advisory lock and syncs files and directories when
publishing snapshots or journal segments. Use a local filesystem that honors
these operations. [Durability contract](docs/WAL_S3.md#linux-x86_64--s7).

## Historical Windows development and acceptance
From the extracted folder:
```powershell
cd reference
python -m unittest -v
python benchmark.py
python benchmark_entities.py
python benchmark_components.py
python benchmark_agenda.py --years 500
python benchmark_agenda_load.py --size 100000
python benchmark_scheduler.py --size 20000
python demo_ledger.py
python demo_materials.py
python demo_exchange.py
python demo_property.py
python demo_contracts.py
python demo_simulation.py
python demo_audit.py
python benchmark_simulation.py --cycles 5000
python demo_save.py
python benchmark_save.py --cycles 1000
cd ..
```
For a Rust-enabled environment:
```powershell
cargo fmt --manifest-path rust/Cargo.toml
cargo test --manifest-path rust/Cargo.toml
cargo run --release --manifest-path rust/Cargo.toml -- 100000 1
cargo run --release --manifest-path rust/Cargo.toml -- 100000 4
cargo run --release --manifest-path rust/Cargo.toml --bin entity_bench -- 100000
cargo run --release --manifest-path rust/Cargo.toml --bin component_bench -- 100000
cargo run --release --manifest-path rust/Cargo.toml --bin agenda_bench -- 100000
cargo run --release --manifest-path rust/Cargo.toml --bin scheduler_bench -- 20000
cargo run --manifest-path rust/Cargo.toml --bin ledger_demo
cargo run --manifest-path rust/Cargo.toml --bin materials_demo
cargo run --manifest-path rust/Cargo.toml --bin exchange_demo
cargo run --manifest-path rust/Cargo.toml --bin property_demo
cargo run --manifest-path rust/Cargo.toml --bin contracts_demo
cargo run --manifest-path rust/Cargo.toml --bin simulation_demo
cargo run --release --manifest-path rust/Cargo.toml --bin simulation_bench -- 5000
cargo run --manifest-path rust/Cargo.toml --bin save_demo
```
Benchmark the same candidate sizes on the same machine before drawing conclusions. Unverified Rust performance, no promises of speedup.
 
For profiling an actual legacy checkout, use path to specific extracted archive (not this project):
```powershell
python benchmarks/profile_legacy.py --legacy C:/projects/fantasy_world_simulation/v0.16.19 --width 6 --height 4 --kingdoms 3 --months 12 --output runs/legacy_24.json
```
Linux peak RSS included; Windows field null. This does not mutate the source. User-given legacy path is an example, not checked here. The harness relies on existing legacy API and must be retested with 0.16.19. 
