//! Windows durable timings for time-limited holds and partial escrow settlement.
#[cfg(windows)]
#[path = "../tests/support/economy_opening.rs"]
mod data;
#[cfg(windows)]
#[path = "../tests/support/s6.rs"]
mod s;

#[cfg(windows)]
fn main() {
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
    println!("repeat,fund_ns,timed_ns,partial_ns,successor_ns,restart_ns,expiry_ns,export_ns,portable_bytes,hot_bytes,replayed");
    for repeat in 0..10 {
        let dir = Scratch(std::env::temp_dir().join(format!(
            "dwe-s6-bench-{}-{stamp}-{repeat}",
            std::process::id()
        )));
        let mut store = DurableSimulation::create(&dir.0, s::opening()).unwrap();
        store
            .execute(s::idle(store.simulation()), s::agreements())
            .unwrap();
        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::fund())
            .unwrap();
        let fund = start.elapsed().as_nanos();
        let start = Instant::now();
        for p in [s::timed_money(), s::timed_goods()] {
            store.execute(s::idle(store.simulation()), p).unwrap();
        }
        let timed = start.elapsed().as_nanos();
        let hot_bytes = fs::metadata(store.publish_hot_checkpoint().unwrap())
            .unwrap()
            .len();

        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::claim(305, 4, 40, s::DEBT))
            .unwrap();
        let partial = start.elapsed().as_nanos();
        assert!(store
            .execute(s::idle(store.simulation()), s::claim(307, 4, 40, s::DEBT))
            .is_err());

        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::retire())
            .unwrap();
        store
            .execute(s::idle(store.simulation()), s::claim(306, 5, 20, s::DEBT))
            .unwrap();
        let successor = start.elapsed().as_nanos();
        drop(store);

        let start = Instant::now();
        let (mut store, info) = DurableSimulation::open(&dir.0).unwrap();
        let restart = start.elapsed().as_nanos();
        assert_eq!(info.replayed, 3);
        assert_eq!(
            store
                .simulation()
                .money()
                .reservation(s::SECURITY)
                .unwrap()
                .units,
            10
        );
        assert_eq!(
            store
                .simulation()
                .contracts()
                .obligation(s::DEBT)
                .unwrap()
                .paid,
            60
        );
        store
            .execute(s::due(store.simulation()), s::event(320))
            .unwrap();
        let start = Instant::now();
        for serial in 321..=323 {
            assert!(
                store
                    .execute(s::due(store.simulation()), s::event(serial))
                    .unwrap()
                    .automatic_action
            );
        }
        let expiry = start.elapsed().as_nanos();
        assert!(store
            .simulation()
            .money()
            .reservation(s::SECURITY)
            .is_none());
        let start = Instant::now();
        let bytes = store.export_snapshot().unwrap();
        let export = start.elapsed().as_nanos();
        if repeat != 0 {
            println!("{repeat},{fund},{timed},{partial},{successor},{restart},{expiry},{export},{},{hot_bytes},{}", bytes.len(), info.replayed);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
