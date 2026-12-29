# Релиз 0.7.0 — R00+.7a
Введён самостоятельный бинарный формат DWE2SNAP v1, snapshot всех текущих владельцев, штатная загрузка с новым runtime identity, канонический codec без внешних зависимостей. Экономическое состояние реконструируется из полных журналов, world/agenda из authoritative current state. Нет импорта 1.x и crash recovery.

## Реальная проверка Python
reference/demo_save.py: исходный сценарий с займом, зерном, вынужденной материальной потерей и двумя ожидающими watch был прерван в t=4 на revision 6. Сохранены 5592 байта, активный материальный hold 5 кг, последняя историческая оценка покрытия 8 кг, 6 событий в очереди, tombstone Guard. После загрузки продолжены события до t=20.
- Непрерывный и восстановленный прогоны дали **8604 идентичных байта**; SHA256 f0dfa0aed8e9e629877c928265a5cb4c8dd37b0e96bcb1f51b4819fbe3d13c6c.
- 13 коммитов истории; 110 серебра, 20 кг зерна учтено (6+11+3 потеряно); долг денег 24, поставка зерна завершена.
- Отклонены 12 попыток: overwrite, старый basis, старый ticket, переиспользованные обычный и bootstrap TxId, чужой WorldKey, truncation, trailing bytes, checksum corruption payload и header, незнакомая version, allocator с корректным checksum но некорректным состоянием. Сравнение состояния после отказов.
- Отдельный сценарий: 1677 bytes с уникальным Ashblade, money hold, provenance, Vitality/Classification, recurrence. Два будущих occurrence после загрузки выполнены, audit OK.
- Включены 3 Python fixtures в ZIP для будущей cross-language проверки. Нативный save_demo.rs не компилировался. Существующие формальные тесты сохранены, dedicated native package отложен пользователем.

## Нагрузка
reference/benchmark_save.py --cycles 1000, Python 3.12.16 Linux runner. 7000 успешных транзакций синтетического workload с полной историей. Один замер: 3 643 146 bytes (~3.47 MiB), encode (с audit) 1.025 с, decode (с реконструкцией, audit и проверочным кодированием) 2.578 с. Повторный encode идентичен; SHA256 cb70338cd1cbfbf3b06350d0ffa8d52017ff69a989d07b4034bc02fc6e3f42d2. Не Rust benchmark и не реальная игровая симуляция. Размер/время растут с историей; не обещать масштабируемость до сегментации.
Raw: benchmarks/save_demo.log, save_reference.json.

## Недоработки
P0: нативная компиляция/проверка fixtures; .7b отдельный append-only WAL и архивные сегменты, snapshot без копирования всей истории, manifest/атомарная публикация и durable dedup; .7c полное воспроизведение изменений World/Agenda и исторических считываний обеспечения, recovery/fault injection, канонические state/trace cross-language; version migration rules/content fingerprints; aggregate decode budget и потоковая сериализация.
P1: async/group commit, исторические searchable projections, измерение памяти/latency/RSS при больших мирах. Ни одна прежняя функциональная задача не снята.
Следующее действие R00+.7b. См. SAVE_V1.md и SAVE_DESIGN.md.
