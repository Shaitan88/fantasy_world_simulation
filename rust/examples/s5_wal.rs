//! Windows measurements for S5 account/warehouse lifecycle and one shipment.
#[cfg(windows)]
#[path = "../tests/support/economy_opening.rs"]
mod data;
#[cfg(windows)]
#[path = "../tests/support/s5.rs"]
mod s5;

#[cfg(windows)]
fn main() {
    use darkworld_kernel_probe::materials::Operation;
    use darkworld_kernel_probe::simulation::Plan;
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{
        fs,
        path::PathBuf,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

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
    println!("repeat,setup_ns,dispatch_ns,restart_suffix_ns,publish_inflight_ns,restart_hot_ns,arrive_ns,close_ns,export_ns,portable_bytes,hot_bytes,replayed_suffix,replayed_hot,skipped_bytes");
    for repeat in 0..10 {
        let dir = Scratch(std::env::temp_dir().join(format!(
            "dwe-s5-bench-{}-{stamp}-{repeat}",
            std::process::id()
        )));
        let mut store = DurableSimulation::create(&dir.0, s5::opening()).unwrap();
        let start = Instant::now();
        for plan in s5::setup() {
            store.execute(s5::idle(store.simulation()), plan).unwrap();
        }
        let setup = start.elapsed().as_nanos();
        store.publish_hot_checkpoint().unwrap();

        let start = Instant::now();
        store
            .execute(
                s5::idle(store.simulation()),
                s5::goods(205, &[3], Operation::Dispatch(s5::dispatch())),
            )
            .unwrap();
        let dispatch = start.elapsed().as_nanos();
        drop(store);

        let start = Instant::now();
        let (mut store, suffix) = DurableSimulation::open(&dir.0).unwrap();
        let restart_suffix = start.elapsed().as_nanos();
        assert_eq!(suffix.replayed, 1);
        assert!(store
            .execute(s5::idle(store.simulation()), s5::cancel())
            .is_err());
        assert_eq!(
            store
                .simulation()
                .goods()
                .transit(s5::CARGO)
                .unwrap()
                .cargo
                .units,
            3
        );
        let start = Instant::now();
        let state = store.publish_hot_checkpoint().unwrap();
        let publish = start.elapsed().as_nanos();
        let hot_bytes = fs::metadata(state).unwrap().len();
        drop(store);

        let start = Instant::now();
        let (mut store, hot) = DurableSimulation::open(&dir.0).unwrap();
        let restart_hot = start.elapsed().as_nanos();
        assert!(hot.hot_checkpoint);
        assert_eq!(hot.replayed, 0);
        store
            .execute(
                data::mode(store.simulation()),
                Plan::new(data::tx(210), data::entity(2), "opening event"),
            )
            .unwrap();
        let start = Instant::now();
        let receipt = store
            .execute(
                s5::arrival(store.simulation()),
                Plan::new(data::tx(216), data::entity(2), "arrival"),
            )
            .unwrap();
        let arrival = start.elapsed().as_nanos();
        assert!(receipt.automatic_action);
        let start = Instant::now();
        for plan in s5::clear_and_close() {
            store.execute(s5::idle(store.simulation()), plan).unwrap();
        }
        let close = start.elapsed().as_nanos();
        assert_eq!(
            store.simulation().goods().load(s5::FROM).unwrap().mass_g,
            17000
        );
        assert_eq!(
            store
                .simulation()
                .goods()
                .load(s5::DESTINATION)
                .unwrap()
                .mass_g,
            3000
        );
        let start = Instant::now();
        let portable = store.export_snapshot().unwrap();
        let export = start.elapsed().as_nanos();
        if repeat != 0 {
            println!("{repeat},{setup},{dispatch},{restart_suffix},{publish},{restart_hot},{arrival},{close},{export},{},{hot_bytes},{},{},{}", portable.len(), suffix.replayed, hot.replayed, hot.skipped_archive_bytes);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
