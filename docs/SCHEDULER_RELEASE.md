# Dark World Engine 2.0 v0.5.0 — R00+.5
28.12.2026. Старая Python 1.x не изменена. Пользователь снял требование совместимости сейвов 1.x; новый формат и новые миры независимы. Cargo/rustc отсутствовали — кандидат Rust, восемь новых нативных тестов и нативный benchmark не исполнялись. 47 Python tests прошли (37 предыдущих + 10 новых).

## Реализовано
- Stable TaskId, полный preflight DAG, стабильные топологические волны, явные зависимости и конфликты компонентов в области кандидатов.
- Scope All/explicit entity IDs; query projection не определяет область конфликтов по случайно совпавшим строкам. Независимые области могут читать/писать один тип компонента в одной волне.
- Постоянный пул workers (Rust std::thread + mpsc; Python ThreadPoolExecutor). Переиспользование, обработка ошибок, сбор всех ответов, стабильный порядок возврата ошибки, exclusive World borrow в Rust. Реальная одновременная работа Python handlers подтверждена тестом с Barrier и двумя thread names (не доказательство CPU scaling).
- commit_wave: одно общее основание ревизии, full preflight всех sibling batches, one revision for effective changes, rejection чужих/устаревших snapshots и даже пересекающихся пустых queries. Успешные предыдущие волны не откатываются; report идентифицирует failed wave.
- World и записи рождения/retire переведены на Instant (секунды); scope snapshots также содержат at. Новое время и структурные операции инвалидируют снимки. Agenda пока независима; cross-domain transactions открыты.
- README, AGENTS, индекс кода, roadmap, ADR и release report обновлены. Импорт старых сохранений исключён из обязательного плана.

## Реальный Python workload
CPython 3.12.16 Linux. 20000 synthetic Character, 16 независимых областей по 1250 сущностей, 2 шага. На каждом шаге 2 волны изменения Vitality (по 16 задач) и 1 глобальная read-only фаза аудита; по 8 deterministic RNG draws на каждое вычисление, 80000 предложений изменения за прогон. Все 4 запуска имеют 79972 реально изменённых значений, 3 волны/шаг, итоговую revision 20007, идентичный полный SHA-256 состояния и trace hash отчётов. Для чётного числа workers дополнительно обратный порядок списка задач. Время wall: один прогон на число workers, включает два run и advance_time, не setup/spawn/пул creation/shutdown/финальную проверку. GIL, системная вариация и serial phase делают эти цифры непригодными для выводов о native scaling.

| Workers | Wall, с | Effective changes | State and wave trace |
|---:|---:|---:|---|
| 1 | 3.7401 | 79972 | exact |
| 2 | 3.0443 | 79972 | exact |
| 4 | 3.1437 | 79972 | exact |
| 8 | 3.7830 | 79972 | exact |

State SHA-256 9a237c0457426383fe620577667b247a0d1119c272a494995da2ebf15d09dd47. Wave trace SHA-256 06e0904e38e2e4f25bd618cc95f13364dd589c4fad199d734b3618d59aac6048.
Raw JSON and test transcript in benchmarks. This is not a full historical or economic simulation; no real combat, countries or economic outcomes. Native analogue source is included, not executed.
 
## Долги
- P0: native acceptance across Windows/Linux; fmt/clippy/test/benchmark, измерить real native speedup.
- P0: R00+.6 — объединение Agenda, World, ledger и журнала в атомарную транзакцию; структурные intent, exact asset accounting, rollback для ожидаемых ошибок. Сейчас отдельные commit, нет rollback всего run.
- P0: R00+.7 — собственный versioned save, deterministic replay, durable dedup и crash recovery, без импорта 1.x.
- P1: автоматическая декомпозиция, fine-grained read/write domains, cache wave plan, ограничение очереди jobs, диагностика зависших handlers, memory profiling. Python GIL и доверенный handler contract не универсальная sandbox для модов.
- P1: перенос реальных механик, независимые долговременные проверки новых миров. Старый baseline можно сравнивать как ориентир, но совместимость сейвов/исторических исходов не нужна.
