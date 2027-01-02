//! Linux scale measurements. Each measurement opens a disposable database in a new process.
#[cfg(target_os = "linux")]
#[path = "support/s8_opening.rs"]
mod opening;

#[cfg(target_os = "linux")]
mod linux {
    use darkworld_kernel_probe::entity::EntityId;
    use darkworld_kernel_probe::ledger::{
        AccountId, Authorized, CurrencyId, Leg, Reason, Transaction, TxId,
    };
    use darkworld_kernel_probe::simulation::{Economy, Mode, Plan, Simulation};
    use darkworld_kernel_probe::units::Money;
    use darkworld_kernel_probe::{draw, save, settlements, wal::DurableSimulation};
    use std::{
        collections::BTreeSet,
        fs,
        io::{Read, Seek, SeekFrom, Write},
        path::{Path, PathBuf},
        time::Instant,
    };

    const SOURCE: u64 = 800;
    const TAIL: u64 = 128;
    const FRAME_HEADER_BYTES: usize = 44;
    const FRAME_FOOTER_BYTES: usize = 8;
    const MATRIX_TAILS: [u64; 2] = [TAIL, 10_000];

    fn transfer(sim: &Simulation, seed: u64, index: u64) -> Plan {
        let amount = 1 + draw(seed, (index - 1) / 2, 5, SOURCE, 0) % 8;
        let (from, to) = if index % 2 == 1 { (5, 6) } else { (6, 5) };
        let firm = EntityId::from_raw(5).unwrap();
        let treasury = EntityId::from_raw(6).unwrap();
        let id = TxId {
            source: SOURCE,
            serial: index,
        };
        let mut plan = Plan::new(id, firm, "alternating treasury settlement");
        plan.economy = Economy::Direct {
            money: Some(Authorized {
                tx: Transaction {
                    id,
                    actor: firm,
                    reason: Reason::Trade,
                    memo: plan.memo.clone(),
                    legs: vec![Leg::Transfer {
                        from: AccountId(from),
                        to: AccountId(to),
                        amount: Money::new(amount),
                    }],
                },
                approvers: [firm, treasury].into_iter().collect(),
            }),
            goods: None,
        };
        assert_eq!(sim.money().supply(CurrencyId(1)), Some(174));
        plan
    }

    fn memory_kib(field: &str) -> u64 {
        fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix(field))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }

    fn peak_kib() -> u64 {
        memory_kib("VmHWM:")
    }

    fn record_frame(store: &mut DurableSimulation, seed: u64, index: u64) {
        let sim = store.simulation();
        store
            .execute(Mode::Idle { at: sim.now() }, transfer(sim, seed, index))
            .expect("append durable benchmark frame");
    }

    fn copy_matrix_case(dir: &Path, out: &Path, frames: u64) {
        let case = out.join(frames.to_string());
        fs::create_dir(&case).expect("create fresh matrix case");
        for file in fs::read_dir(dir).expect("list benchmark journal") {
            let file = file.expect("read benchmark directory entry");
            let path = file.path();
            if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("seg" | "log" | "snap")
            ) {
                fs::copy(&path, case.join(file.file_name())).expect("copy journal prefix");
            }
        }
        for tail in MATRIX_TAILS.into_iter().filter(|&tail| tail < frames) {
            let stem = format!("hot-{:020}", frames - tail);
            for suffix in ["index", "state", "ref"] {
                let name = format!("{stem}.{suffix}");
                let target = if suffix == "ref" {
                    format!("{name}.hidden")
                } else {
                    name.clone()
                };
                fs::copy(dir.join(&name), case.join(target)).expect("copy selected checkpoint");
            }
        }
    }

    fn build_matrix(dir: &Path, out: &Path, seed: u64, extras: u64, lengths: BTreeSet<u64>) {
        let last = *lengths.last().expect("at least one history length");
        let cuts: BTreeSet<_> = lengths
            .iter()
            .flat_map(|&frames| {
                MATRIX_TAILS
                    .into_iter()
                    .filter(move |&tail| tail < frames)
                    .map(move |tail| frames - tail)
            })
            .collect();
        let mut store = DurableSimulation::create(dir, super::opening::fixture(extras))
            .expect("create matrix fixture");
        for index in 1..=last {
            record_frame(&mut store, seed, index);
            if cuts.contains(&index) {
                store
                    .publish_hot_checkpoint()
                    .expect("publish matrix fixture checkpoint");
            }
            if lengths.contains(&index) {
                check_head(&store, seed, index, Some(extras));
                copy_matrix_case(dir, out, index);
                println!("Prepared {extras} entities at {index} frames");
            }
        }
    }

    fn check_shape(sim: &Simulation, extras: u64) {
        assert_eq!(u64::try_from(sim.world().records().count()), Ok(6 + extras));
        assert_eq!(
            u64::try_from(sim.money().account_definitions().count()),
            Ok(4 + extras)
        );
        assert_eq!(
            u64::try_from(sim.goods().lots().count()),
            Ok((extras / 10).max(1))
        );
        assert_eq!(
            sim.goods()
                .load(darkworld_kernel_probe::materials::ContainerId(1))
                .unwrap()
                .mass_g,
            u128::from((extras / 10).max(1)) * 1000
        );
    }

    fn check_head(store: &DurableSimulation, seed: u64, frames: u64, extras: Option<u64>) {
        let sim = store.simulation();
        let base = u64::from(extras.is_none());
        if let Some(extras) = extras {
            check_shape(sim, extras);
        }
        let balance_shift = if frames % 2 == 0 {
            0
        } else {
            1 + draw(seed, (frames - 1) / 2, 5, SOURCE, 0) % 8
        };
        assert_eq!(sim.revision_number(), frames + base);
        assert_eq!(sim.money().supply(CurrencyId(1)), Some(174));
        assert_eq!(
            sim.money().balance(AccountId(5)),
            Some(Money::new(100 - balance_shift))
        );
        assert_eq!(
            sim.money().balance(AccountId(6)),
            Some(Money::new(2 + balance_shift))
        );
        assert_eq!(sim.world().population().total(), 14);
        for serial in [1, frames / 2, frames] {
            let id = TxId {
                source: SOURCE,
                serial,
            };
            assert_eq!(store.receipt(id).unwrap().revision, serial + base);
        }
    }

    fn build(dir: &Path, seed: u64, frames: u64, extras: Option<u64>, extend: bool, tail: u64) {
        assert!(tail < frames, "checkpoint tail must fit fixture history");
        let start = Instant::now();
        let mut store = if extend {
            DurableSimulation::open(dir)
                .expect("open existing sweep history")
                .0
        } else {
            let opening =
                extras.map_or_else(|| settlements::opening().unwrap(), super::opening::fixture);
            DurableSimulation::create(dir, opening).expect("create sweep history")
        };
        let base = u64::from(extras.is_none());
        let existing = store
            .simulation()
            .revision_number()
            .checked_sub(base)
            .expect("opening revision");
        assert!(existing < frames - tail);
        let mut checkpoint = None;
        for index in existing + 1..=frames {
            record_frame(&mut store, seed, index);
            if index == frames - tail {
                checkpoint = Some(
                    store
                        .publish_hot_checkpoint()
                        .expect("publish sweep checkpoint"),
                );
            }
        }
        let elapsed = start.elapsed().as_micros();
        let peak = peak_kib();
        check_head(&store, seed, frames, extras);
        let mut segments = 0;
        let mut wal = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let bytes = entry.metadata().unwrap().len();
            if matches!(
                entry.path().extension().and_then(|ext| ext.to_str()),
                Some("seg" | "log")
            ) {
                segments += 1;
                wal += bytes;
            }
        }
        let state_path = checkpoint.expect("sweep checkpoint");
        let state = fs::metadata(&state_path).unwrap().len();
        let index = fs::metadata(state_path.with_extension("index"))
            .unwrap()
            .len();
        print!("{seed},{frames},{segments},{wal},{state},{index},{elapsed},{peak}");
        if let Some(extras) = extras {
            let base_bytes = fs::metadata(dir.join("base.snap")).unwrap().len();
            println!(
                ",{base_bytes},{},{},{}",
                6 + extras,
                4 + extras,
                (extras / 10).max(1)
            );
        } else {
            println!();
        }
    }

    fn segment_path(dir: &Path, start: u64, extras: Option<u64>) -> PathBuf {
        if start == 1 + u64::from(extras.is_none()) {
            dir.join("wal.log")
        } else {
            dir.join(format!("wal-{start:020}.seg"))
        }
    }

    fn inject_tear(store: &DurableSimulation, dir: &Path, extras: Option<u64>, bytes: &[u8]) -> ! {
        let head = store.simulation().revision_number();
        let last = store
            .location_at_revision(head)
            .expect("locate active WAL segment");
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(segment_path(dir, last.segment_start, extras))
            .expect("open fixture tail");
        file.write_all(bytes).expect("inject partial frame");
        file.sync_all().expect("sync partial frame before signal");
        fs::write(dir.join("tear-ready"), b"durable incomplete frame")
            .expect("signal fault barrier");
        loop {
            std::thread::park();
            std::hint::black_box(store);
        }
    }

    fn partial_frame<'a>(frame: &'a [u8], part: &str) -> &'a [u8] {
        assert!(frame.starts_with(b"DWE2REC1") && frame.ends_with(b"DWE2END1"));
        assert!(frame.len() >= FRAME_HEADER_BYTES + FRAME_FOOTER_BYTES + 2);
        let payload = frame.len() - FRAME_HEADER_BYTES - FRAME_FOOTER_BYTES;
        let stop = match part {
            "payload" => FRAME_HEADER_BYTES + payload / 2,
            "footer" => frame.len() - FRAME_FOOTER_BYTES / 2,
            _ => panic!("expected payload or footer"),
        };
        &frame[..stop]
    }

    pub fn run() {
        let mut args = std::env::args().skip(1);
        let command = args
            .next()
            .expect("build/extend/matrix/open/profile/verify/repair/snapshot/publish/tear/frame");
        let dir = args.next().expect("database directory");
        let frames: u64 = args.next().expect("frames").parse().unwrap();
        let seed: u64 = args.next().expect("seed").parse().unwrap();
        let extras: Option<u64> = args
            .next()
            .map(|value| value.parse().expect("extra entities"));
        assert!((129..=1_000_000).contains(&frames));
        assert!(extras.map_or(true, |count| count <= 250_000));
        let dir = Path::new(&dir);
        if command == "matrix" {
            let out = args.next().expect("matrix output directory");
            let lengths: BTreeSet<u64> = args
                .map(|value| value.parse().expect("matrix length"))
                .collect();
            assert_eq!(lengths.last(), Some(&frames));
            assert!(lengths.iter().all(|length| *length > TAIL));
            build_matrix(
                dir,
                Path::new(&out),
                seed,
                extras.expect("matrix fixture size"),
                lengths,
            );
            return;
        }
        let tail = args
            .next()
            .map_or(TAIL, |value| value.parse().expect("hot tail size"));
        if matches!(command.as_str(), "build" | "extend") {
            build(dir, seed, frames, extras, command == "extend", tail);
            return;
        }
        if command == "snapshot" {
            let start = Instant::now();
            let sim = save::load(dir.join("base.snap"), None).unwrap();
            let elapsed = start.elapsed().as_micros();
            let peak = peak_kib();
            check_shape(&sim, extras.expect("baseline fixture size"));
            println!("{elapsed},{peak}");
            return;
        }
        let start = Instant::now();
        let (mut store, info, timings) = if command == "profile" {
            let (store, info, timings) =
                DurableSimulation::open_profiled(dir).expect("profile recovery");
            (store, info, Some(timings))
        } else {
            let (store, info) = DurableSimulation::open(dir).expect("open sweep history");
            (store, info, None)
        };
        let elapsed = start.elapsed().as_micros();
        let peak = peak_kib();
        check_head(&store, seed, frames, extras);
        assert_eq!(
            info.replayed,
            if info.hot_checkpoint { tail } else { frames }
        );
        assert_eq!(info.skipped_archive_frames + info.replayed, frames);
        let discarded = if command == "repair" {
            args.next()
                .map_or(8, |value| value.parse().expect("discarded byte count"))
        } else {
            0
        };
        assert_eq!(info.discarded_tail_bytes, discarded);
        if command == "publish" {
            let stem = format!("hot-{:020}", store.simulation().revision_number());
            assert!(["ref", "index", "state"]
                .iter()
                .all(|suffix| !dir.join(format!("{stem}.{suffix}")).exists()));
            let before = memory_kib("VmRSS:");
            fs::write("/proc/self/clear_refs", b"5").expect("reset peak RSS after verified open");
            let start = Instant::now();
            let point = store
                .publish_hot_checkpoint()
                .expect("publish new head checkpoint");
            let publish_us = start.elapsed().as_micros();
            let publish_peak = peak_kib();
            let state_bytes = fs::metadata(&point).unwrap().len();
            let index_bytes = fs::metadata(point.with_extension("index")).unwrap().len();
            println!("{publish_us},{before},{publish_peak},{state_bytes},{index_bytes}");
        } else if command == "frame" {
            let destination = args.next().expect("donor frame destination");
            let next = store.simulation().revision_number() + 1;
            record_frame(&mut store, seed, frames + 1);
            let location = store
                .location_at_revision(next)
                .expect("locate committed donor frame");
            let mut segment =
                fs::File::open(segment_path(dir, location.segment_start, extras)).unwrap();
            segment.seek(SeekFrom::Start(location.offset)).unwrap();
            let mut bytes = Vec::new();
            segment.read_to_end(&mut bytes).unwrap();
            fs::write(destination, bytes).expect("write fixture donor frame");
        } else if command == "tear" {
            if let Some(part) = args.next() {
                let donor =
                    fs::read(args.next().expect("donor frame path")).expect("read donor frame");
                inject_tear(&store, dir, extras, partial_frame(&donor, &part));
            } else {
                inject_tear(&store, dir, extras, b"DWE2REC1");
            }
        } else if command == "verify" {
            let sim = store.simulation();
            let duplicate = store.execute(Mode::Idle { at: sim.now() }, transfer(sim, seed, 1));
            assert!(matches!(
                duplicate,
                Err(darkworld_kernel_probe::wal::Error::State(
                    darkworld_kernel_probe::simulation::Error::Duplicate
                ))
            ));
            assert_eq!(
                store.simulation().revision_number(),
                frames + u64::from(extras.is_none())
            );
            let start = Instant::now();
            store.verify_archive().unwrap();
            println!(
                "{seed},{frames},{},{}",
                start.elapsed().as_micros(),
                peak_kib()
            );
        } else if command == "repair" {
            assert_eq!(info.hot_checkpoint, tail != 0);
            println!(
                "{seed},{frames},{},{},{elapsed},{peak}",
                info.replayed, info.discarded_tail_bytes
            );
        } else if let Some(t) = timings {
            let micros = std::time::Duration::as_micros;
            println!(
                "{seed},{frames},{},{},{},{elapsed},{peak},{},{},{},{},{},{},{},{},{},{},{}",
                info.hot_checkpoint,
                info.replayed,
                info.skipped_archive_bytes,
                micros(&t.lock_and_base_read),
                micros(&t.base_decode),
                micros(&t.base_index),
                micros(&t.hot_checkpoint),
                micros(&t.hot_index_and_checksum),
                micros(&t.hot_state_decode),
                micros(&t.hot_archive_boundaries),
                micros(&t.scan_and_select),
                micros(&t.replay),
                micros(&t.audit),
                micros(&t.writer_ready),
            );
        } else {
            assert_eq!(command, "open");
            println!(
                "{seed},{frames},{},{},{},{elapsed},{peak}",
                info.hot_checkpoint, info.replayed, info.skipped_archive_bytes
            );
        }
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    linux::run();
    #[cfg(not(target_os = "linux"))]
    eprintln!("This scale workload requires Linux and procfs.");
}
