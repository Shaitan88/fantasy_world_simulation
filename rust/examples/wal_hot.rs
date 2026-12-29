//! Paired cold-process measurements against the same WAL and same snapshot cut.
#[cfg(windows)]
#[path = "../tests/support/s2b.rs"]
mod data;
#[cfg(windows)]
#[path = "../tests/support/watch.rs"]
mod links;
#[cfg(windows)]
#[path = "../tests/support/s2d.rs"]
mod scenario;

#[cfg(windows)]
fn main() {
    use darkworld_kernel_probe::simulation::{Mode, Plan};
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{io, time::Instant};

    let mut args = std::env::args().skip(1);
    let command = args.next().expect("build/measure");
    let dir = args.next().expect("WAL directory");
    if command == "build" {
        let covered: u64 = args.next().expect("covered frame count").parse().unwrap();
        let mut store = DurableSimulation::create(dir, scenario::opening()).unwrap();
        store
            .execute_composite(data::mode(store.simulation()), scenario::deal(3))
            .unwrap();
        for frame in 2..=covered + 32 {
            if (frame - 1) % 128 == 0 {
                store.rotate_segment().unwrap();
            }
            let mode = Mode::Idle {
                at: store.simulation().now(),
            };
            store
                .execute(
                    mode,
                    Plan::new(data::tx(99 + frame), data::entity(2), "idle history"),
                )
                .unwrap();
            if frame == covered {
                store.publish_checkpoint().unwrap();
                store.publish_hot_checkpoint().unwrap();
            }
        }
        store.verify_archive().unwrap();
    } else if command == "measure" {
        let start = Instant::now();
        let (store, info) = DurableSimulation::open(dir).unwrap();
        let micros = start.elapsed().as_micros();
        assert_eq!(info.replayed, 32);
        println!(
            "{micros},{},{},{},{},{}",
            info.hot_checkpoint,
            info.checkpoint_revision.unwrap(),
            info.skipped_archive_frames,
            info.skipped_archive_bytes,
            store.simulation().journal().len()
        );
        // Keep the live state resident while the parent reads Windows process counters.
        io::stdin().read_line(&mut String::new()).unwrap();
        std::hint::black_box(&store);
    } else {
        panic!("unknown command");
    }
}

#[cfg(not(windows))]
fn main() {}
