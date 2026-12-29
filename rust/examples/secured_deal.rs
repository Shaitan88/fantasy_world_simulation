//! Full secured-deal path with a paired rejection in the last preparation step.
#[path = "../tests/support/s2b.rs"]
mod data;
#[path = "../tests/support/watch.rs"]
mod links;
#[path = "../tests/support/s2d.rs"]
mod scenario;

use darkworld_kernel_probe::composite::ExecuteError;
use darkworld_kernel_probe::save;
use darkworld_kernel_probe::simulation::{Error, Prepared};
use darkworld_kernel_probe::timeline::QueueError;
use std::hint::black_box;
use std::time::Instant;

const WARMUPS: usize = 32;
const REPEATS: usize = 7;
const ITERATIONS: usize = 128;

fn main() {
    let snapshot = save::encode(&scenario::opening()).unwrap();
    let valid = scenario::deal(3);
    let invalid = scenario::deal(1);
    let mut rows = Vec::new();
    let mut end_sizes = None;
    for repeat in 0..=REPEATS {
        let iterations = if repeat == 0 { WARMUPS } else { ITERATIONS };
        for iteration in 0..iterations {
            let mut sim = save::decode(&snapshot, None).unwrap();
            let basis = sim.basis();
            let mode = data::mode(&sim);
            let accepted = valid.clone();
            let rejected = invalid.clone();
            let start = Instant::now();
            let error = black_box(sim.prepare_composite(basis, mode, rejected)).unwrap_err();
            let reject_ns = start.elapsed().as_nanos();
            assert_eq!(
                error,
                ExecuteError::Simulation(Error::Queue(QueueError::CurrentEvent))
            );
            assert_eq!(sim.basis(), basis);
            let start = Instant::now();
            let staged = black_box(sim.prepare_composite(basis, mode, accepted).unwrap());
            let prepare_ns = start.elapsed().as_nanos();
            let start = Instant::now();
            black_box(sim.commit(staged).unwrap());
            let commit_ns = start.elapsed().as_nanos();
            if end_sizes.is_none() {
                end_sizes = Some(save::encode(&sim).unwrap().len());
            }
            if repeat != 0 {
                rows.push((repeat, iteration, prepare_ns, commit_ns, reject_ns));
            }
        }
    }
    eprintln!("opening_snapshot_bytes={} committed_snapshot_bytes={} prepared_inline_bytes={} operations={}",
        snapshot.len(), end_sizes.unwrap(), std::mem::size_of::<Prepared>(), valid.operations.len());
    println!("repeat,iteration,prepare_ns,commit_ns,reject_ns");
    for (repeat, iteration, prepare, commit, reject) in rows {
        println!("{repeat},{iteration},{prepare},{commit},{reject}");
    }
}
