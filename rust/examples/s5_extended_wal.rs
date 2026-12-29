//! Windows durable timing through definitions, work, loss and arrival.
#[cfg(windows)]
#[path = "../tests/support/economy_opening.rs"]
mod data;
#[cfg(windows)]
#[path = "../tests/support/s5_extended.rs"]
mod s;

#[cfg(windows)]
fn main() {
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
    println!("repeat,definitions_ns,succession_ns,inputs_ns,start_work_ns,open_work_ns,finish_work_ns,dispatch_ns,incidents_ns,open_incidents_ns,arrive_ns,export_ns,portable_bytes,work_state_bytes,replayed_work,replayed_incidents");
    for repeat in 0..10 {
        let dir = Scratch(std::env::temp_dir().join(format!(
            "dwe-s5-extended-bench-{}-{stamp}-{repeat}",
            std::process::id()
        )));
        let mut store = DurableSimulation::create(&dir.0, s::opening()).unwrap();
        let start = Instant::now();
        for plan in s::setup() {
            store.execute(s::idle(store.simulation()), plan).unwrap();
        }
        let definitions = start.elapsed().as_nanos();
        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::retire())
            .unwrap();
        for plan in s::assume() {
            store.execute(s::idle(store.simulation()), plan).unwrap();
        }
        let succession = start.elapsed().as_nanos();
        let start = Instant::now();
        for plan in s::inputs() {
            store.execute(s::idle(store.simulation()), plan).unwrap();
        }
        let inputs = start.elapsed().as_nanos();
        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::work())
            .unwrap();
        let start_work = start.elapsed().as_nanos();
        let work_state_bytes = fs::metadata(store.publish_hot_checkpoint().unwrap())
            .unwrap()
            .len();
        drop(store);

        let start = Instant::now();
        let (mut store, work) = DurableSimulation::open(&dir.0).unwrap();
        let open_work = start.elapsed().as_nanos();
        assert_eq!(work.replayed, 0);
        assert!(store.simulation().goods().work(data::tx(317)).is_some());
        store
            .execute(
                s::due(store.simulation()),
                Plan::new(data::tx(318), data::entity(2), "opening event"),
            )
            .unwrap();
        let start = Instant::now();
        let receipt = store
            .execute(
                s::due(store.simulation()),
                Plan::new(data::tx(319), data::entity(2), "production completed"),
            )
            .unwrap();
        let finish_work = start.elapsed().as_nanos();
        assert!(receipt.automatic_action);
        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::ship())
            .unwrap();
        let dispatch = start.elapsed().as_nanos();
        store.publish_hot_checkpoint().unwrap();

        let start = Instant::now();
        store
            .execute(s::idle(store.simulation()), s::loss(321, 3, s::SHIPMENT))
            .unwrap();
        store
            .execute(s::idle(store.simulation()), s::delay())
            .unwrap();
        let incidents = start.elapsed().as_nanos();
        drop(store);

        let start = Instant::now();
        let (mut store, loss) = DurableSimulation::open(&dir.0).unwrap();
        let open_incidents = start.elapsed().as_nanos();
        assert_eq!(loss.replayed, 2);
        let start = Instant::now();
        let receipt = store
            .execute(
                s::due(store.simulation()),
                Plan::new(data::tx(322), data::entity(2), "delayed arrival"),
            )
            .unwrap();
        let arrive = start.elapsed().as_nanos();
        assert!(receipt.automatic_action);
        assert_eq!(receipt.at, data::time(12));
        assert_eq!(
            store.simulation().goods().lot(s::SHIPMENT).unwrap().units,
            5
        );
        assert_eq!(store.simulation().goods().lost_mass(), 2000);
        let start = Instant::now();
        let portable_bytes = store.export_snapshot().unwrap().len();
        let export = start.elapsed().as_nanos();
        if repeat != 0 {
            println!("{repeat},{definitions},{succession},{inputs},{start_work},{open_work},{finish_work},{dispatch},{incidents},{open_incidents},{arrive},{export},{portable_bytes},{work_state_bytes},{},{}",work.replayed,loss.replayed);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
