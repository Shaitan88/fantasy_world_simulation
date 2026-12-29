//! Repeatable single-threaded measurement of S2b preflight on the same touched state.
#[path = "../tests/support/s2b.rs"]
mod data;

use std::hint::black_box;
use std::time::Instant;

const WARMUPS: usize = 32;
const REPEATS: usize = 7;
const ITERATIONS: usize = 128;

fn main() {
    let plan = data::mixed(2);
    // Construction and plan cloning are outside the timed interval.
    let worlds = [data::bootstrap(0), data::bootstrap(50_000)];
    for sim in &worlds {
        for _ in 0..WARMUPS {
            black_box(
                sim.prepare_composite(sim.basis(), data::mode(sim), plan.clone())
                    .unwrap(),
            );
        }
    }
    println!("entities,operations,repeat,iterations,total_prepare_ns");
    for repeat in 1..=REPEATS {
        let order = if repeat % 2 == 0 { [1, 0] } else { [0, 1] };
        for index in order {
            let sim = &worlds[index];
            let basis = sim.basis();
            let mode = data::mode(sim);
            let mut nanos = 0;
            for _ in 0..ITERATIONS {
                let input = plan.clone();
                let start = Instant::now();
                let prepared = black_box(sim.prepare_composite(basis, mode, input).unwrap());
                nanos += start.elapsed().as_nanos();
                drop(prepared);
            }
            println!(
                "{},{},{repeat},{ITERATIONS},{nanos}",
                sim.world().records().count(),
                plan.operations.len()
            );
        }
    }
}
