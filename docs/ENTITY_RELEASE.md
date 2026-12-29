# Engine 2.0 v0.2.0 — сущности и хранилища
R00+.3 первый срез, 28.12.2026. Старая Python-симуляция неизменна. Новые Rust исходники не скомпилированы (cargo/rustc отсутствуют в этой среде). Не объявляем Rust рабочим релизом. Предыдущий прототип сохранён, дополнен независимыми модулями. Исполняемый эталон Python проверен, не является полным симулятором.

## Реализовано в кандидате
- 11 базовых категорий, stable EntityId/WorldKey/EntityRef, instance-scoped generation handles, monotone ID, recycled slots, tombstones, retirement reason. Stable EntityRef может разрешить историческую запись; Handle только активную и только внутри текущего runtime instance.
- Cold registry, active kind index, generic dense sparse-set storage (Presence v1), reverse spatial index, province nested query; invalid targets, occupied location and implicit cascade prohibited; unknown vs nonspatial.
- Optional LegacyOrigin immutable unique, by_entity + by_origin (cold, never removed on retirement), schema namespace; not an importer.
- Checked Money/People primitives (Rust) not a population or finance ledger; no quantities silently created by creating entities; no raw mut getters.
- Exclusively owned World; preflight + revision; validation of backlinks and reconstructed indexes. Only single operations atomic for predictable rejection, not generalized rollback, not event replay. No production concurrent writes, full scheduler or checkpoint.
- Preserve previous RNG/market contract. Rust candidate contains 10 new native test functions (7 integration and 3 internal), unexecuted; Python reference eight additional entity tests + seven previous tests, all 15 passed. 
- Native bench bin shared workload, CI workflow for Linux/Windows not executed. Toolchain target 1.70+; compile verification outstanding.

## Реальный тест Python reference (CPython 3.12.16 Linux)
Три независимых синтетических мира, каждый 1000 провинций, 2000 поселений, 1000/10000/100000 записей Character, не индивидуальная полноценная симуляция. 20% перемещений, 10% retirement & replacement, 100 пространственных запросов, сравнение со сканом плотной колонки. Время wall, один прогон на размер, без создания snapshot во времени запроса (snapshot базового скана подготовлен заранее, индекс построен во время spawn). Локальное чтение последовательное, не нативный benchmark. 
| Субъектов | Все активные | Метаданных всего | Слотов | Создание, с | Перемещение, с | Цикл retire+spawn, с | 100 индексных запросов, мс | 100 сканов, мс | Валидация, с |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1000 | 4000 | 4100 | 4000 | 0.028 | 0.00087 | 0.00098 | 0.097 | 14.21 | 0.015 |
| 10000 | 13000 | 14000 | 13000 | 0.084 | 0.00941 | 0.01295 | 0.189 | 56.78 | 0.049 |
| 100000 | 103000 | 113000 | 103000 | 0.841 | 0.109 | 0.150 | 1.427 | 932.34 | 0.389 |

100k: 20k relocations, 10k retire+spawn, 103000 slots despite 113000 historic records, 5000 hits from queries; exact equality all queries, successful independent validation. On this one synthetic workload 653x ratio of scan/query wall time for largest; small query results and prebuilt index. **Not engine speedup**, not Rust speed, not proof arbitrary workload; updates incur cost, sorted output scales with hits, memory overhead not measured. No new economy/politics/war simulation or 100-year test.
 
## Remaining decisions
Native acceptance blocking, including parallel read test, checked units and generation exhaustion. Same-world runtime instance separated within process (not persistent). Stable refs must carry world identity at import/boundary; local IDs scoped, no global uniqueness across worlds. Tombstones grow with history until archive implementation. Origin key exact source namespace (no string canonicalization). Sparse columns proportional to peak simultaneous slots; if huge sparse domains become real, investigate paged sparse/hybrid column. No arbitrary component registry API yet, no generic join or view borrow enforcement for multi-domain systems. Next R00+.3b validates Rust, adds versioned descriptors, optional component join/projection, explicit runtime snapshot boundaries; then event/time system. All functional v2.19 roadmap tasks preserved.
