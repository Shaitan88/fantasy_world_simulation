# R00+.6 — открытые задачи на v0.7.0
На основе ROADMAP_ENGINE2.md, ADR/отчётов .6a–g и .7a. Это остаток архитектурного этапа, не полный список будущих игровых систем. Все .6a–g имеют исходники; Python reference проверялся; baseline v0.7.0 и v0.7.1 native Windows acceptance пройдена; открыты Linux/MSRV и более широкий аудит. Наличие теста не означает, что он прошёл.

| Пункт | Реализованный контракт | Неразрешённое |
|---|---|---|
| .6a Ledger | Двойная запись, денежное предложение, multi-currency, правила opening gross debit, журнал, аудит | P0 нативная проверка/overflow; P1 открытие и закрытие счетов, создание валют и смена контроллера после bootstrap, делегирование/наследование, принудительная утрата резервной валюты. Политики банков и кредита позднее. |
| .6b Materials | Конечные источники, партии, точная масса/объём, вместимость, рецепты и потеря, происхождение | P0 нагрузка/переполнения; P1 динамическая регистрация, закрытие/перемещение складов, обновляемые запасы, транспорт и длительность производства. |
| .6c Exchange | Hold/release/claim, парный commit, сверка звеньев, opening funds | P0 произвольная композиция нескольких экономических намерений; P1 expiry/escrow с правами контрагента, вынужденная потеря денежного резерва. ForcedLoss физического резерва уже в .6d. |
| .6d Property | Уникальный предмет с одной физической партией, титул/хранение/использование/залог, износ и уничтожение | P1 наследственная масса, право распоряжения после смерти, закрытие зарегистрированных активов, совладение, делегирование полномочий, обязательства при ликвидации. Титул не полная юридическая модель. |
| .6e Contracts | Двусторонние соглашения, несколько обещаний, реальные займы и расчёты, перенос срока, прощение, невзыскиваемость, наблюдение покрытия | P0 проверка интеграции и historical security reads; P1 смена сторон/поручители, многосторонние соглашения, автоматизированная проверка обеспечения и политики принудительного исполнения. Просрочка не равна автоматическому взысканию. |
| .6f Coordinator | Один владелец World/Agenda/Ledger/Store/Book, prepare/commit, очередь, receipts, typed watch | P0 общий составной Plan (одно contract action сейчас, либо одна денежная + одна материальная транзакция); P0 полноценное включение экономических Plan в граф задач/worker pool, кросс-доменные access declarations; P1 ссылки на новые ID в одном событии, безопасная ликвидация защищённых локаций. |
| .6g Audit | Dedup bootstrap, stronger cross-domain audit, bounded run_due, уменьшение лишних копий, Python 35k | Windows native compile + приёмка закрыты; P0 fuzz/сценарии на крайних значениях, высококонфликтные workloads, память и скорость Rust; P0 независимый аудит всех причин и исторических считываний (часть .7c); P1 более мелкие revisions/параллельное планирование и оптимизация только по данным профиля. |
| Общий инвариант POP | People primitive, identity, lifecycle; нет полноценного регистра когорт | P0 на .8/R00+.9 интегрировать когортное население, birth/death/migration/mobilization, проверку conservation, не считать тип People готовой системой. |

## Чёткая граница .6/.7
Ожидаемые ошибки preflight не должны изменить ни один owner. Это не ACID при падении процесса, панике, OOM, обрыве записи или потере питания. .7a добавил canonical checkpoint v1; .7b WAL/segmentation/atomic publication/durable dedup; .7c полный replay и fault injection (включая historic cross-domain reads). Все ещё открыты вне snapshot-кодека. Не обещать бессрочный размер журнала или потоковое сохранение: текущий snapshot хранит полные журналы.
Нет совместимости со старым движком по явному решению пользователя.

## Приоритет выполнения
1. Gate: собрать текущий Rust, выполнить все старые и новые native tests, исправить по реальным логам; проверять каждый исправленный отказ regression test. Среда автора не содержит Rust.
2. Gate: повтор на release и нагрузки; fuzzing с разными seeds и malicious payloads, переполнения, mixed plans, concurrency. Новый пакет начинает эту работу, но не закрывает весь набор.
3. .7b–c: долговечный журнал/восстановление/проверяемость исторических операций.
4. Вернуться к незакрытым контрактам .6, когда появятся dynamic owners/succession и сложные решения; полный multi-command prepare и совместимый планировщик не откладывать до переноса всей экономики.
5. .8 и дальнейшие этапы: реальные доменные хранилища и инварианты POP, динамические фирмы/рынки/логистика/общество. Это не дефекты арифметики ядра, а отсутствующая функциональность.

### Native Windows run / hotfix r2
First native workloads confirmed (7k/35k integrated commits and scheduler on 1/2/4/8 workers); 47 Python tests and 8 demos confirmed. Full native acceptance blocked by two E0252 benchmark import collisions. Hotfix aliases std clock and adds two smoke tests; runner r2 separates compilation and tests, limits step time, records progress/abort. Current hotfix native execution pending. See docs/NATIVE_WINDOWS_RUN_20261228.md. All .6/.7 open semantics stay open.

### Runner r3 (28.12.2026)
Windows r2: three all-target cargo checks completed with no E0252; empty Process.ExitCode yielded false FAIL and prevented native test execution. Replace runner with Python subprocess, preserve Rust byte-for-byte, direct `python run_native_checks.py` or compatible PowerShell launcher. Eight runner regression tests passed locally. Full native acceptance still pending. See docs/NATIVE_WINDOWS_RUN_R2_20261228.md.


## Актуализация S0/S1 (v0.7.1)
Windows v0.7.0: 54 Rust tests debug/release, 47 Python tests, 8 demos — PASS. Rust v0.7.1 добавляет профилирование и regression corpus; повторная Windows проверка завершилась: 61/61 в каждом профиле, 47 Python, 8 demos, extended profile 69/69. См. NATIVE_ACCEPTANCE_V071.md. Полноценный fuzz, память/аллокации, высокая конфликтность, MSRV и форматирование открыты. S2 составная транзакция перед .7b WAL; затем S4 scheduler integration, S5/S6 lifecycle & rights. См. STABILIZATION_PLAN.md и STABILIZATION_S1.md. Все функциональные недоработки таблицы сохраняются.
