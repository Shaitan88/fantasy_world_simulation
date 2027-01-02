# Navigation for future agents (v0.7.8)

## S8 Linux scale workloads

- `examples/economy_scheduler.rs --s8` exercises independent transfers,
  eight contended account pairs and a single contended pair across different
  seeds, worker counts and input orders. It compares traces and canonical
  snapshots and checks balances against a sequential reference.
- `examples/s8_wal.rs` builds a history of real transfers, measures recovery
  with Linux `VmHWM`, verifies the full archive and tests a torn final frame.
  `benchmarks/v0.7.1/run_s8_linux.sh` runs the matrix and keeps its artifacts.
- `tests/s8_mixed_contract.rs` exercises 64 independent trading sites.
  At each site, four plans compete for cash, a source lot and the same title.
  The suite compares canonical snapshots and traces across seeds and worker
  counts and checks both accepted transfers and rollback of rejected plans.
- `examples/support/s8_opening.rs` builds the paired control and large
  opening snapshots. `benchmarks/v0.7.1/run_s8_large_base_linux.sh` measures
  standalone loading, base replay and hot recovery for the same WAL workload.
- `wal::DurableSimulation::open_profiled` runs normal recovery with phase
  timings. `OpenTimings` includes disjoint top-level phases and nested hot
  checkpoint timings. `benchmarks/v0.7.1/run_s8_crossover_linux.sh` compares
  replay and hot recovery while extending the same large database.
- `benchmarks/v0.7.1/run_s8_policy_linux.sh` compares base sizes and WAL tails
  using plain recovery. The `s8_wal` example prepares the paired fixtures,
  measures a fresh checkpoint publication with a reset Linux VmHWM and
  injects a synced partial frame before the driver kills the writer.
- `benchmarks/v0.7.8/run_s8_durability_linux.sh` checks the operational
  RSS budgets at 200,000 frames. It creates a complete donor frame through
  the normal commit API, then tests durable prefixes ending inside the
  payload and footer in fresh copies.

## S7 settlement campaign

- `population.rs` tracks cohort counts and named membership. `world.rs` integrates
  demographic edits with structural transactions and audits.
- `settlements::opening` creates the two-settlement scenario. `play_day` performs
  production, shipments, trade, budget settlement, consumption and migration.
  `settlements::reconcile` independently reconstructs balances, mass and headcounts
  from opening values and daily flows, including the port capacity allowed by
  overdue debt and actual tax receipts.
- `save.rs` and `save_wire.rs` carry the cohort registry in DWE2SNAP v9.
  `tests/s7_contract.rs` covers the campaign, snapshot continuation and population
  edits and WAL recovery on Linux and Windows. The market module tests
  a shipment drawn from multiple stock lots. `settlements::resume_durable_day`
  verifies the committed prefix of an interrupted day against WAL before
  applying the missing suffix. Its process-exit test is in `settlements/durable.rs`.
- `wal.rs` owns the writer lock and publication. Linux uses `rustix` for the
  lock and syncs directories after publishing files. `wal/tests.rs` drives
  interruption, cross-process exclusion, archive and recovery tests.
- `examples/s7_campaign.rs` emits timings or the daily CSV chronicle with `--trace`.
Read ENTITY_STORAGE.md before touching registry, MIGRATION.md before importing.
| File | Primary contract |
|---|---|
| rust/src/entity.rs | EntityId, WorldKey, EntityRef, Handle, Kind, Record, Registry: stable ID, slot generation, active-kind index, lifecycle validation |
| rust/src/storage.rs | Column<T>: row/get/insert_new/replace/remove/iter/validate; sparse slot -> dense row, swap-remove |
| rust/src/origin.rs | LegacyOrigin, Origins: preflight/bind/get/lookup/iter/validate, immutable cold provenance |
| rust/src/world.rs | World sovereign mutation API: spawn/relocate/retire/bind_origin; record/reference/resolve_ref/handle/resolve/presence/residents/within_province/of_kind/validate |
| rust/src/units.rs | Money/People compatible within type, checked arithmetic, no ledger |
| rust/src/lib.rs | previous deterministic intent/commit probe, mix/draw/propose/clear and previous tests; module declarations |
| rust/src/main.rs | previous single-market probe benchmark |
| rust/src/bin/entity_bench.rs | same logical synthetic entity workload as Python; run --bin entity_bench |
| rust/tests/entity_contract.rs | native lifecycle, negative operations, world isolation, provenance, churn, units, shared reads |
| reference/entities.py | executable independent reference for identity/sparse store/index/provenance |
| reference/test_entities.py | actual runnable lifecycle and boundary tests |
| reference/benchmark_entities.py | three synthetic workloads, scan/index equality |
| reference/kernel.py/test_kernel.py | prior deterministic intent/queue/DAG contracts |
| fixtures/entity_lifecycle_v1.json | golden canonical lifecycle projection (no handles) |
| benchmarks/entity_reference.json | current real Python-only measurements |
| .github/workflows/probe.yml | prospective Linux/Windows CI; not run here |

| rust/src/components.rs | ComponentId, Descriptor, Lifecycle, CATALOG, Value.valid, AccessPlan.new/conflicts, Snapshot.rows/get/vitality/durability/classification/revision, Change.id, Mutation, Row.projected_count |
| rust/src/world.rs (extension) | value, count_component, candidates, snapshot, commit_components, validate_optional; owner-only selective join, ordered preflight, lifecycle cleanup |
| rust/src/bin/component_bench.rs | unexecuted native analogue of synthetic projection/commit workload |
| rust/tests/component_contract.rs | five integration tests for catalog, projection, invalid batch, stale/lifecycle, detached thread read |
| reference/components.py | ComponentId, Descriptor, valid, AccessPlan, Snapshot, Mutation, ComponentWorld._value/_size/_candidates/snapshot/commit_components/retire/validate/canonical |
| reference/test_components.py | 10 reference tests including 500 randomized operations checked against independent model |
| reference/benchmark_components.py | selective join vs full projection+filter; five repetitions |
| benchmarks/components_reference.json | Python actual data |
| benchmarks/components_tests.log | Python actual test transcript |
| docs/COMPONENT_ACCESS.md | architecture ADR, tradeoffs, outstanding scheduler requirements |
| docs/COMPONENT_RELEASE.md | verification status, scope and measured timings |

| rust/src/time.rs | Instant.new/seconds/checked_add/elapsed_since, Span.new/seconds/days, Calendar.new/months/days_in_month/days_before_year/to_instant/from_instant/add_months; Month/Leap/Date/TimeError |
| rust/src/timeline.rs | EventKey, EventSpec, EventKind, Repeat, Event.order, Edit.key, Ticket.event, Disposition, Progress, Agenda.new/now/revision/pending_count/used_count/pending/edit/peek_due/finish/advance_idle/run_until/validate; helpers next_revision/validate_spec/check_new/insert/remove/preflight/apply/recurrence |
| rust/tests/time_contract.rs | seven native time/agenda integration tests (unexecuted) |
| rust/src/bin/agenda_bench.rs | native dense queue benchmark (unexecuted) |
| reference/simtime.py | integer, Instant/Span, Month/Leap/Date, Calendar.days_in_month/_days_before_year/to_instant/from_instant/add_months |
| reference/agenda.py | EventKey/Kind/Spec/Repeat/Event, Schedule/Cancel/Reschedule/Ticket/Disposition/Progress, Agenda.edit/peek_due/finish/advance_idle/run_until/validate plus heap/preflight helpers |
| reference/test_agenda.py | 12 new tests, random calendar/queue model checks |
| reference/benchmark_agenda.py | synthetic multiscale 500-year workload, trace digest comparison |
| reference/benchmark_agenda_load.py | dense queue, cancellation and rescheduling |
| benchmarks/agenda_reference.json, agenda_load_reference.json, agenda_tests.log | actual Python measurements/test transcript |
| docs/TIME_AGENDA.md, TIME_RELEASE.md | ADR, methodology, actual results and debt |

| rust/src/scheduler.rs | TaskId, Handler, Task, ScheduleError, plan_waves, Pool.new/execute/drop, Scheduler.new/workers/run, WaveReport, RunFailure; stable waves, persistent pool, merge |
| rust/src/components.rs extension | Scope.entities/overlaps, Snapshot.at, explicit candidate domain |
| rust/src/world.rs extension | now/advance_time, validate_scope/snapshot_scoped/commit_wave, single-batch delegation; typed second-based entity times |
| rust/tests/scheduler_contract.rs | eight native tests, not executed |
| rust/src/bin/scheduler_bench.rs | native 1/2/4/8 worker benchmark candidate |
| reference/scheduler.py | Task, plan_waves, Scheduler.run/close, WaveReport, RunFailure; ThreadPoolExecutor reference |
| reference/components.py extension | Scope, ComponentWorld.validate_scope/snapshot/commit_wave, typed Snapshot.at |
| reference/test_scheduler.py | 10 tests, concurrent handlers, worker invariance, failed-wave atomicity, time |
| reference/benchmark_scheduler.py | 20k synthetic entities, 16 shards, 4 worker sizes; state and trace hashes |
| benchmarks/scheduler_reference.json, scheduler_tests.log | actual timings and reference test transcript |
| fixtures/entity_lifecycle_v2.json | second-based illustrative lifecycle fixture; v1 historical |
| docs/SCHEDULER.md, SCHEDULER_RELEASE.md | new ADR and release report |
| docs/MIGRATION.md | updated decision: no old save compatibility requirement |

| rust/src/ledger.rs | CurrencyId/AccountId/TxId, Currency, Account, Reason, Leg, Transaction, Authorized, Endpoint/Side/Posting, JournalTransaction/Batch, Basis/LedgerView/Prepared, Flow.add/finish, Ledger.new/revision/at/basis/snapshot/balance/supply/journal/register_currency/open_account/prepare/commit/execute/audit plus helpers next_revision/check_basis/valid_code/account/postings |
| reference/ledger.py | same financial contracts, Ledger._id/_postings/prepare/commit/execute/audit, immutable view and journal |
| rust/src/bin/ledger_demo.rs / reference/demo_ledger.py | equivalent executable example (Python executed, Rust not executed) |
| benchmarks/ledger_demo.log | actual Python example output |
| docs/LEDGER.md / LEDGER_RELEASE.md | monetary ADR, audit scope, future verification matrix and implementation choices |

| rust/src/materials.rs | ResourceId/ContainerId/LotId/SourceId/RecipeId, Unit, Resource, Container, Load.add/sub, Source, Quantity, Recipe, Origin, Lot, Draw, Loss, Operation, Transaction, JournalBatch, Basis/View/Prepared/Stage; Store.new/revision/at/basis/snapshot/lot/load/reserve/journal/lost_mass/register_resource/register_container/register_source/register_recipe/prepare/commit/execute/audit, helpers physical/key/recipe_mass/container/approve/draw/create/operation |
| reference/materials.py | same material reference and checked integer conservation, staged local transforms |
| rust/src/bin/materials_demo.rs, reference/demo_materials.py | equivalent material demos, Rust unexecuted |
| benchmarks/materials_demo.log | actual demonstration output |
| docs/MATERIALS.md / MATERIALS_RELEASE.md | material ADR and release report, verification obligations |

| rust/src/holds.rs | ReservationId, Reservation, HoldError, Book.get/total/reservations/hold/reduce/finish/apply/audit, Stage, Delta, add; internal sparse reservation accounting |
| rust/src/ledger.rs (extension) | Hold/Release/Claim legs, Ledger.available/reservation/world, postings skip encumbrances, prepare claim matching, validate_prepared/apply_prepared, journal joint marker |
| rust/src/materials.rs (extension) | Hold/Release/Claim operations, Store.available/reservation/world, per-tx actual draws, validate_prepared/apply_prepared, joint marker |
| rust/src/exchange.rs | Prepared (opaque), Receipt, Error, prepare/commit/audit_links, Trade.intents; same world, same TxId+actor, dual preflight and exclusive commit |
| reference/holds.py, exchange.py | corresponding trusted Python Book/Stage/Delta and joint coordinator, Trade.intents |
| reference/demo_exchange.py, rust/src/bin/exchange_demo.rs | executable paired exchange scenario, Python executed, Rust uncompiled |
| benchmarks/exchange_demo.log | real Python demonstration transcript |
| docs/EXCHANGE.md, EXCHANGE_RELEASE.md | new contract, results, limitations and acceptance obligations |

| rust/src/property.rs | ItemId, AssetId/Kind, Title, ItemData, Retirement, Asset, Action, PropertyError, Book.asset/item_for_lot/assets/owned/held/active/insert/stage/transfer/legal/apply/audit plus authorization/index helpers |
| rust/src/materials.rs (extension) | Property/Individualize/MoveItem/DestroyItem/ForcedLoss/BrokenHold, protected draw vs draw_raw, staged property changes, Store.asset/owned/held/item_for_lot, snapshot and audit |
| rust/src/ledger.rs (extension) | Ledger.account_definition read-only lookup |
| rust/src/exchange.rs (extension) | ItemSale.prepare checks account owners and item title, optional delivery and reserved payment |
| reference/property.py, materials.py, exchange.py | corresponding trusted reference, state/journal and conservation |
| reference/demo_property.py, rust/src/bin/property_demo.rs | named item/title/forced loss example; Python executed, native uncompiled |
| benchmarks/property_demo.log | real Python transcript |
| docs/PROPERTY.md, PROPERTY_RELEASE.md | title/custody ADR, demo and limitations |

| rust/src/contracts.rs | AgreementId/ObligationId, Terms, Agreement/Promise/Obligation/Status, Security/Pledge, Action, Command, Evidence, Entry, Basis/View/Book/Prepared, Book.new/basis/snapshot/overdue/pledged_to/stage/apply/audit, PrepareBases, prepare_with_bases, legacy prepare, commit/audit_links, security_amount/money_intent/goods_intent |
| rust/src/ledger.rs and materials.rs (extension) | contract marker, crate-private basis validation, account/currency/resource/container lookups; replay preserves marker |
| reference/contracts.py | equivalent trusted Python contract state, settlement and audit |
| reference/demo_contracts.py, rust/src/bin/contracts_demo.rs | loan, partial payment, delivery, breach, waiver and status example (Python executed, Rust uncompiled) |
| benchmarks/contracts_demo.log | real Python transcript |
| docs/CONTRACTS.md, CONTRACTS_RELEASE.md | ADR, actual results and acceptance obligations |

| rust/src/simulation.rs | Simulation.new/basis/key/now/world/agenda/money/goods/contracts/watch/journal/revisions/prepare/commit/execute/audit, Plan, Mode, Cause, Economy, ComponentBatch, QueueIntent, Watch, Revisions, Receipt, Entry, Prepared, validation helpers known/active/approvals/check_money/check_goods/check_contract/due_for/auto_action/audit_references |
| rust/src/world.rs, entity.rs | Structural, StructuralError, PreparedWorld, prepare_wave/apply_components/prepare_event/validate_event/apply_event, Registry.preview_spawn |
| rust/src/timeline.rs | ContractDeadline/ContractInspect kinds, get, PreparedAgenda, prepare_finish/prepare_idle/validate_prepared/apply_prepared |
| rust/src/contracts.rs, ledger.rs | crate-private validate_prepared/apply_prepared/security_amount; immutable account_definitions/currency_definitions |
| reference/simulation.py, components.py, agenda.py, contracts.py | trusted corresponding owner and staged prepare/apply APIs |
| reference/demo_simulation.py, rust/src/bin/simulation_demo.rs | integrated example (Python executed, Rust smaller and uncompiled) |
| benchmarks/simulation_demo.log | real Python transcript |
| docs/SIMULATION.md, SIMULATION_RELEASE.md | design, constraints, demonstration results, next acceptance tasks |

| rust/src/simulation.rs, reference/simulation.py (extension) | DueProgress/run_due, audit_watch/audit_bootstrap, stronger order/creation/retirement/contract evidence metadata; owner-wide TxId dedup |
| rust/src/ledger.rs, materials.rs, contracts.rs, property.rs and corresponding reference modules | has_transaction, definition/asset iterators, apply_state(record) private scratch-replay optimization |
| rust/src/exchange.rs, reference/exchange.py | streaming joint-batch link audit |
| reference/demo_audit.py | adversarial audit demonstration |
| reference/benchmark_simulation.py, rust/src/bin/simulation_bench.rs | reproducible 7-event/cycle workload, Python measured, Rust uncompiled |
| benchmarks/simulation_{before,after}_*.jsonl, simulation_memory_*.json, simulation_summary.json, audit_demo.log | measured results and actual outputs |
| docs/AUDIT_ENGINE2.md, SAVE_DESIGN.md | audit findings, limitations, planned persistent-state architecture |

| rust/src/checkpoint.rs | persistent DTO EntityRow/WorldState/AgendaState/MoneyState/GoodsState/Checkpoint; no handles/basis |
| rust/src/save.rs | Error, Writer/Reader, Wire trait primitives, envelope/checksum, encode/decode/save_new/load |
| rust/src/save_wire.rs | frozen v1 explicit tags and field order for all persisted Rust types |
| rust/src/entity.rs, world.rs, timeline.rs | Registry.next_id/restore_record, World.checkpoint/restore, Agenda.checkpoint/restore; new runtime leases/indices |
| rust/src/ledger.rs, materials.rs, contracts.rs, simulation.rs | checkpoint/restore, owner replay and integrated audit (not World/Agenda full history replay) |
| reference/save_wire.py, save.py | matching explicit adapter, checkpoint, restore_world/agenda/money/goods/restore, encode/decode/save_new/load |
| reference/demo_save.py, rust/src/bin/save_demo.rs | checkpoint continuation, invalid files, fixture byte equality candidate |
| fixtures/checkpoint_v1_{mid,final,item}.bin | Python-produced small fixture files, native acceptance pending |
| reference/benchmark_save.py, benchmarks/save_reference.json, save_demo.log | workload 7000 events and save/load measurements |
| docs/SAVE_V1.md, SAVE_RELEASE.md | format and limitations, actual demo results |

## Native acceptance supplement
- rust/tests/acceptance_r006.rs: ledger setup and independent money/material model, overflow/authority checks, canonical snapshot rollback and cross-owner capacity rejection.
- rust/tests/acceptance_scenarios.rs: subprocess test wrapper for existing Rust demos and bounded benchmarks.
- rust/tests/acceptance_snapshot.rs: fixture validation, corruption, exclusive file creation and load.
- run_checks.ps1: Note, Skip-Step and Run-Step collect per-command logs, summarize exit codes and ZIP artifacts on Windows.

### Native Windows run / hotfix r2
First native workloads confirmed (7k/35k integrated commits and scheduler on 1/2/4/8 workers); 47 Python tests and 8 demos confirmed. Full native acceptance blocked by two E0252 benchmark import collisions. Hotfix aliases std clock and adds two smoke tests; runner r2 separates compilation and tests, limits step time, records progress/abort. Current hotfix native execution pending. See docs/NATIVE_WINDOWS_RUN_20261228.md. All .6/.7 open semantics stay open.

### Runner r3 (28.12.2026)
Windows r2: three all-target cargo checks completed with no E0252; empty Process.ExitCode yielded false FAIL and prevented native test execution. Replace runner with Python subprocess, preserve Rust byte-for-byte, direct `python run_native_checks.py` or compatible PowerShell launcher. Eight runner regression tests passed locally. Full native acceptance still pending. See docs/NATIVE_WINDOWS_RUN_R2_20261228.md.


## v0.7.1 S1 additions
| File | Primary contract |
|---|---|
| rust/src/profile.rs | Phase, Stats::record/percentile_upper_ns, Profiler::stats/record/print; bounded histogram, no persistent state |
| rust/src/runtime_id.rs | next: checked relaxed CAS runtime instance allocator; no wrap |
| rust/src/scheduler.rs | run_profiled / run_inner; worker timing and stable merge, same commit semantics |
| rust/src/simulation.rs | prepare_inner / execute_profiled / audit_profiled; same exclusive commit as old APIs |
| rust/src/save.rs | encode_profiled / decode_profiled, checkpoint timing wrappers |
| run_profiles.py | parse_metrics, summarize, main: bounded subprocess profile runs, raw logs, medians |
| test_profiles.py | parser, missing metrics, median/speedup tests |
| docs/COMPOSITE_PLAN_S2.md | ordered transaction design, implemented S2a contract and future owner staging |

## v0.7.1 S2a

| File | Primary contract |
|---|---|
| rust/src/composite.rs | PlanId, OpId, typed local inputs, Action/Operation, CompositePlan::from_legacy/validate, ValidatedPlan::operations/into_legacy, Simulation::execute_composite |
| rust/tests/composite_contract.rs | stable topological order, limits, local output kinds and ancestry, scoped rejection, legacy receipts and checkpoint bytes |
| rust/examples/composite_validate.rs | repeatable release benchmark for validation of reverse-input chains with transitive local inputs |

## v0.7.1 S2b

| File | Primary contract |
|---|---|
| rust/src/composite.rs | Validated independent plans, Simulation::prepare_composite and execute_composite |
| rust/src/simulation.rs | IndependentEconomy, EconomicAction, opening-access checks, staged owner commit, composite audit |
| rust/src/ledger.rs, rust/src/materials.rs | Reference-based preparation for direct owner batches |
| rust/src/contracts.rs | IndependentWrites and staged contract journal revisions |
| rust/src/save.rs, rust/src/save_wire.rs | Content-selected DWE2SNAP v1/v2 envelope and composite economic intent tags |
| rust/tests/s2b_contract.rs | mixed commits, opening rules and conflicts, byte-level rollback and v2 continuation |
| rust/examples/composite_stage.rs | repeated single-threaded preflight with the same eight actions and two world sizes |

## v0.7.1 S2c

| File | Primary contract |
|---|---|
| rust/src/composite.rs | Lower a typed local contract-to-watch edge in validated graph order |
| rust/src/contracts.rs | created_promise maps a producer output slot to its obligation and deadline |
| rust/src/simulation.rs | WatchLink and audit of producer, queue effect and typed watch |
| rust/src/save.rs, rust/src/save_wire.rs | DWE2SNAP v3 for linked watch evidence, v1/v2 layout preserved |
| rust/tests/s2c_contract.rs | overdue observation after restore, rollback, causality and slot tampering |
| rust/examples/composite_deadline.rs | paired preflight timing and snapshot size with and without a linked deadline |

## v0.7.1 S2d

| File | Primary contract |
|---|---|
| rust/src/composite.rs | Action::SecuredLoan with an explicit material dependency and local obligation outputs |
| rust/src/simulation.rs | SecuredLoan normalization, loan/attachment revisions, last-step agenda preparation and audit links |
| rust/src/contracts.rs, rust/src/materials.rs | staging attachment from a newly opened obligation, Store proof of the lien and audit replay |
| rust/src/save.rs, rust/src/save_wire.rs | DWE2SNAP v4, secured-loan economic action tag, preserved v1–v3 |
| rust/tests/s2d_contract.rs | secured mixed deal, opening funds, mass, titles, rollback, restore and evidence tampering |
| rust/examples/secured_deal.rs | prepare, commit, rejected preparation, snapshot sizes and prepared layout for the secured deal |

## v0.7.1 S3a

| File | Primary contract |
|---|---|
| rust/src/wal.rs | Windows DurableSimulation, exclusive writer lock, sync-before-receipt, bounded incremental frames, tail repair, published snapshot generations |
| rust/src/simulation.rs | Prepared::wal_record, validated commit boundary, prepare_wal_replay for normalized intents and effects |
| rust/src/save.rs | WAL record codec, symmetric per-frame aggregate item budget |
| rust/src/wal/tests.rs | Windows subprocess stops, exactly-once deal recovery, duplicate and corruption checks |
| rust/examples/wal_bench.rs | paired volatile/durable commit and reopen time, bytes and replay growth |

## v0.7.1 S3b

| File | Primary contract |
|---|---|
| rust/src/wal/history.rs | Windows segment headers, continuous archive scan, revision/TxId index and suffix replay |
| rust/src/wal/checkpoints.rs | Synced snapshot and bound marker generation, highest valid revision selection and fallback |
| rust/src/wal.rs | Automatic and explicit rotation, public WalLocation lookup, recovery diagnostics |
| rust/src/wal/tests.rs | Windows process stops during rotation, older snapshot fallback, archived dedup and fatal incomplete history |
| rust/examples/wal_segments.rs | Same segmented archive reopened from base, newest checkpoint and older checkpoint |

## v0.7.1 S3c

| Файл | Назначение |
|---|---|
| rust/src/checkpoint.rs, rust/src/save_hot.rs | Материализованное состояние владельцев и ограниченный бинарный формат DWE2HOT1 |
| rust/src/wal/hot.rs, rust/src/wal/cold_index.rs | Публикация компактного поколения, архивный индекс, проверка границ сегментов |
| rust/src/wal.rs, rust/src/wal/history.rs | publish_hot_checkpoint, read_receipt_at_revision, verify_archive, export_snapshot |
| rust/src/simulation.rs | journal_base_revision и аудит рабочего состояния после компактного восстановления |
| rust/src/wal/tests.rs | Дедупликация по поколениям, восстановление после остановки, повреждение архивного кадра и откат к предыдущей точке |
| rust/examples/wal_hot.rs, benchmarks/v0.7.1/measure_s3c.py | Парные измерения полного и компактного открытия на одном WAL в отдельных процессах Windows |

[Контракт S3c](WAL_S3C.md).


## v0.7.1 S4

| File | Purpose |
|---|---|
| rust/src/economy_scheduler.rs | Economic projection rows, task access declarations, deterministic waves, serial commit and trace |
| rust/src/economy_scheduler/scope.rs | Write scope validation for money, lots, containers, reserves and titles |
| rust/src/scheduler.rs | Shared typed worker pool and bounded dispatch queue |
| rust/tests/economy_scheduler_contract.rs | State and trace parity, reservation and title conflicts, failed waves, blocked cross-region transfer and Windows WAL recovery |
| rust/examples/economy_scheduler.rs | Plain and profiled sweep of real Ledger operations for 1/2/4/8/12 workers |

[S4 storage and scheduling contract](ECONOMY_SCHEDULER_S4.md).

## v0.7.1 S5

| File | Purpose |
|---|---|
| rust/src/ledger.rs | Authoritative account registration, controller changes, closure and historical IDs |
| rust/src/materials.rs, rust/src/materials/lifecycle.rs | Warehouse lifecycle, physical cargo, reserved arrival capacity and mass reconciliation |
| rust/src/simulation.rs, rust/src/timeline.rs, rust/src/contracts.rs | Cargo arrival, active location checks and last settlement account checks |
| rust/src/save.rs, rust/src/save_wire.rs, rust/src/save_hot.rs | DWE2SNAP v5, cargo and lifecycle WAL payloads, DWE2HOT2 |
| rust/tests/s5_contract.rs, rust/examples/s5_wal.rs | Lifecycle, restart, torn-tail tests and Windows timing series |

[S5 lifecycle and transport contract](LIFECYCLE_S5.md).

## v0.7.1 S5 completion

| File | Purpose |
|---|---|
| rust/src/ledger.rs | Runtime currency registration and designated account successors |
| rust/src/materials/lifecycle.rs | Runtime definitions, source restock, warehouse successors and relocation, transit losses and delays |
| rust/src/materials/production.rs | Labor, input custody, output capacity and timed production |
| rust/src/simulation.rs, rust/src/save_wire.rs, rust/src/save_hot.rs | Production and transit events, succession guards, v6 payloads and HOT3 |
| rust/tests/s5_extended_contract.rs, rust/examples/s5_extended_wal.rs | Extended lifecycle Windows recovery and timing series |

[Definitions, succession and production](S5_DEFINITIONS_PRODUCTION.md).

## v0.7.1 S6

| File | Purpose |
|---|---|
| rust/src/holds.rs, rust/src/ledger.rs, rust/src/materials.rs | Timed money and goods holds, escrow conditions and bounded partial capture |
| rust/src/contracts.rs, rust/src/simulation.rs, rust/src/timeline.rs | Partial contract settlement, successor authority and protected expiry event |
| rust/src/save.rs, rust/src/save_wire.rs, rust/src/save_hot.rs | DWE2SNAP v7, S6 WAL payloads and HOT4 |
| rust/tests/s6_contract.rs, rust/examples/s6_wal.rs | Contention, expiry, partial delivery, exit and Windows recovery timings |

[S6 expiry and escrow](S6_ESCROW.md).

## v0.7.1 S6 completion

| File | Purpose |
|---|---|
| rust/src/property.rs | Fixed-point ownership shares, designated heirs and co-owner indexes |
| rust/src/contracts/rights.rs, rust/src/contracts.rs | Party changes, guarantees, capped warrants and ranked collection |
| rust/src/ledger.rs, rust/src/simulation.rs | Contract-only forced debit, estate preflight and cross-owner commit |
| rust/src/save.rs, rust/src/save_wire.rs, rust/src/save_hot.rs | DWE2SNAP v8, rights payloads and HOT5 |
| rust/tests/s6_rights_contract.rs, rust/examples/s6_rights_wal.rs | Rights, creditor priority, Windows torn-tail recovery and timings |

[Inheritance and ranked enforcement](S6_RIGHTS.md).
