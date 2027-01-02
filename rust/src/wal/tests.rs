use super::*;
use crate::components::{AccessPlan, Change, ComponentId, Mutation, Scope, Value, Vitality};
use crate::contracts::{ObligationId, Security};
use crate::ledger::AccountId;
use crate::simulation::{ComponentBatch, Watch};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[path = "../../tests/support/s2b.rs"]
mod data;
#[path = "../../tests/support/watch.rs"]
mod links;
#[path = "../../tests/support/s2d.rs"]
mod scenario;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("dwe2-wal-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn db(&self) -> PathBuf {
        self.0.join("db")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct KillOnDrop(Child);
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn first_deal(store: &mut DurableSimulation) -> Receipt {
    let mode = data::mode(store.simulation());
    store.execute_composite(mode, scenario::deal(3)).unwrap()
}

fn step(store: &mut DurableSimulation, n: u64) -> Receipt {
    let mode = data::mode(store.simulation());
    store
        .execute(mode, Plan::new(data::tx(n), data::entity(2), "next event"))
        .unwrap()
}

fn debt_and_assets(store: &DurableSimulation) {
    let sim = store.simulation();
    assert_eq!(
        sim.journal()
            .iter()
            .filter(|row| row.receipt.id == data::tx(100))
            .count(),
        1
    );
    assert_eq!(sim.money().balance(AccountId(1)).unwrap().raw(), 110);
    assert_eq!(sim.money().balance(AccountId(2)).unwrap().raw(), 10);
    let obligation = ObligationId(1);
    let key = Security::Lien(scenario::collateral());
    assert_eq!(sim.contracts().pledged_to(key), Some(obligation));
    let collateral = sim.goods().asset(scenario::collateral()).unwrap();
    assert_eq!(collateral.title.lien, Some(data::entity(3)));
    let workshop = sim.goods().asset(scenario::workshop()).unwrap();
    assert_eq!(workshop.title.owner, data::entity(2));
    assert_eq!(workshop.title.holder, data::entity(3));
    let deadline = data::event(3, 0).key;
    assert_eq!(
        sim.watch(deadline),
        Some(Watch::Deadline {
            obligation,
            due: data::time(20)
        })
    );
    assert_eq!(sim.agenda().get(deadline).unwrap().spec.at, data::time(21));
    sim.audit().unwrap();
}

fn stop_at(path: &Path) -> ! {
    fs::write(path.join("ready"), b"at requested boundary").unwrap();
    loop {
        thread::park();
    }
}

#[test]
#[ignore = "subprocess fixture driven by the crash tests"]
fn fault_child() {
    let dir = PathBuf::from(std::env::var_os("DWE_WAL_TEST_DB").expect("fault database"));
    let fault = std::env::var("DWE_WAL_TEST_FAULT").unwrap();
    let (mut store, _) = DurableSimulation::open(&dir).unwrap();
    match fault.as_str() {
        "before-append" | "before-sync" | "after-sync" => {
            let sim = store.simulation();
            let prepared = sim
                .prepare_composite(sim.basis(), data::mode(sim), scenario::deal(3))
                .unwrap();
            store
                .commit_with(
                    prepared,
                    |journal, frame| {
                        if fault == "before-append" {
                            stop_at(&dir);
                        }
                        journal.write_all(frame)?;
                        if fault == "before-sync" {
                            stop_at(&dir);
                        }
                        journal.sync_all()
                    },
                    || stop_at(&dir),
                )
                .unwrap();
        }
        "ack" => {
            assert_eq!(first_deal(&mut store).id, data::tx(100));
            stop_at(&dir);
        }
        "checkpoint" => {
            first_deal(&mut store);
            store.publish_checkpoint().unwrap();
            step(&mut store, 101);
            let next = save::encode(store.simulation()).unwrap();
            let mut temp = File::create(dir.join("checkpoint.tmp")).unwrap();
            temp.write_all(&next[..next.len() / 2]).unwrap();
            temp.sync_all().unwrap();
            stop_at(&dir);
        }
        "segment-temp" | "segment-empty" => {
            first_deal(&mut store);
            store
                .rotate_with(|temp, path, header| {
                    if fault == "segment-temp" {
                        let mut file = File::create(temp)?;
                        file.write_all(&header[..header.len() / 2])?;
                        file.sync_all()?;
                    } else {
                        publish(temp, path, header)?;
                    }
                    stop_at(&dir);
                })
                .unwrap();
        }
        _ => {
            assert_eq!(first_deal(&mut store).id, data::tx(100));
            if fault == "hot-torn" {
                store.publish_hot_checkpoint().unwrap();
            }
            if fault == "segment-torn" {
                assert!(store.rotate_segment().unwrap());
            }
            let sim = store.simulation();
            let next = sim
                .prepare(
                    sim.basis(),
                    data::mode(sim),
                    Plan::new(data::tx(101), data::entity(2), "torn event"),
                )
                .unwrap();
            store
                .commit_with(
                    next,
                    |journal, frame| {
                        let position = match fault.as_str() {
                            "header" => FRAME_HEADER / 2,
                            "payload" | "segment-torn" | "hot-torn" => {
                                FRAME_HEADER + (frame.len() - FRAME_HEADER - FRAME_END.len()) / 2
                            }
                            "footer" => frame.len() - 3,
                            _ => panic!("unknown boundary"),
                        };
                        journal.write_all(&frame[..position])?;
                        journal.sync_all()?;
                        stop_at(&dir);
                    },
                    || {},
                )
                .unwrap();
        }
    }
    panic!("fault fixture returned a receipt");
}

fn kill_at(dir: &Path, fault: &str) {
    let mut child = KillOnDrop(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "wal::tests::fault_child",
                "--ignored",
                "--nocapture",
            ])
            .env("DWE_WAL_TEST_DB", dir)
            .env("DWE_WAL_TEST_FAULT", fault)
            .stdin(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !dir.join("ready").exists() {
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "{fault} exited before barrier"
        );
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{fault} failed to reach barrier"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(DurableSimulation::open(dir), Err(Error::Io(_))));
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
}

#[test]
fn acknowledged_deal_replays_once_when_next_header_payload_or_footer_is_torn() {
    let mut clean = scenario::opening();
    clean
        .execute_composite(clean.basis(), data::mode(&clean), scenario::deal(3))
        .unwrap();
    let expected = save::encode(&clean).unwrap();
    for fault in ["header", "payload", "footer"] {
        let scratch = Scratch::new();
        let dir = scratch.db();
        drop(DurableSimulation::create(&dir, scenario::opening()).unwrap());
        kill_at(&dir, fault);
        let file = dir.join("wal.log");
        let length_with_tail = fs::metadata(&file).unwrap().len();
        let (mut store, recovery) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(recovery.replayed, 1, "{fault}");
        assert!(recovery.discarded_tail_bytes > 0, "{fault}");
        assert_eq!(store.simulation().journal().len(), 3);
        assert!(store.receipt(data::tx(101)).is_none());
        assert_eq!(save::encode(store.simulation()).unwrap(), expected);
        debt_and_assets(&store);
        let mode = data::mode(store.simulation());
        assert!(matches!(
            store.execute_composite(mode, scenario::deal(3)),
            Err(Error::Plan(ExecuteError::Simulation(
                simulation::Error::Duplicate
            )))
        ));
        drop(store);
        assert_eq!(
            fs::metadata(&file).unwrap().len() + recovery.discarded_tail_bytes,
            length_with_tail
        );
        let (mut resumed, again) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(
            again,
            Recovery {
                replayed: 1,
                ..Recovery::default()
            }
        );
        step(&mut resumed, 101);
        assert!(step(&mut resumed, 102).automatic_action);
        let after = save::encode(resumed.simulation()).unwrap();
        drop(resumed);
        let (restored, recovery) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(recovery.replayed, 3);
        assert_eq!(save::encode(restored.simulation()).unwrap(), after);
        assert_eq!(
            restored
                .simulation()
                .contracts()
                .obligation(ObligationId(1))
                .unwrap()
                .late_count,
            1
        );
    }
}

#[test]
fn complete_frames_recover_before_apply_and_after_acknowledgement() {
    for fault in ["after-sync", "ack"] {
        let scratch = Scratch::new();
        let dir = scratch.db();
        drop(DurableSimulation::create(&dir, scenario::opening()).unwrap());
        kill_at(&dir, fault);
        let (store, recovery) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(
            recovery,
            Recovery {
                replayed: 1,
                ..Recovery::default()
            }
        );
        assert!(store.receipt(data::tx(100)).is_some());
        debt_and_assets(&store);
    }
}

#[test]
fn interruption_before_sync_has_no_acknowledgement_and_no_duplicate() {
    for fault in ["before-append", "before-sync"] {
        let scratch = Scratch::new();
        let dir = scratch.db();
        let opening = scenario::opening();
        let before = save::encode(&opening).unwrap();
        drop(DurableSimulation::create(&dir, opening).unwrap());
        kill_at(&dir, fault);
        let (store, recovery) = DurableSimulation::open(&dir).unwrap();
        if fault == "before-append" || recovery.replayed == 0 {
            assert_eq!(recovery.replayed, 0);
            assert!(store.receipt(data::tx(100)).is_none());
            assert_eq!(save::encode(store.simulation()).unwrap(), before);
        } else {
            assert_eq!(recovery.replayed, 1);
            debt_and_assets(&store);
        }
    }
}

#[test]
fn ambiguous_sync_error_blocks_retry_and_reopen_resolves_outcome() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    let sim = store.simulation();
    let before = save::encode(sim).unwrap();
    let prepared = sim
        .prepare_composite(sim.basis(), data::mode(sim), scenario::deal(3))
        .unwrap();
    let error = store.commit_with(
        prepared,
        |journal, frame| {
            journal.write_all(frame)?;
            journal.sync_all()?;
            Err(io::Error::new(
                io::ErrorKind::Other,
                "ambiguous sync result",
            ))
        },
        || {},
    );
    assert!(matches!(error, Err(Error::Io(_))));
    assert_eq!(save::encode(store.simulation()).unwrap(), before);
    assert!(matches!(
        store.execute_composite(data::mode(store.simulation()), scenario::deal(3)),
        Err(Error::RecoveryRequired)
    ));
    assert!(matches!(
        store.publish_checkpoint(),
        Err(Error::RecoveryRequired)
    ));
    drop(store);
    let (store, recovery) = DurableSimulation::open(&dir).unwrap();
    assert_eq!(recovery.replayed, 1);
    debt_and_assets(&store);
}

#[test]
fn invalid_preflight_and_foreign_prepared_write_no_frame_and_lock_is_exclusive() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    assert!(matches!(DurableSimulation::open(&dir), Err(Error::Io(_))));
    assert!(matches!(
        DurableSimulation::create(&dir, scenario::opening()),
        Err(Error::Io(_))
    ));
    let foreign = scenario::opening();
    let p = foreign
        .prepare_composite(foreign.basis(), data::mode(&foreign), scenario::deal(3))
        .unwrap();
    assert!(matches!(
        store.commit(p),
        Err(Error::State(simulation::Error::ForeignBasis))
    ));
    assert!(matches!(
        store.execute_composite(data::mode(store.simulation()), scenario::deal(1)),
        Err(Error::Plan(ExecuteError::Simulation(
            simulation::Error::Queue(crate::timeline::QueueError::CurrentEvent)
        )))
    ));
    drop(store);
    assert_eq!(
        fs::metadata(dir.join("wal.log")).unwrap().len(),
        LOG_HEADER as u64
    );
    let (mut opened, recovery) = DurableSimulation::open(&dir).unwrap();
    assert_eq!(recovery, Recovery::default());
    first_deal(&mut opened);
}

#[test]
fn interior_damage_or_forged_owner_effect_leaves_file_intact() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    first_deal(&mut store);
    step(&mut store, 101);
    drop(store);
    let file = dir.join("wal.log");
    let clean = fs::read(&file).unwrap();
    for index in [
        LOG_HEADER + 24,
        LOG_HEADER + FRAME_HEADER,
        LOG_HEADER + FRAME_HEADER + 10,
    ] {
        let mut corrupt = clean.clone();
        corrupt[index] ^= 1;
        fs::write(&file, &corrupt).unwrap();
        assert!(
            matches!(DurableSimulation::open(&dir), Err(Error::Corrupt { offset }) if offset == LOG_HEADER as u64)
        );
        assert_eq!(fs::read(&file).unwrap(), corrupt);
    }
    let mut oversized = clean.clone();
    let frame = &mut oversized[LOG_HEADER..LOG_HEADER + FRAME_HEADER];
    frame[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    let digest = save::checksum(&frame[..36], &[]);
    frame[36..44].copy_from_slice(&digest.to_le_bytes());
    fs::write(&file, &oversized).unwrap();
    assert!(
        matches!(DurableSimulation::open(&dir), Err(Error::Corrupt { offset }) if offset == LOG_HEADER as u64)
    );
    assert_eq!(fs::read(&file).unwrap(), oversized);

    let base = scenario::opening();
    let mut record = base
        .prepare_composite(base.basis(), data::mode(&base), scenario::deal(3))
        .unwrap()
        .wal_record();
    record.goods.as_mut().unwrap().loss_mass_g = 1;
    let forged = encode_frame(base.key().raw(), &record).unwrap();
    let bytes = [clean[..LOG_HEADER].as_ref(), forged.as_slice()].concat();
    fs::write(&file, &bytes).unwrap();
    assert!(matches!(
        DurableSimulation::open(&dir),
        Err(Error::ReplayMismatch { revision: 3 })
    ));
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn interrupted_checkpoint_keeps_previous_generation_and_does_not_change_replay() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    drop(DurableSimulation::create(&dir, scenario::opening()).unwrap());
    kill_at(&dir, "checkpoint");
    let old = dir.join("checkpoint-00000000000000000003.snap");
    let bytes = fs::read(&old).unwrap();
    assert!(dir.join("checkpoint.tmp").is_file());
    let (store, recovery) = DurableSimulation::open(&dir).unwrap();
    assert_eq!(recovery.replayed, 1);
    assert_eq!(recovery.checkpoint_revision, Some(3));
    let published = store.publish_checkpoint().unwrap();
    assert_ne!(published, old);
    assert_eq!(store.publish_checkpoint().unwrap(), published);
    assert_eq!(fs::read(&old).unwrap(), bytes);
    assert_eq!(
        save::encode(store.simulation()).unwrap(),
        fs::read(published).unwrap()
    );
}

#[test]
fn replay_rebuilds_normalized_component_scope_and_compares_world_effects() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    let sim = store.simulation();
    let actor = data::entity(2);
    let scope = Scope::entities([actor]);
    let access = AccessPlan::new(&[], &[ComponentId::Vitality]).unwrap();
    let snapshot = sim
        .world()
        .snapshot_scoped(&access, &scope, None, &[])
        .unwrap();
    let mut plan = Plan::new(data::tx(91), actor, "set vitality");
    plan.components.push(ComponentBatch {
        snapshot,
        mutations: vec![Mutation {
            entity: actor,
            change: Change::Set(Value::Vitality(Vitality {
                current: 7,
                maximum: 10,
            })),
        }],
    });
    let mode = data::mode(sim);
    store.execute(mode, plan).unwrap();
    let bytes = save::encode(store.simulation()).unwrap();
    drop(store);
    let (restored, recovery) = DurableSimulation::open(dir).unwrap();
    assert_eq!(recovery.replayed, 1);
    assert_eq!(save::encode(restored.simulation()).unwrap(), bytes);
}

fn segment_file(dir: &Path, revision: u64) -> PathBuf {
    dir.join(format!("wal-{revision:020}.seg"))
}

#[test]
fn stops_at_segment_boundary_preserve_acknowledged_deal_and_appendable_tail() {
    for fault in ["segment-temp", "segment-empty", "segment-torn"] {
        let scratch = Scratch::new();
        let dir = scratch.db();
        drop(DurableSimulation::create(&dir, scenario::opening()).unwrap());
        kill_at(&dir, fault);
        let past = fs::read(dir.join("wal.log")).unwrap();
        let (mut store, recovery) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(recovery.replayed, 1, "{fault}");
        assert_eq!(recovery.discarded_tail_bytes > 0, fault == "segment-torn");
        debt_and_assets(&store);
        assert!(store.receipt(data::tx(101)).is_none());
        assert_eq!(store.rotate_segment().unwrap(), fault == "segment-temp");
        assert!(!store.rotate_segment().unwrap());
        assert_eq!(step(&mut store, 101).revision, 4);
        assert_eq!(
            store.location_for_tx(data::tx(101)).unwrap().segment_start,
            4
        );
        assert_eq!(
            store.location_for_tx(data::tx(100)).unwrap().segment_start,
            3
        );
        assert_eq!(
            store.location_for_tx(data::tx(11)),
            store.location_for_tx(data::tx(100))
        );
        let snapshot = save::encode(store.simulation()).unwrap();
        drop(store);
        assert_eq!(fs::read(dir.join("wal.log")).unwrap(), past);
        let (restored, again) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(again.replayed, 2);
        assert_eq!(again.discarded_tail_bytes, 0);
        assert_eq!(save::encode(restored.simulation()).unwrap(), snapshot);
        assert_eq!(
            restored.location_at_revision(4),
            restored.location_for_tx(data::tx(101))
        );
    }
}

#[test]
fn newest_checkpoint_skips_covered_frames_and_keeps_archived_txid_index() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    let first = first_deal(&mut store);
    assert!(store.rotate_segment().unwrap());
    store.publish_checkpoint().unwrap();
    let next = step(&mut store, 101);
    store.publish_checkpoint().unwrap();
    assert!(store.rotate_segment().unwrap());
    let last = step(&mut store, 102);
    assert!(last.automatic_action);
    let bytes = save::encode(store.simulation()).unwrap();
    drop(store);

    let (mut recovered, info) = DurableSimulation::open(&dir).unwrap();
    assert_eq!(info.checkpoint_revision, Some(next.revision));
    assert_eq!(info.replayed, 1);
    assert_eq!(save::encode(recovered.simulation()).unwrap(), bytes);
    assert_eq!(recovered.receipt_at_revision(first.revision), Some(&first));
    assert_eq!(recovered.receipt(data::tx(100)), Some(&first));
    for id in [10, 11, 25, 40] {
        assert_eq!(recovered.receipt(data::tx(id)), Some(&first));
        assert_eq!(
            recovered.location_for_tx(data::tx(id)),
            recovered.location_at_revision(first.revision)
        );
    }
    assert_eq!(
        recovered
            .location_at_revision(next.revision)
            .unwrap()
            .segment_start,
        next.revision
    );
    assert_eq!(
        recovered
            .location_at_revision(last.revision)
            .unwrap()
            .segment_start,
        last.revision
    );
    assert!(recovered.receipt(data::tx(3)).is_some());
    assert!(recovered.location_for_tx(data::tx(3)).is_none());
    // An attachment TxId from a closed segment is still reserved after loading a newer snapshot.
    let mode = Mode::Idle {
        at: recovered.simulation().now(),
    };
    assert!(matches!(
        recovered.execute(
            mode,
            Plan::new(data::tx(11), data::entity(2), "reused attachment")
        ),
        Err(Error::State(simulation::Error::Duplicate))
    ));
}

#[test]
fn corrupt_or_orphaned_latest_checkpoint_falls_back_to_previous_generation() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    first_deal(&mut store);
    let previous = store.publish_checkpoint().unwrap();
    let old = fs::read(&previous).unwrap();
    store.rotate_segment().unwrap();
    step(&mut store, 101);
    let newest = store.publish_checkpoint().unwrap();
    store.rotate_segment().unwrap();
    assert!(step(&mut store, 102).automatic_action);
    let expected = save::encode(store.simulation()).unwrap();
    drop(store);

    let valid = fs::read(&newest).unwrap();
    fs::write(&newest, &valid[..valid.len() / 2]).unwrap();
    let (recovered, info) = DurableSimulation::open(&dir).unwrap();
    assert_eq!(info.checkpoint_revision, Some(3));
    assert_eq!(info.replayed, 2);
    assert_eq!(info.rejected_checkpoints, 1);
    assert_eq!(save::encode(recovered.simulation()).unwrap(), expected);
    assert_eq!(fs::read(&previous).unwrap(), old);
    let final_snapshot = recovered.publish_checkpoint().unwrap();
    drop(recovered);

    fs::remove_file(final_snapshot.with_extension("ref")).unwrap();
    let (recovered, info) = DurableSimulation::open(&dir).unwrap();
    assert_eq!(info.checkpoint_revision, Some(3));
    assert_eq!(info.replayed, 2);
    assert_eq!(save::encode(recovered.simulation()).unwrap(), expected);
}

#[test]
fn checkpoint_cannot_hide_a_torn_sealed_segment_or_missing_committed_segment() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    first_deal(&mut store);
    store.rotate_segment().unwrap();
    step(&mut store, 101);
    store.publish_checkpoint().unwrap();
    drop(store);

    let initial = dir.join("wal.log");
    let bytes = fs::read(&initial).unwrap();
    fs::write(&initial, &bytes[..bytes.len() - 3]).unwrap();
    assert!(matches!(
        DurableSimulation::open(&dir),
        Err(Error::InvalidSegment { first_revision: 3 })
    ));
    assert_eq!(
        fs::metadata(&initial).unwrap().len(),
        (bytes.len() - 3) as u64
    );
    fs::write(&initial, bytes).unwrap();

    let newest = segment_file(&dir, 4);
    fs::rename(&newest, dir.join("saved-segment.bin")).unwrap();
    assert!(matches!(
        DurableSimulation::open(&dir),
        Err(Error::MissingHistory {
            checkpoint_revision: 4
        })
    ));
}

#[test]
fn timed_open_preserves_recovery_from_the_base_and_hot_checkpoint() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let mut store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    first_deal(&mut store);
    let marker = store
        .publish_hot_checkpoint()
        .unwrap()
        .with_extension("ref");
    let last = step(&mut store, 101);
    let expected = store.export_snapshot().unwrap();
    drop(store);

    for hot in [true, false] {
        if !hot {
            fs::rename(&marker, marker.with_extension("hidden")).unwrap();
        }
        let (ordinary, expected_recovery) = DurableSimulation::open(&dir).unwrap();
        assert_eq!(ordinary.export_snapshot().unwrap(), expected);
        drop(ordinary);

        let (profiled, recovery, timings) = DurableSimulation::open_profiled(&dir).unwrap();
        assert_eq!(recovery, expected_recovery);
        assert_eq!(recovery.hot_checkpoint, hot);
        assert_eq!(profiled.export_snapshot().unwrap(), expected);
        assert_eq!(profiled.receipt(data::tx(101)), Some(&last));
        if !hot {
            assert!(timings.hot_index_and_checksum.is_zero());
            assert!(timings.hot_state_decode.is_zero());
            assert!(timings.hot_archive_boundaries.is_zero());
        }
    }
}

#[test]
fn hot_recovery_keeps_live_state_and_dedup_across_two_generations() {
    let dir = Scratch::new();
    let mut store = DurableSimulation::create(dir.db(), scenario::opening()).unwrap();
    let historical = first_deal(&mut store);
    debt_and_assets(&store);
    let point = store.publish_hot_checkpoint().unwrap();
    assert_eq!(store.publish_hot_checkpoint().unwrap(), point);
    let last = step(&mut store, 101);
    let expected = save::encode(store.simulation()).unwrap();
    drop(store);

    let (mut store, recovery) = DurableSimulation::open(dir.db()).unwrap();
    assert!(recovery.hot_checkpoint);
    assert_eq!(recovery.checkpoint_revision, Some(3));
    assert_eq!(recovery.replayed, 1);
    assert_eq!(recovery.skipped_archive_frames, 1);
    assert_eq!(
        recovery.skipped_archive_bytes,
        fs::metadata(dir.db().join("wal.log")).unwrap().len() - LOG_HEADER as u64
    );
    assert_eq!(store.simulation().journal_base_revision(), Some(3));
    assert_eq!(store.simulation().journal().len(), 1);
    assert!(store.simulation().money().journal().is_empty());
    assert!(store.simulation().goods().journal().is_empty());
    assert!(store.simulation().contracts().journal().is_empty());
    assert!(matches!(
        save::encode(store.simulation()),
        Err(save::Error::HistoryRequired)
    ));
    assert_eq!(store.export_snapshot().unwrap(), expected);
    store.verify_archive().unwrap();
    assert_eq!(store.receipt(data::tx(101)), Some(&last));
    assert!(store.receipt(data::tx(3)).is_some());
    for id in [10, 11, 14, 15, 25, 40, 100] {
        assert_eq!(store.receipt(data::tx(id)), Some(&historical));
    }
    let obligation = ObligationId(1);
    assert_eq!(
        store
            .simulation()
            .contracts()
            .pledged_to(Security::Lien(scenario::collateral())),
        Some(obligation)
    );
    assert_eq!(
        store
            .simulation()
            .goods()
            .asset(scenario::workshop())
            .unwrap()
            .title
            .owner,
        data::entity(2)
    );
    assert_eq!(
        store.simulation().watch(data::event(3, 0).key),
        Some(Watch::Deadline {
            obligation,
            due: data::time(20)
        })
    );
    assert!(step(&mut store, 102).automatic_action);
    store.publish_hot_checkpoint().unwrap();
    drop(store);

    let (mut store, recovery) = DurableSimulation::open(dir.db()).unwrap();
    assert_eq!(recovery.skipped_archive_frames, 3);
    assert_eq!(recovery.replayed, 0);
    assert!(store.simulation().journal().is_empty());
    let mut clean = save::decode(&expected, None).unwrap();
    clean
        .execute(
            clean.basis(),
            data::mode(&clean),
            Plan::new(data::tx(102), data::entity(2), "next event"),
        )
        .unwrap();
    let expected = save::encode(&clean).unwrap();
    for id in [3, 4, 10, 11, 14, 15, 25, 40, 100, 101, 102] {
        let mode = Mode::Idle {
            at: store.simulation().now(),
        };
        assert!(
            matches!(
                store.execute(mode, Plan::new(data::tx(id), data::entity(2), "duplicate")),
                Err(Error::State(simulation::Error::Duplicate))
            ),
            "id {id}"
        );
    }
    assert_eq!(store.export_snapshot().unwrap(), expected);
    let mode = Mode::Idle {
        at: store.simulation().now(),
    };
    assert_eq!(
        store
            .execute(mode, Plan::new(data::tx(103), data::entity(2), "fresh"))
            .unwrap()
            .revision,
        6
    );
}

#[test]
fn hot_generation_falls_back_when_companion_is_unpublished_or_damaged() {
    let dir = Scratch::new();
    let mut store = DurableSimulation::create(dir.db(), scenario::opening()).unwrap();
    first_deal(&mut store);
    let oldest = store.publish_hot_checkpoint().unwrap();
    step(&mut store, 101);
    let latest = store.publish_hot_checkpoint().unwrap();
    assert!(step(&mut store, 102).automatic_action);
    let expected = save::encode(store.simulation()).unwrap();
    drop(store);

    for path in [
        latest.clone(),
        latest.with_extension("index"),
        latest.with_extension("ref"),
    ] {
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        let (store, info) = DurableSimulation::open(dir.db()).unwrap();
        assert_eq!(info.checkpoint_revision, Some(3));
        assert_eq!(info.replayed, 2);
        assert_eq!(info.rejected_checkpoints, 1);
        assert_eq!(store.export_snapshot().unwrap(), expected);
        drop(store);
        fs::write(&path, bytes).unwrap();
    }
    fs::remove_file(latest.with_extension("ref")).unwrap();
    let (store, info) = DurableSimulation::open(dir.db()).unwrap();
    assert_eq!(info.checkpoint_revision, Some(3));
    assert_eq!(info.rejected_checkpoints, 0);
    assert_eq!(store.export_snapshot().unwrap(), expected);
    drop(store);
    fs::remove_file(oldest.with_extension("ref")).unwrap();
    let (store, info) = DurableSimulation::open(dir.db()).unwrap();
    assert!(!info.hot_checkpoint);
    assert_eq!(info.replayed, 3);
    assert_eq!(save::encode(store.simulation()).unwrap(), expected);
}

#[test]
fn hot_open_checks_sealed_boundaries_and_archive_audit_reads_frame_bodies() {
    let dir = Scratch::new();
    let mut store = DurableSimulation::create(dir.db(), scenario::opening()).unwrap();
    first_deal(&mut store);
    store.publish_hot_checkpoint().unwrap();
    drop(store);

    let archive = dir.db().join("wal.log");
    let clean = fs::read(&archive).unwrap();
    fs::write(&archive, &clean[..clean.len() - 3]).unwrap();
    assert!(matches!(
        DurableSimulation::open(dir.db()),
        Err(Error::InvalidSegment { first_revision: 3 })
    ));
    let mut damaged = clean;
    damaged[LOG_HEADER + FRAME_HEADER + 10] ^= 1;
    fs::write(&archive, &damaged).unwrap();
    let (store, info) = DurableSimulation::open(dir.db()).unwrap();
    assert_eq!(info.skipped_archive_frames, 1);
    assert!(matches!(
        store.read_receipt_at_revision(3),
        Err(Error::Corrupt { .. })
    ));
    assert!(matches!(store.verify_archive(), Err(Error::Corrupt { .. })));
    assert!(matches!(
        store.export_snapshot(),
        Err(Error::Corrupt { .. })
    ));
    assert_eq!(fs::read(archive).unwrap(), damaged);
}

#[test]
fn hot_recovery_repairs_torn_next_frame_after_process_termination() {
    let dir = Scratch::new();
    drop(DurableSimulation::create(dir.db(), scenario::opening()).unwrap());
    kill_at(&dir.db(), "hot-torn");
    let (mut store, info) = DurableSimulation::open(dir.db()).unwrap();
    assert_eq!(info.checkpoint_revision, Some(3));
    assert_eq!(info.replayed, 0);
    assert_eq!(info.skipped_archive_frames, 1);
    assert!(info.discarded_tail_bytes > 0);
    assert!(store.receipt(data::tx(100)).is_some());
    assert!(store.receipt(data::tx(101)).is_none());
    store.verify_archive().unwrap();
    assert_eq!(step(&mut store, 101).revision, 4);
}

#[cfg(target_os = "linux")]
#[test]
fn closing_writer_releases_lock_even_with_inherited_descriptor() {
    let scratch = Scratch::new();
    let dir = scratch.db();
    let store = DurableSimulation::create(&dir, scenario::opening()).unwrap();
    let inherited = store._lock.0.try_clone().unwrap();
    assert!(matches!(DurableSimulation::open(&dir), Err(Error::Io(_))));

    drop(store);

    for serial in 100..108 {
        let (mut reopened, _) = DurableSimulation::open(&dir).unwrap();
        assert!(matches!(
            DurableSimulation::open(&dir),
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock
        ));
        reopened
            .execute(
                Mode::Idle {
                    at: reopened.simulation().now(),
                },
                Plan::new(data::tx(serial), data::entity(2), "writer handoff"),
            )
            .unwrap();
    }

    let (reopened, recovery) = DurableSimulation::open(&dir).unwrap();
    drop(inherited);
    assert_eq!(recovery.replayed, 8);
    assert!(reopened.receipt(data::tx(107)).is_some());
    assert!(matches!(
        DurableSimulation::open(&dir),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock
    ));
}
