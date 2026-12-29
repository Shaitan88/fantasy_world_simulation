# Engine 2.0 — план стабилизации после native acceptance v0.7.0
28.12.2026 • исходный план, сохранённый как детальная спецификация. Текущий статус и ближайший этап указаны в [активном роадмапе](../ROADMAP_ENGINE2.md). Диагностика продолжается в S1.2. Базовые результаты ниже приведены для исторического сравнения.

Целевая среда приёмки — Windows x64, Rust MSVC. Описания ранее выполненных проверок ниже относятся к историческим прогонам.

## Подтверждённая база
Windows x64, rustc 1.101.0, 12 logical CPUs. Logs 16:40:18 / 16:42:38 Moscow: базовая проверка FINAL PASS 13/13, полная FINAL PASS 38 steps (37 PASS, 1 ADVISORY fmt, 0 обязательных ошибок). 54 Rust tests in debug, те же 54 в release, 0 failures/ignored; 47 Python tests, 8 reference scenarios. Clippy exit 0 (20 warnings lib, test lib 21 incl duplicates), fmt exit 1 по различиям форматирования. Runner r3 успешно использован Windows. Сохранение Python golden cross-language continuation и отказ от повреждений: acceptance_snapshot + scenario passed native. Ранее E0252 и false FAIL runner устранены. Результат закрывает текущие ворота native acceptance Windows, не полную .6/.7 функциональность; Linux native/CI, fuzz, power failure not yet covered.

| workload | setup s | commit s | audit s | commits/s |
|---|---:|---:|---:|---:|
| 7000 | 0.003063 | 0.024770 | 0.013766 | 282601.06 |
| 35000 | 0.014981 | 0.128351 | 0.076397 | 272690.37 |

Scheduler: 20k entities, 6 waves, 79972 mutations, identical states/traces at 1/2/4/8 workers: 104.585/103.693/98.550/98.878 ms. At best ~1.061x vs one worker. Single synthetic runs; no strict old/new speedup, no full economy performance estimate. No new functional test failures currently identified.

## Последовательность
Приоритет P0: целостность/доказуемость, долговечность, доменные инварианты. P1: производительность, расширенная семантика на доказанной основе. Метки S0–S8 — предлагаемые подэтапы стабилизации, не замена R00+.

| Подэтап | Привязка | Приоритет | Результат/ворота |
|---|---|---|---|
| S0 Baseline | .3–.7a | P0 | фиксировать v0.7.0 accepted Windows, воспроизводимые логи, CI план; текущая база неизменна |
| S1 Hygiene/diagnostics | .3/.5/.6g | P0 | формат, lint, MSRV, instrumentation, baseline, расширение regression/fuzz corpus |
| S2 Composable transaction | .6c/.6f | P0 | единый ordered plan, локальные handles, shadow preflight, one commit, evidence |
| S3 Persistence and recovery | .7b–c | P0 | versioned frames, WAL, publication, snapshot/history separation, full replay, fault tests |
| S4 Scheduler integration | .5/.6f/g | P0/P1 | world + economy intent workers, conflict scopes, deterministic merge, measured throughput |
| S5 Dynamic owners/resources | .6a/b/d/f | P0 | runtime definitions, lifecycle, estate/control, relocation and closure without asset loss |
| S6 Rights and contracts | .6c/d/e | P1 | reserves/escrow, succession/ownership, agreements, enforcement policy interfaces |
| S7 Real vertical slice | .8 | P0 | geography, cohorts, production/logistics/market/public finance, independent POP/material/monetary conservation |
| S8 Scale gate | .9/.11 | P0/P1 | performance/fuzz/crash/determinism acceptance; go/no-go for gameplay transfer |

S2 defines durable canonical transaction envelope before S3, to avoid building WAL around the old one-action Plan. S3 is completed before expensive gameplay and S4 parallel economic commits. S1 provides instrumentation early; only optimize proven bottlenecks later. Domain feature writes added in S5–S7 must use S2/S3 contracts, extend replay and evidence. If a S5/S6 domain rule would change wire semantics, version it explicitly; no legacy 1.x save compatibility required. Preserve own 2.x fixtures or report breaking schema transition (no unannounced reinterpretation).

## S0 — baseline
- Store report and metrics without local paths/secrets; keep previous runner, native test counts and known warnings. Update roadmap/README to distinguish native acceptance vs feature completion.
- Preserve exact behavior and fixtures; reproduce Windows stable and MSRV checks in CI (dependency-free offline crate; fmt/check/clippy). Run per-target logs with numeric exit codes and timeouts. CI configuration not assume remote execution available.
- Separate model tests, integration, stress/bench and fault suites; ensure test/bench failures not swallowed. Adopt machine-readable timing, configuration, seed, commit SHA/tag, version, OS, CPU/worker count; avoid checks based on elapsed wall time alone.
- Gate: no regression in all 54 tests per profile, 47 Python and 8 reference scenarios, checksum/trace fixture.

## S1 — code hygiene, measurements and adversarial testing
- Apply rustfmt in stand-alone hygiene commit, no gameplay changes. Review every suspicious assignment and possible_missing_else; independent if blocks may be intentional. Never cargo fix blindly. Simplify map_or/contains_key where semantics same; reorganize test modules. Large enum (EconomicPrepared ~928B) and large signatures: evaluate typed context and heap cost; don't box solely to silence clippy. MSRV 1.70 explicit, test it if available; keep fetch_update or equivalent checked CAS loop with review; if MSRV intentionally raised, document before using new API. No blanket lint suppression; justify targeted allow.
- Add feature-gated low-overhead instrumentation: per-phase decode/project, planning, conflict detection, queue wait, deterministic merge, commit and audit, I/O sync. Measure allocation/memory peak, bytes copied, contention, queue length, p50/p95/p99, throughput. Disabling instrumentation must not change result. Fixed workloads on same machine: 1/2/4/8/12 threads capped to available CPUs, warm-up, 5+ repetitions, 20k/100k/1M synthetic entities if memory allows, low/high conflict, light/heavy work, separate debug/release and I/O modes. Compare previous versions on same host and workload, not Python legacy extrapolation.
- Expand stateful property/model tests: fixed seeds, mixed holds/claim/release/forced loss, double spending, u64/u128 bounds, wrong owner/world, stale revisions, duplicate tx, rollback byte equality, time overflow, recurrence, unexpected order, snapshot tampering, valid checksum invalid semantics, length limits/decode aggregate budget. No new dependencies until justified (e.g. optional dev fuzz tooling). Preserve exact seed/repro on failures. No panics on bounded invalid input; resource exhaustion bounded by configured limits.
- Gate: green regression + targeted lint review; baseline report with metadata/repeatability; deterministic traces, no unexplained asset delta. Don't require arbitrary multicore speedup.

## S2 — composable transaction coordinator
Today Plan permits one contract command or one monetary + one material operation. Need ordered multi-action intent DAG and deterministic local references (new item, lot, account, entity, agreement) resolved during preflight. Distinguish Plan/local operation IDs and durable transaction ID; reject duplicates/foreign refs, no ID burning on rejected plan unless explicitly documented. Implement staged view/overlay for touched state, keep gross opening balance/no self-funding default, allow explicitly authorized sequential funding only if semantics are documented and tested (no debt masquerading as cash). Preflight validate all inputs/auth, capacity, titles, ledger balance, contract endpoints, world/component/time/agenda, and causal event order; build normalized effect/evidence and prepared revisions. Commit exclusive one mutation boundary; one receipt, journal cross-links/evidence, per-op stable ordering. No callback or fallible external handler mid-commit. Recovery for abnormal process failure is S3, not memory ACID.
- Example: buy enterprise + create loan + collateral + transfer title + schedule payments + appoint manager; invalid last action leaves every owner and queue unchanged.
- Track explicit opening read versions and authorization policy outcome for replay (not only final values). Plan not arbitrary Rust closure. Protect against cycle/reuse, capacity edge, same-event local references, forced loss and multi-contract mixed settlements.
- Gate: atomic rejection with canonical equality; deterministic outcome independent of input order where declared commutative; existing scenarios unchanged; new composite plans in debug/release.

## S3 — durable storage R00+.7b/c
- Canonical transaction frames (schema/content fingerprint, WorldKey, sequence, TxId, time/causal order, precondition/evidence, lengths, checksums), bounded decode limits incl aggregate allocations. Append-only segmented journal and indexes/manifest. Keep current head and historical archive separate; hot state/current save doesn't load entire history, history remains searchable and reconstructable. No arbitrary deletion of old records or used IDs; durable dedup index/checkpoint.
- Durable mode: preflight -> append complete WAL frame -> flush/sync -> apply memory -> publish receipt. On ambiguous sync failure/panic after durable frame, block writer/recover; no blind retry. Non-durable mode explicitly identified; later async/group commit only with explicit durability boundary. Acknowledged durable transactions recovered exactly once; unacknowledged but complete durable record may be recovered, report ambiguity. No assertion about all power-loss hardware.
- Checkpoint on one consistent revision; temporary generation, fsync, atomic manifest publication (platform-specific behavior tested on Windows), keep last valid checkpoint, prune/archive only when safe and evidence preserved. Interrupted tail rejected/truncated only with known boundary; corrupt interior fails loudly; checksum not authentication. Versioning/migration rules for 2.x and configurable content. Runtime leases never serialized.
- Replay World/Agenda/components/all economic owners with historical opening reads and exact TxId/effect checks; rebuild indexes, compare canonical state and trace. Fault injection before append, torn payload, before/after sync, after sync before apply, checkpoint file/manifest publication, duplicate frames, corruption, restart mid-transaction, changed content fingerprint. Use subprocess termination tests, not claim physical power-loss guarantee.
- Gate: uninterrupted vs resume byte-equal where format canonical; malformed input fails without partial publication; exact once/monotonic sequence; size/time/memory growth measured; complete history available.

S3c implements the hot snapshot and archive index on Windows. The recovery path verifies sealed segment headers and lengths and replays the suffix. Cold frame bodies are checked when accessed or by an explicit full archive audit. See [the storage contract](WAL_S3C.md).

## S4 — concurrency and economics
- Read-only snapshots/projections for worker tasks across World, Agenda and economic owners. Scoped cross-domain read/write declarations and revision checks (accounts/lots/containers/contracts/locations/relations); conflicting access serialized with deterministic order by phase, event and stable IDs (never thread completion order). Initially preserve serial authoritative commit (and WAL), parallelize read/compute/prepare independent work; finer-grained versions and disjoint staged merges only after proofs/benchmarks. No mutable World shared by scripts. Bound work queues, cache waves when valid, shard by locality/market/region, avoid full snapshot copies, aggregate related operations. Inter-thread overhead and audit instrumented; separate parallel simulation calculations from async storage.
- Test contention (same lot/account, competing demand, nested plan dependency, cross-region trade, cancellations, handler panic, stale reads), 1/2/4/8/12 threads exact state/trace and conservation, fairness/order defined by simulation policy. Re-run S3 fault suite when durability model changes.
- Gate: correctness on all worker counts and no regressions; measured scaling under realistic high-compute and conflicting workloads, no promised linear speedup.

The accepted S4 slice covers scoped intent computation and a single serial commit. See [the economic scheduler contract](ECONOMY_SCHEDULER_S4.md) for exclusive operations, deterministic failure handling and timing scope. In-transit custody is S5.

## S5 — lifecycle and physical assets
- Register definitions/accounts/currencies/resources/sources/warehouses/recipes in transaction, not only bootstrap; stable IDs; explicit register/close/transfer control, owner/controller/delegate permissions with effective time and revocation. No close with unresolved money/holds/obligations; migrate/settle or retain historical tombstone. Death blocks actor powers but estate/successor can lawfully administer assets. Currency destruction/forced monetary reserve loss explicit new causal entry, not disappearing balances.
- Warehouse/lot relocation, closure and protected place retirement require resolution of every live asset/reservation/occupant/in-transit item; record reason, provenance, residual obligations. Transport as explicit in-transit custody with source/destination capacity, arrival schedule, loss/delay; no teleportation. Renewable source replenishment and depletion are input/output flows of physical model, source growth logged. Production uses input reservation, time/work/order, capacity, output/loss, scheduling; renewable yield and laws are domain policy not forced global prosperity.
- Gate: no orphan, duplicated, negative assets; mass and money balanced across lifecycle and crisis/world changes; historical identity stable; save/replay includes dynamic definitions.

See the [lifecycle contract](LIFECYCLE_S5.md) and [definition and production contract](S5_DEFINITIONS_PRODUCTION.md) for runtime definitions, nominated successors, work in progress, replenishment and cargo incidents. S6 extends domain rights and estate rules.

## S6 — property, reserves and contracts
- Add timed reserve expiration/release and escrow rights/authority, partial claim, explicit forced monetary loss separate from physical ForcedLoss already supported. Disputes and expiration deterministic events. Holder, owner, user, lien distinct, co-ownership shares sum exactly, estate/administrator, title transfer, insolvency/liquidation and liabilities, delegations. Never erase debt/asset silently; explain uncollectibility vs waiver.
- Extend agreements to many participants, party replacement, guarantors/collateral and priorities, security observation triggered by changes and periodic watchers, explicit enforcement/foreclosure commands under applicable policy. Debt isn't money and repayment requires real transfer. Default/outstanding/waived/paid and loss explicitly audited. State/culture/faith legal policies decide whether/how rights enforced; not universal confiscation.
- Gate: mixed plans for ownership/debt/escrow, simultaneous claim/expiry, partial performance, death of creditor/debtor, bankruptcy, collateral loss, competing claimants; settlement conservation and historical replay.

See [timed reserves and escrow](S6_ESCROW.md) and [ownership, party changes, guarantees and ranked enforcement](S6_RIGHTS.md). The latter documents the consent model, warrant limits and excluded domain policies.

## S7 — R00+.8 physical vertical slice
- Geography (provinces, settlements, climate, terrain, roads/water routes; configurable topology) and actual cohort register (age brackets, profession/culture/race/status, households; named characters not double counted). Explicit births/deaths/migration/mobilization/demobilization/captivity, no population creation through war allocation or state collapse; coherence owner locality and state.
- Connect labor/input supply -> production -> goods/stocks/transport -> markets with decentralized prices/order matching -> wages, trade, tax/treasury/budget -> household consumption and firm survival. Governments/actors respond differently to scarcity, debt, climate and policy; no artificial equilibration. Private/municipal food financing, fiscal failure/recovery, market adaptation after collapse use later relevant functional roadmap tasks rather than global subsidies. Preserve legacy roadmap for industry, trade, social, war/diplomacy, magic/races etc.
- Validate independent demographic conservation by cohorts and totals, currency issue/burn, commodity mass source/loss, titles and debt; aggregate statistical reporting only from underlying causally recorded changes. Version world/content packs and capability toggles; keep no gameplay/UI requirements imposed on core. S7 first narrow end-to-end slice, not all game economy.
- Gate: small deterministic scenario with scarcity, migration, production/trade, state taxes and failure/recovery without money/pop magically generated.

## S8 — R00+.9 go/no-go and later .11
- Expand to many seeds/regions/agents; high-conflict load, concurrent plan/serial commit, corruption/fault, 1/2/4/8 workers, long-run history and recovery. Synthetic 100k/1M+ commits with configurable memory budgets; test 1000/10000 prov once real world slice supports that scale; compare old and new only on truly equivalent workload/inputs. Profile snapshot and archive I/O, RSS, p95/p99, throughput; no assertions about 500 years until domain mechanisms exist. Long-run 30/100/500-year scenario at .11; log emergent patterns and anomalous events, not demand fixed outcomes.
- Gates: no unexplained asset/pop delta, deterministic trace where specified, exact once and recovery, valid save across version/content policy, no uncontrolled RAM/history growth, benchmark results reported against frozen baseline; no silently skipped failures. If failed — repair before extending. Continue canonical gameplay roadmap only after vertical gate.

## Release/testing policy
First next implementation: S0/S1 in a proposed v0.7.1 stabilization (version proposed, not released). Then S2 composite Plan before .7b WAL. Each increment adds targeted tests, runs available tests here, user native only at meaningful milestones; ship sources + reproducible logs and explicit remaining problems. Keep RPG/player control out of scope as requested. No need to re-run current unchanged baseline now.
