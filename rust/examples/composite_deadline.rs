//! Paired S2c preflight timings and checkpoint sizes with one added local deadline.
#[path = "../tests/support/s2b.rs"]
mod data;
#[path = "../tests/support/s2c.rs"]
mod links;

use darkworld_kernel_probe::save;
use std::hint::black_box;
use std::time::Instant;

const WARMUPS: usize = 32;
const REPEATS: usize = 7;
const ITERATIONS: usize = 256;

fn main() {
    let plans = [data::mixed(2), links::mixed_with_deadline(2).0];
    let sim = data::bootstrap(0);
    let basis = sim.basis();
    let mode = data::mode(&sim);
    let snapshots: [usize; 2] = std::array::from_fn(|index| {
        let mut state = data::bootstrap(0);
        state
            .execute_composite(state.basis(), data::mode(&state), plans[index].clone())
            .unwrap();
        save::encode(&state).unwrap().len()
    });
    for plan in &plans {
        for _ in 0..WARMUPS {
            black_box(sim.prepare_composite(basis, mode, plan.clone()).unwrap());
        }
    }
    println!("linked,operations,snapshot_bytes,repeat,iterations,total_prepare_ns");
    for repeat in 1..=REPEATS {
        let order = if repeat % 2 == 0 { [1, 0] } else { [0, 1] };
        for index in order {
            let plan = &plans[index];
            let mut nanos = 0;
            for _ in 0..ITERATIONS {
                let input = plan.clone();
                let start = Instant::now();
                let prepared = black_box(sim.prepare_composite(basis, mode, input).unwrap());
                nanos += start.elapsed().as_nanos();
                drop(prepared);
            }
            println!(
                "{index},{},{},{repeat},{ITERATIONS},{nanos}",
                plan.operations.len(),
                snapshots[index]
            );
        }
    }
}
