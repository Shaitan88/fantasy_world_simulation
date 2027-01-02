# Нативная приёмка

## Linux x86_64 — v0.7.8, S7–S8

Из корня проекта с Rust stable, Rust 1.70.0 и Python 3:

```bash
cargo fetch --locked --manifest-path rust/Cargo.toml --target x86_64-unknown-linux-gnu
cargo +1.70.0 fetch --locked --manifest-path rust/Cargo.toml --target x86_64-unknown-linux-gnu
python -m unittest test_profiles test_native_runner -v
python run_native_checks.py --full --python-reference --clippy --format-check
cargo +1.70.0 test --manifest-path rust/Cargo.toml --offline --all-targets
cargo clippy --manifest-path rust/Cargo.toml --offline --all-targets -- -D warnings
```

Linux проверяет обычные снимки, продолжение кампании, единственного писателя,
контрольные точки, обрывы сегментов и остановку между коммитами посреди дня.
Второй `fetch` заполняет кэш старого Cargo перед офлайн-проверкой MSRV.
Отчёт запуска находится в `native_check_logs/`.
Тяжёлый ресурсный прогон WAL запускается отдельно через
`benchmarks/v0.7.8/run_s8_durability_linux.sh`. В нём проверяются
бюджеты памяти и восстановление крупной базы с 200 000 кадров.

## Историческая приёмка v0.7.0 (Windows)
Это пакет проверки текущего Rust-кандидата, а не новый игровой релиз. Hotfix r2: исправлены два benchmark binaries (E0252), core library не изменена. 20 integration tests, включая 11 сценариев, и все прежние тесты. Нет внешних Cargo dependencies.

## Запуск (runner r3)
Новая версия использует Python 3 subprocess, который надёжно отдаёт код процесса; Rust-код не изменён после r2. PowerShell launcher оставлен для совместимости, но предпочтительный прямой запуск: `python run_native_checks.py`. Python 3 необходим для runner; подтверждён на ПК пользователя.

```powershell
python run_native_checks.py
python run_native_checks.py --full --python-reference --clippy --format-check
```
Опции `--build-timeout-seconds`, `--test-timeout-seconds` (10..3600); self-test: `python -m unittest -v test_native_runner`.

## Старый интерфейс PowerShell (совместимый launcher)
1. Распаковать ZIP **целиком** в отдельную папку, например C:\projects\engine2-v070-checks. Не запускать прямо из ZIP, не поверх старого Python проекта.
2. Установить Rust stable (при необходимости через https://rustup.rs/, Windows MSVC toolchain и необходимые C++ Build Tools, если установщик их потребует). Проверить `rustc -V` и `cargo -V`.
3. Открыть PowerShell в распакованной папке, где лежат run_checks.ps1 и rust/.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\run_checks.ps1
```

Bypass применяется к этому процессу, не меняет постоянную политику Windows. Скрипт выполняет cargo check --all-targets, cargo test --all-targets --no-run, затем unit/bins, каждый integration target отдельно и doc tests с --offline, --nocapture, --test-threads=1 и RUST_BACKTRACE=1. После неудачного check зависимые Rust-тесты пропускаются. Сборка ограничена 300 секундами на команду, тесты — 120 секундами; -BuildTimeoutSeconds и -TestTimeoutSeconds настраиваются. При ожидании каждые 10 секунд записывается heartbeat, при превышении лимита runner пытается остановить только своё дерево процессов; TIMEOUT считается провалом обязательного шага. При отмене по возможности пишется ABORTED/INCOMPLETE; при жёстком закрытии терминала finally и ZIP не гарантируются. Отсутствие компилятора, ошибка сборки, panic, ненулевой exit code — FAIL. Cargo может создать Cargo.lock и rust/target; исходники не переписываются.

Расширенная проверка (после базовой или сразу, если хочется):
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\run_checks.ps1 -Full -PythonReference -Clippy -FormatCheck
```
-Full: весь набор в release + 7000/35000 общих commit + scheduler 20k entities на 1/2/4/8 workers. Это микронагрузка, не века игрового мира.
-PythonReference: необязательный Python 3; 47 существующих unittest и 8 эталонных демонстраций. При запросе отсутствие Python/падение считается неуспехом выбранной проверки.
-Clippy и -FormatCheck: дополнительные диагностические шаги (ADVISORY, не меняют итог по функциональным тестам). В прежних исходниках компактное форматирование; rustfmt --check может показать много различий. Не запускайте cargo fmt для автоисправления до разбора логов.

## Что отправить
В native_check_logs появится папка с точным временем запуска и ZIP native-check-*.zip. **Пришлите весь ZIP даже при ошибке сборки**. Если упаковка не удалась, пришлите папку/файлы отдельно, прежде всего summary.txt и логи неудачных шагов.
- results.json / results.jsonl: машиночитаемые коды завершения и статусы.
- summary.txt: START/PASS/FAIL/SKIP/ADVISORY/TIMEOUT/ABORTED, код выхода, время каждого шага и общий итог.
- environment.txt, 01_rustc_version, 02_cargo_version: версия инструментов, ОС, разрядность, число логических процессоров.
- *.stdout.log / *.stderr.log: полные выводы (Rust backtraces и ошибки компиляции отдельно).
- *.command.txt: точная команда каждого шага.
Нет сбора сохранений, переменных окружения с секретами или файлов вне проекта, но команды и компилятор могут показывать локальные пути. Перед отправкой при необходимости проверьте содержимое.

Если PowerShell недоступен, из rust/:
```powershell
cargo check --offline --all-targets 2>&1 | Tee-Object check.log
cargo test --offline --all-targets -- --nocapture --test-threads=1 2>&1 | Tee-Object test.log
cargo test --offline --test acceptance_r006 -- --nocapture --test-threads=1
cargo test --offline --test acceptance_snapshot -- --nocapture --test-threads=1
cargo test --offline --test acceptance_scenarios -- --nocapture --test-threads=1
```
Последний код выхода команды Cargo доступен как `$LASTEXITCODE`. Первый скрипт предпочтительнее: не требует вручную собирать журналы.

## Матрица
- Старые unit/integration: RNG golden, entity identity/handles, sparse components, календарь/agenda, deterministic waves.
- acceptance_r006 (5): четыре seed и 4000 переводов с независимой моделью, u64/u128/авторизация/stale basis/opening funds, 500 физических операций с независимой моделью, отказы общего планировщика (byte equality), реальное отклонение capacity после денежного preflight и допустимый повтор.
- acceptance_scenarios (11): ledger, materials, exchange, property, contracts, simulation, snapshot cross-language (продолжение mid до final byte-for-byte, item/recurrence), scheduler workers, 700 commit, entity/component benchmark smoke.
- acceptance_snapshot (4): все три golden файла, runtime lease isolation, 5592 среза и 256 детерминированных повреждений, header errors, payload с пересчитанной checksum, save/load и запрет overwrite.
- Full: 7000 и 35000 commit; release и отдельный scheduler benchmark. Не доказывает производительность всего будущего мира; для этого понадобятся workloads доменных систем.

## Статус приёмки
Первый Windows запуск подтвердил 47 Python unittest, 8 Python demos, 7000/35000 нативных транзакций и scheduler equality; полная сборка и тесты заблокированы E0252. Hotfix r2 не компилировался/не исполнялся в авторской среде (cargo/rustc/pwsh отсутствуют). См. NATIVE_WINDOWS_RUN_20261228.md. Повторный запуск обязателен. Не закрывать R00+.6 до разбора логов. См. R00PLUS6_OPEN.md.

### Результаты r2 и исправление r3
Три Windows check успешно завершились; r2 потерял ExitCode, поэтому ложно отметил FAIL и пропустил Rust test. 47 Python tests, 8 demos выводят успешные результаты; Clippy завершился с warnings, fmt показал diff. См. NATIVE_WINDOWS_RUN_R2_20261228.md. Новый runner self-tests 8/8 в Linux; Windows-specific cleanup не проверен.

## v0.7.1 update
v0.7.0 native acceptances passed on user Windows; this file's earlier status is historical.
New targeted tests are in existing suites, automatically discovered by runner r3.
Optional `python run_profiles.py --quick` produces separate ZIP inside profile_runs.
GitHub Actions defines two Windows x64 jobs: stable acceptance and Rust 1.70.0.
The stable job runs the native regression, then checks rustfmt and Clippy as
required steps. The remote workflow has no run from this extracted workspace.

## Историческая приёмка v0.7.1 до S1.1
v0.7.1 Windows mandatory gate PASS (61 debug, 61 release, 47 Python, 8 demos). fmt advisory; 2 Clippy warnings. Quick 13/13 and extended 69/69. See NATIVE_ACCEPTANCE_V071.md and ../ROADMAP_ENGINE2.md. Earlier statuses here are historical.
