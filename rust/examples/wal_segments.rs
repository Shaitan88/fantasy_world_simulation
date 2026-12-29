//! Paired restart timings with the same segmented history and three checkpoint paths.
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
    use std::path::{Path, PathBuf};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn set_marker(path: &Path, visible: bool) {
        let hidden = path.with_extension("hidden");
        if visible && !path.exists() {
            fs::rename(hidden, path).unwrap();
        } else if !visible && path.exists() {
            fs::rename(path, hidden).unwrap();
        }
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scratch =
        Scratch(std::env::temp_dir().join(format!("dwe2-segments-{}-{stamp}", std::process::id())));
    let mut store = DurableSimulation::create(&scratch.0, scenario::opening()).unwrap();
    store
        .execute_composite(data::mode(store.simulation()), scenario::deal(3))
        .unwrap();
    let mut old = None;
    let mut fresh = None;
    for frame in 2u64..=257 {
        if (frame - 1) % 32 == 0 {
            assert!(store.rotate_segment().unwrap());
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
        match frame {
            64 => old = Some(store.publish_checkpoint().unwrap()),
            224 => fresh = Some(store.publish_checkpoint().unwrap()),
            _ => {}
        }
    }
    let old = old.unwrap();
    let fresh = fresh.unwrap();
    let old_ref = old.with_extension("ref");
    let fresh_ref = fresh.with_extension("ref");
    let healthy = fs::read(&fresh).unwrap();
    let mut damaged = healthy.clone();
    damaged[44] ^= 1;
    let expected = save::encode(store.simulation()).unwrap();
    drop(store);
    let segment_sizes: Vec<_> = fs::read_dir(&scratch.0)
        .unwrap()
        .map(Result::unwrap)
        .filter(|file| {
            file.path()
                .extension()
                .is_some_and(|ext| ext == "seg" || ext == "log")
        })
        .map(|file| file.metadata().unwrap().len())
        .collect();
    eprintln!(
        "segments={} wal_bytes={} previous_snapshot_bytes={} newest_snapshot_bytes={}",
        segment_sizes.len(),
        segment_sizes.into_iter().sum::<u64>(),
        fs::metadata(&old).unwrap().len(),
        healthy.len()
    );

    println!("repeat,iteration,case,replayed,checkpoint_revision,rejected_checkpoints,open_ns");
    for repeat in 0..=7 {
        let order = [repeat % 3, (repeat + 1) % 3, (repeat + 2) % 3];
        for case in order {
            set_marker(&old_ref, case != 0);
            set_marker(&fresh_ref, case != 0);
            if case != 0 {
                fs::write(&fresh, if case == 2 { &damaged } else { &healthy }).unwrap();
            }
            for iteration in 0..if repeat == 0 { 2 } else { 4 } {
                let start = Instant::now();
                let (store, recovery) = DurableSimulation::open(&scratch.0).unwrap();
                let elapsed = start.elapsed().as_nanos();
                assert_eq!(recovery.replayed, [257, 33, 193][case]);
                assert_eq!(
                    recovery.checkpoint_revision,
                    [None, Some(226), Some(66)][case]
                );
                assert_eq!(recovery.rejected_checkpoints, u64::from(case == 2));
                assert_eq!(store.receipt(data::tx(11)).unwrap().id, data::tx(100));
                assert_eq!(save::encode(store.simulation()).unwrap(), expected);
                if repeat != 0 {
                    println!(
                        "{repeat},{iteration},{case},{},{},{},{elapsed}",
                        recovery.replayed,
                        recovery.checkpoint_revision.unwrap_or(0),
                        recovery.rejected_checkpoints
                    );
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This segmented WAL benchmark runs on Windows.");
}
