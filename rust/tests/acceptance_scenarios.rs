//! Execute the existing assertion-bearing native demos under cargo test.
//! These are subprocess integration tests, not just checks of stdout text.
use std::process::Command;

fn run(path: &str, args: &[&str]) {
    let out = Command::new(path)
        .args(args)
        .output()
        .expect("start native scenario");
    println!("scenario={path} args={args:?} exit={:?}", out.status.code());
    println!("{}", String::from_utf8_lossy(&out.stdout));
    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "native scenario failed: {path}");
}

#[test]
fn ledger() {
    run(env!("CARGO_BIN_EXE_ledger_demo"), &[]);
}
#[test]
fn materials() {
    run(env!("CARGO_BIN_EXE_materials_demo"), &[]);
}
#[test]
fn exchange() {
    run(env!("CARGO_BIN_EXE_exchange_demo"), &[]);
}
#[test]
fn property() {
    run(env!("CARGO_BIN_EXE_property_demo"), &[]);
}
#[test]
fn contracts() {
    run(env!("CARGO_BIN_EXE_contracts_demo"), &[]);
}
#[test]
fn simulation() {
    run(env!("CARGO_BIN_EXE_simulation_demo"), &[]);
}
#[test]
fn snapshot_cross_language_continuation() {
    run(env!("CARGO_BIN_EXE_save_demo"), &[]);
}
#[test]
fn scheduler_1_2_4_8_workers() {
    run(env!("CARGO_BIN_EXE_scheduler_bench"), &["256"]);
}
#[test]
fn integrated_700_events() {
    run(env!("CARGO_BIN_EXE_simulation_bench"), &["100"]);
}

// Regression smoke: these two executables used to import both simulation
// Instant and std::time::Instant under the same name (E0252).
#[test]
fn entity_benchmark_smoke() {
    run(env!("CARGO_BIN_EXE_entity_bench"), &["256"]);
}
#[test]
fn component_benchmark_smoke() {
    run(env!("CARGO_BIN_EXE_component_bench"), &["256"]);
}
