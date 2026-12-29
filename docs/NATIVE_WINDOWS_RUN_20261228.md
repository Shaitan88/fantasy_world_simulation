# Первая нативная проверка Windows и hotfix r2 — 28.12.2026
Источник: два присланных пользователем ZIP логов (16:12 и 16:22, Moscow +03:00). Полные логи не дублируем в проекте: они содержат пользовательские пути. Сводные числа ниже извлечены из них. Windows x64, 12 logical processors, PowerShell 5.1.26100.10248, rustc 1.101.0, x86_64-pc-windows-msvc.

## Результаты
Первый запуск: check exit 101; test stderr содержит те же ошибки компиляции, stdout пустой, итоговой строки именно для теста нет — пользователь отменил выполнение. Не доказано, что выполнялся хотя бы один тест; причину продолжительного ожидания (блокировка Cargo, процесс сборки, другая причина) логи не устанавливают. Старый runner не пометил незавершённый шаг отдельно.
Второй: 20 steps: 15 PASS, 3 FAIL (check, debug, release test), 2 ADVISORY (clippy/fmt missing). 47 Python tests OK и 8 demos OK. Оба Rust simulation_bench и scheduler_bench прошли внутренние assertions.

| workload | setup s | commit s | audit s | commits/s |
|---|---:|---:|---:|---:|
| 7000 events / 1000 cycles | 0.003326 | 0.028438 | 0.016202 | 246152.98 |
| 35000 events / 5000 cycles | 0.015918 | 0.136853 | 0.076896 | 255748.87 |

auto and stale_noop: 1000/1000, 5000/5000. Synthetic event workloads, single run; not a 500-year world run. Internal measured timings exclude Cargo and startup overhead. No valid native full suite result yet.

Scheduler (20k subjects, six waves, 79972 mutations, 1/2/4/8 worker equality asserted by native executable):
| workers | elapsed ms |
|---:|---:|
| 1 | 118.520 |
| 2 | 118.841 |
| 4 | 115.622 |
| 8 | 114.375 |

8 vs 1: ~1.036x speedup, ~3.5% time decrease. No evidence of meaningful parallel scalability from this single small synthetic workload. Snapshot/merge and task overhead may dominate, not measured separately. No controlled comparison vs Python: prior Python timing has other host and instrumentation (receipt digest). Same-hardware repeated profiles needed.

## Confirmed defects and response
- E0252 in entity_bench and component_bench: imported world Instant and std::time::Instant into same namespace. Alias std clock as WallClock, only wall duration measurements use WallClock::now; simulated birth/retirement still Instant::new. No core library/schema modifications. Two smoke tests added to acceptance_scenarios.
- Rust 1.101 shows seven deprecation warnings for AtomicU64::fetch_update. Not compile blockers. Preserve current declared MSRV Rust 1.70 and existing semantics; do not blindly replace with newer API. Later decide explicit MSRV upgrade or compatible implementation.
- Clippy and Rustfmt missing, not a bug in the engine. Optional local installation: rustup component add clippy rustfmt.
- Runner r2: separate all-target check, test build (--no-run), unit/bins, every integration target, doc tests; per command timeout (build 300s, tests 120s), regular progress messages and log sizes, START/terminal records; on timeout attempt kill only its child process tree, on cancellation record incomplete/aborted in finally when available. Skip dependent Rust tests on failed check. Hard terminal/process termination cannot guarantee finally or ZIP; logs written along the way remain.
- Re-run basic native checks first; then Full. Python tests unchanged. Current environment still has no cargo/rustc/pwsh; changes verified by diff/static checks and Python reference only; Windows runner behavior and new smoke tests pending. No new R00+ gameplay stage; same v0.7.0 snapshot format. Do not mark .6 or .7 accepted.

