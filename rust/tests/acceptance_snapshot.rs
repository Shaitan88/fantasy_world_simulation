use darkworld_kernel_probe::{entity::WorldKey, mix, save};
use std::time::{SystemTime, UNIX_EPOCH};

const MID: &[u8] = include_bytes!("../../fixtures/checkpoint_v1_mid.bin");
const FINAL: &[u8] = include_bytes!("../../fixtures/checkpoint_v1_final.bin");
const ITEM: &[u8] = include_bytes!("../../fixtures/checkpoint_v1_item.bin");

#[test]
fn all_fixtures_are_canonical_and_isolated() {
    for (bytes, world) in [(MID, 1), (FINAL, 1), (ITEM, 9)] {
        let a = save::decode(bytes, Some(WorldKey::new(world))).unwrap();
        let b = save::decode(bytes, Some(WorldKey::new(world))).unwrap();
        assert_ne!(a.basis(), b.basis());
        a.audit().unwrap();
        assert_eq!(save::encode(&a).unwrap().as_slice(), bytes);
        assert_eq!(save::encode(&b).unwrap().as_slice(), bytes);
        assert!(matches!(
            save::decode(bytes, Some(WorldKey::new(999))),
            Err(save::Error::World)
        ));
    }
}

#[test]
fn truncation_bit_flips_and_invalid_header_are_rejected() {
    for n in 0..MID.len() {
        assert!(save::decode(&MID[..n], None).is_err(), "truncation at {n}");
    }
    for i in 0..256u64 {
        let mut bad = MID.to_vec();
        let pos = (mix(i) % bad.len() as u64) as usize;
        bad[pos] ^= 1 << (i % 8);
        assert!(
            save::decode(&bad, None).is_err(),
            "bit flip offset={pos} case={i}"
        );
    }
    let mut bad = MID.to_vec();
    bad.push(0);
    assert!(matches!(
        save::decode(&bad, None),
        Err(save::Error::Trailing)
    ));
    let mut bad = MID.to_vec();
    bad[8] = 2;
    assert!(matches!(save::decode(&bad, None), Err(save::Error::Schema)));
    bad[8] = 5;
    assert!(matches!(save::decode(&bad, None), Err(save::Error::Schema)));
    bad[8] = 10;
    assert!(matches!(
        save::decode(&bad, None),
        Err(save::Error::Version)
    ));
    let mut bad = MID.to_vec();
    bad[28..36].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(save::decode(&bad, None), Err(save::Error::Size)));
}

#[test]
fn valid_checksum_does_not_make_invalid_payload_acceptable() {
    let mut bad = MID.to_vec();
    bad.push(0);
    let len = (bad.len() - 44) as u64;
    bad[28..36].copy_from_slice(&len.to_le_bytes());
    let digest = bad[..36]
        .iter()
        .chain(&bad[44..])
        .fold(0xcbf29ce484222325u64, |h, &b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
    bad[36..44].copy_from_slice(&digest.to_le_bytes());
    assert!(matches!(
        save::decode(&bad, None),
        Err(save::Error::Trailing)
    ));
}

#[test]
fn save_new_load_and_no_overwrite() {
    let sim = save::decode(ITEM, None).unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("dwe2-check-{}-{stamp}.bin", std::process::id()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _guard = Cleanup(path.clone());
    save::save_new(&sim, &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    assert_eq!(before.as_slice(), ITEM);
    assert!(save::save_new(&sim, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let loaded = save::load(&path, Some(WorldKey::new(9))).unwrap();
    assert_eq!(save::encode(&loaded).unwrap(), before);
}

#[test]
fn checksummed_mutation_corpus() {
    // Payload mutation + fresh checksum exercises the real decoder, not only envelope rejection.
    let mut accepted = 0;
    let mut rejected = 0;
    for bytes in [MID, ITEM] {
        for seed in 0..128u64 {
            let mut candidate = bytes.to_vec();
            let pos = 44 + (mix(seed) % (candidate.len() - 44) as u64) as usize;
            candidate[pos] ^= 1 << (seed % 8);
            let digest = candidate[..36]
                .iter()
                .chain(&candidate[44..])
                .fold(0xcbf29ce484222325u64, |h, &b| {
                    (h ^ b as u64).wrapping_mul(0x100000001b3)
                });
            candidate[36..44].copy_from_slice(&digest.to_le_bytes());
            match save::decode(&candidate, None) {
                Ok(world) => {
                    world.audit().unwrap();
                    assert_eq!(
                        save::encode(&world).unwrap(),
                        candidate,
                        "seed={seed} pos={pos}"
                    );
                    accepted += 1;
                }
                Err(_) => rejected += 1,
            }
        }
    }
    assert!(rejected > 0);
    println!("checksummed mutation corpus: accepted={accepted} rejected={rejected}");
}

#[test]
fn profiled_transactions_have_no_wire_effect() {
    use darkworld_kernel_probe::{
        entity::EntityId,
        ledger::TxId,
        profile::{Phase, Profiler},
        simulation as s,
        time::Instant,
        timeline::Disposition,
    };
    let mut normal = save::decode(ITEM, None).unwrap();
    let mut meter = Profiler::default();
    let mut profiled = save::decode_profiled(ITEM, None, &mut meter).unwrap();
    let plan = |occurrence| {
        s::Plan::new(
            TxId {
                source: 1,
                serial: occurrence + 1,
            },
            EntityId::from_raw(3).unwrap(),
            "next event",
        )
    };
    for _ in 0..2 {
        let a = normal.agenda().peek_due(Instant::new(10)).unwrap().unwrap();
        let b = profiled
            .agenda()
            .peek_due(Instant::new(10))
            .unwrap()
            .unwrap();
        let pa = plan(a.event().occurrence);
        let pb = plan(b.event().occurrence);
        assert_eq!(
            normal
                .execute(
                    normal.basis(),
                    s::Mode::Event {
                        ticket: a,
                        disposition: Disposition::Continue
                    },
                    pa
                )
                .unwrap(),
            profiled
                .execute_profiled(
                    profiled.basis(),
                    s::Mode::Event {
                        ticket: b,
                        disposition: Disposition::Continue
                    },
                    pb,
                    &mut meter
                )
                .unwrap()
        );
    }
    let before = save::encode_profiled(&profiled, &mut meter).unwrap();
    assert_eq!(save::encode(&normal).unwrap(), before);
    assert!(profiled
        .execute_profiled(
            normal.basis(),
            s::Mode::Idle {
                at: Instant::new(10)
            },
            plan(99),
            &mut meter
        )
        .is_err());
    assert_eq!(save::encode(&profiled).unwrap(), before);
    profiled.audit_profiled(&mut meter).unwrap();
    assert_eq!(
        (meter.accepted_transactions, meter.rejected_transactions),
        (2, 1)
    );
    assert_eq!(meter.stats(Phase::PrepareTransaction).count, 3);
    assert_eq!(meter.stats(Phase::CommitTransaction).count, 2);
    assert_eq!(meter.stats(Phase::Audit).count, 1);
    assert_eq!(meter.stats(Phase::Encode).count, 1);
    assert_eq!(meter.stats(Phase::Decode).count, 1);
}
