//! Paired volatile and durable timings for the same secured deal on Windows.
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
    use darkworld_kernel_probe::{save, wal::DurableSimulation};
    use std::fs;
    use std::hint::black_box;
    use std::path::PathBuf;
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scratch = Scratch(
        std::env::temp_dir().join(format!("dwe2-wal-bench-{}-{stamp}", std::process::id())),
    );
    fs::create_dir(&scratch.0).unwrap();
    let base = save::encode(&scenario::opening()).unwrap();
    let intent = scenario::deal(3);
    println!("repeat,iteration,volatile_commit_ns,durable_commit_ns,reopen_ns,base_bytes,frame_bytes,snapshot_bytes");
    for repeat in 0..=7 {
        let iterations = if repeat == 0 { 4 } else { 8 };
        for iteration in 0..iterations {
            let dir = scratch.0.join(format!("{repeat}-{iteration}"));
            let mut plain = save::decode(&base, None).unwrap();
            let mut store =
                DurableSimulation::create(&dir, save::decode(&base, None).unwrap()).unwrap();
            let journal = dir.join("wal.log");
            let opening_size = fs::metadata(&journal).unwrap().len();
            let a = plain
                .prepare_composite(plain.basis(), data::mode(&plain), intent.clone())
                .unwrap();
            let sim = store.simulation();
            let b = sim
                .prepare_composite(sim.basis(), data::mode(sim), intent.clone())
                .unwrap();
            let start = Instant::now();
            let receipt = black_box(plain.commit(a).unwrap());
            let plain_ns = start.elapsed().as_nanos();
            let start = Instant::now();
            let acknowledged = black_box(store.commit(b).unwrap());
            let durable_ns = start.elapsed().as_nanos();
            assert_eq!(receipt, acknowledged);
            drop(store);
            let start = Instant::now();
            let (store, recovery) = DurableSimulation::open(&dir).unwrap();
            let reopen_ns = start.elapsed().as_nanos();
            assert_eq!(recovery.replayed, 1);
            let bytes = save::encode(store.simulation()).unwrap();
            assert_eq!(bytes, save::encode(&plain).unwrap());
            drop(store);
            let frame = fs::metadata(&journal).unwrap().len() - opening_size;
            if repeat != 0 {
                println!(
                    "{repeat},{iteration},{plain_ns},{durable_ns},{reopen_ns},{},{frame},{}",
                    base.len(),
                    bytes.len()
                );
            }
        }
    }

    let dir = scratch.0.join("history");
    let mut store = DurableSimulation::create(&dir, save::decode(&base, None).unwrap()).unwrap();
    store
        .execute_composite(data::mode(store.simulation()), intent)
        .unwrap();
    for serial in 101..=132 {
        let mode = Mode::Idle {
            at: store.simulation().now(),
        };
        store
            .execute(
                mode,
                Plan::new(data::tx(serial), data::entity(2), "idle history"),
            )
            .unwrap();
    }
    let snapshot = store.publish_checkpoint().unwrap();
    let snapshot_bytes = fs::metadata(snapshot).unwrap().len();
    drop(store);
    let history_bytes = fs::metadata(dir.join("wal.log")).unwrap().len();
    for repeat in 1..=7 {
        let start = Instant::now();
        let (store, recovery) = DurableSimulation::open(&dir).unwrap();
        let reopen = start.elapsed().as_nanos();
        black_box(store);
        assert_eq!(recovery.checkpoint_revision, Some(35));
        assert_eq!(recovery.replayed, 0);
        eprintln!("history_repeat={repeat} history_frames=33 history_wal_bytes={history_bytes} history_snapshot_bytes={snapshot_bytes} history_reopen_ns={reopen}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This durable journal benchmark runs on Windows.");
}
