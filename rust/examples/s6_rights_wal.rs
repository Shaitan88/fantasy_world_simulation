//! Windows durable timings for succession, title shares, guarantee and enforcement.
#[cfg(windows)]
#[path = "../tests/support/economy_opening.rs"]
mod data;
#[cfg(windows)]
#[path = "../tests/support/s6_rights.rs"]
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
    println!("repeat,setup_ns,transition_ns,rights_ns,guarantee_ns,enforce_hold_ns,restart_ns,enforce_remaining_ns,export_ns,portable_bytes,hot_bytes,replayed");
    for repeat in 0..10 {
        let dir = Scratch(std::env::temp_dir().join(format!(
            "dwe-s6-rights-bench-{}-{stamp}-{repeat}",
            std::process::id()
        )));
        let mut store = DurableSimulation::create(&dir.0, s::opening()).unwrap();
        let start = Instant::now();
        for plan in s::setup() {
            store.execute(s::idle(store.simulation()), plan).unwrap();
        }
        let setup = start.elapsed().as_nanos();
        let start = Instant::now();
        for plan in s::transition() {
            store.execute(s::idle(store.simulation()), plan).unwrap();
        }
        let transition = start.elapsed().as_nanos();
        let start = Instant::now();
        for plan in s::security() {
            store.execute(s::idle(store.simulation()), plan).unwrap();
        }
        let rights = start.elapsed().as_nanos();
        let hot_bytes = fs::metadata(store.publish_hot_checkpoint().unwrap())
            .unwrap()
            .len();

        store
            .execute(s::due(store.simulation()), s::event(425))
            .unwrap();
        let start = Instant::now();
        store.execute(s::late(), s::guarantee(430, 15)).unwrap();
        let guarantee = start.elapsed().as_nanos();
        let start = Instant::now();
        store
            .execute(s::late(), s::enforce(431, s::SENIOR, 20, Some(s::HOLD)))
            .unwrap();
        let enforce_hold = start.elapsed().as_nanos();
        drop(store);

        let start = Instant::now();
        let (mut store, info) = DurableSimulation::open(&dir.0).unwrap();
        let restart = start.elapsed().as_nanos();
        assert_eq!(info.replayed, 3);
        assert!(store
            .execute(s::late(), s::enforce(433, s::JUNIOR, 30, None))
            .is_err());

        let start = Instant::now();
        store
            .execute(s::late(), s::enforce(432, s::SENIOR, 20, None))
            .unwrap();
        store
            .execute(s::late(), s::enforce(433, s::JUNIOR, 30, None))
            .unwrap();
        let enforce_remaining = start.elapsed().as_nanos();
        assert_eq!(
            store
                .simulation()
                .contracts()
                .obligation(s::SENIOR)
                .unwrap()
                .paid,
            55
        );
        assert_eq!(
            store
                .simulation()
                .contracts()
                .obligation(s::JUNIOR)
                .unwrap()
                .paid,
            30
        );
        assert_eq!(
            store
                .simulation()
                .goods()
                .asset(s::asset())
                .unwrap()
                .share(data::entity(4)),
            6000
        );
        let start = Instant::now();
        let bytes = store.export_snapshot().unwrap();
        let export = start.elapsed().as_nanos();
        if repeat != 0 {
            println!("{repeat},{setup},{transition},{rights},{guarantee},{enforce_hold},{restart},{enforce_remaining},{export},{},{hot_bytes},{}", bytes.len(), info.replayed);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
