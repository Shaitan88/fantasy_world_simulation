# R00+.7a — канонический снимок мира, формат v1 (движок 0.7.0)

**Статус:** исходный кандидат Rust, исполняемый Python reference. Не подтверждена нативная сборка или межъязыковая байтовая совместимость; fixtures подготовлены для последующей проверки. Формат независим от Python 1.x.

## Что сохранено
- WorldKey, время, ревизии и high-water EntityId. Все активные/завершённые записи, имя, вид, создание/retirement с причиной, обязательное Presence, исторический Origin, Vitality, Durability, Classification.
- Agenda: pending в причинном порядке, использованные EventKey (в том числе завершённые и отменённые), recurrence occurrence, frontier, лимит и count на последнем instant.
- Ledger: неизменяемые currency/account definitions, полная история batch (ID, approvals, legs, проводки, joint/contract flags); балансы, supply и денежные резервы реконструируются через существующее проверочное применение истории.
- Store: resource/container/source/recipe definitions и полная история transactions, draws/extraction/created lots/loss; восстанавливаются материальные остатки, происхождение и возраст партий, масса, нагрузка, finite sources, резервы, уникальные предметы, title и обременения, использованные ID.
- Contract Book: записи команд, фактическое evidence и observed security с открытия, opening revisions; восстанавливаются обещания, задолженность, просрочки, waivers, uncollectible, pledge и due index.
- Simulation: baseline и время baseline, global revision, журнал receipt/intent/cause, pending watch payload. Глобальные used IDs восстановлены из истории, bootstrap ID защищены owner indexes.

Все эти данные записаны в единый snapshot на одной logical revision. В v1 **экономические таблицы восстанавливаются из полных owner journals**, а World/Agenda — из текущего авторитетного состояния, включая историю ID. Это сознательный промежуточный формат до отделения истории от состояния: размер/время load растут с историей. Не утверждать, что реализован полный исторический replay World/Agenda или bounded-RAM production snapshot.

Не сериализуем runtime instance/lease, физические slot/generation, pointer, worker pool, подготовленные транзакции, scoped Snapshot, derived heap/index. При загрузке выдаём свежую runtime instance и строим новые индексы/leases. Retired ID не переиспользуется; high water проверяется. Компонентный и событийный каталоги фиксированы данной схемой; пользовательский RNG/календарь/мод-профиль ещё не интегрированы в Simulation, поэтому отдельный gameplay content manifest не готов.

## Формат файла

С S2b Rust разворачивает версию 2 для снимка, содержащего хотя бы одну запись независимой составной экономики. Снимки без таких записей продолжают использовать канонический v1. [Дополнение v2](SAVE_V2.md)
Расширение .dwe рекомендовано, не проверяется. Binary little-endian. Header 44 bytes:

| Offset | Bytes | Поле |
|---:|---:|---|
| 0 | 8 | ASCII DWE2SNAP |
| 8 | 2 | version 1 (u16 LE) |
| 10 | 2 | flags = 0 |
| 12 | 8 | assigned schema ID 0x44574532534e0001 |
| 20 | 8 | WorldKey |
| 28 | 8 | payload length |
| 36 | 8 | FNV-1a 64 checksum (prefix bytes 0..36 + payload) |

Checksum обнаруживает случайную порчу, включая WorldKey; не является криптографической подписью, защитой от подделки или доказательством исторической истинности. Не принимать недоверенный сейв как разрешение на игровые действия или подтверждённую историю. У поля schema ID назначенный константный номер, а не hash произвольной структуры; в новых версиях явно сменять ID, не редактировать layout v1.

Кодек: u8/u16/u32/u64/u128 фиксированной длины LE, bool только 0/1, Option tag 0/1, enum tag u8 начиная с 1 по зафиксированному сопоставлению в rust/src/save_wire.rs. String UTF-8 c u32 byte length. Vec, Map, Set — u32 length; map/set строго возрастающие ключи, без дублей. Tuples — позиционные; structs — фиксированный порядок полей. Порядок World records, definitions, Agenda pending детерминирован; журнал сохраняет фактический порядок команд и входных intents, а не переставляет их задним числом. Отсутствуют адреса объектов, platform usize, зависимость от локали, wall time, JSON float, pickle/десериализация произвольных классов.

Ограничения: payload 256 MiB, до 1 000 000 items в каждой коллекции, строка до 1 MiB UTF-8. Не являются гарантией RAM/CPU budget против непроверенного ввода: множество вложенных коллекций и replay могут потребовать гораздо больше памяти и времени. Сегментация, консервативные aggregate limits и потоковый кодек планируются. Encode пока создаёт DTO со всеми журналами и byte buffer; decode повторно кодирует DTO для проверки каноничности.

## Протокол загрузки
1. Size/header, version/schema, optional expected WorldKey, точная длина, checksum.
2. Строгий typed decode; отклоняются неверные теги, не-UTF8 строки, duplicate/unordered maps/sets и хвост payload.
3. Изолированно создать новый World/Agenda/экономических владельцев; зарегистрировать definitions, реконструировать owner history с проверкой реальных postings, mass, lots и связей. Оригинальные ревизии экономических batches сохраняются, хотя registration timestamps до сих пор не журналировались.
4. Восстановить Simulation, watch и used IDs, проверить общий аудит и базовые ссылки; выполнить повторное кодирование и сравнить с payload. После успеха вернуть новый owner. Старый экземпляр не изменяется. Stale/foreign handles, tickets, snapshots, bases не принимаются.
5. Python reference требует assertions enabled, поскольку часть прежних проверок использует assert; при -O save/load явно отклоняется.

## API
Rust save::encode(&Simulation) -> Result<Vec<u8>,Error>, save::decode(bytes, Option<WorldKey>) -> Result<Simulation,Error>, save::save_new(sim,path), save::load(path,expected). Python reference/save.py — аналог для демонстрации. save_new использует create_new/exclusive и sync_all/fsync: не переписывает старый файл. Это **не атомарная публикация** и не восстановление при падении. Частично записанный новый файл будет отклонён по длине/checksum; caller должен оставить старый валидный checkpoint. Не считать filesystem guarantees проверенными.

Full replay, доказательство ретроспективных разрешений, фактических cross-domain observations и причинного World/Agenda trace остаются .7c. Отдельное WAL/сегменты истории и durable dedup — .7b. Текущая in-memory дедуп сохраняется между штатными snapshot/load. File replacement, atomic manifest, directory fsync, torn tail и поведение Windows/Linux требуют последующей реализации и нативных проверок.

## Подготовленные межъязыковые fixtures
fixtures/checkpoint_v1_mid.bin, checkpoint_v1_final.bin, checkpoint_v1_item.bin созданы Python явным адаптером. Rust bin/save_demo.rs загружает эти файлы, пытается продолжить ту же цепочку, сравнить итоговые байты и проверить повторяемость. Пока не запускался. Не считать их подтверждённым cross-language golden до нативного прогона. Схема Rust и Python адаптер используют одинаковые теги/порядок; отдельные различия validation/semantics ещё могут выявиться.
