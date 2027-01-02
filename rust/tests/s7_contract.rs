use darkworld_kernel_probe::{
    entity::EntityId,
    ledger::TxId,
    population::{Cause, Change, CohortKey},
    save,
    settlements::{self, Day},
    simulation::{Mode, Plan, Simulation},
    world::{Presence, Structural},
};

fn id(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}
fn cohort(n: u64) -> CohortKey {
    CohortKey {
        place: id(n),
        group: 1,
    }
}

fn run(seed: u64, days: usize) -> (Simulation, Vec<Day>) {
    let mut sim = settlements::opening().unwrap();
    let mut reports = Vec::new();
    settlements::reconcile(&sim, &reports).unwrap();
    for _ in 0..days {
        reports.push(settlements::play_day(&mut sim, seed).unwrap());
        settlements::reconcile(&sim, &reports).unwrap();
    }
    (sim, reports)
}

#[test]
fn scarcity_market_budget_migration_and_conservation() {
    for seed in [1, 42, 99] {
        let (sim, reports) = run(seed, 8);
        let day = &reports[0];
        assert!(day.produced > 0 && day.shipped > 0);
        assert!(day.town.private > 0 && day.town.consumed < day.town.demand);
        assert!(day.town.ask > day.farm.ask && day.town.tax > 0);
        assert!(day.handling_paid > 0 && day.handling_paid < day.handling_earned);
        assert_eq!(day.migration.unwrap().from, id(4));
        assert_eq!(
            reports[1].farm.demand,
            day.farm.demand + day.migration.unwrap().people
        );
        let evidence = settlements::reconcile(&sim, &reports).unwrap();
        assert_eq!(evidence.supply, 174);
        assert_eq!(evidence.people.iter().sum::<u64>(), 14);
        assert!(evidence.introduced_mass_g > 70_000);
        let (_, duplicate) = run(seed, 8);
        assert_eq!(reports, duplicate);
        let bytes = save::encode(&sim).unwrap();
        let restored = save::decode(&bytes, None).unwrap();
        assert_eq!(save::encode(&restored).unwrap(), bytes);
        assert_eq!(
            settlements::reconcile(&restored, &reports).unwrap(),
            evidence
        );
        let mut tampered = reports;
        tampered[0].farm.household_spent += 1;
        assert!(settlements::reconcile(&sim, &tampered).is_err());
    }
}

#[test]
fn overdue_port_credit_limits_actual_imports_and_sales_taxes_restore_capacity() {
    let (sim, days) = run(99, 8);
    let limited = &days[2];
    assert_eq!((limited.opening_arrears, limited.port_capacity), (13, 5));
    assert_eq!(limited.shipped, 5);
    assert_eq!(limited.farm.offer - limited.farm.demand, 2);
    assert_eq!(limited.town.demand - limited.town.offer, 2);

    let payoff = &days[5];
    assert_eq!(payoff.opening_arrears, 1);
    assert_eq!(payoff.farm.tax + payoff.town.tax, 13);
    assert_eq!((payoff.handling_earned, payoff.handling_paid), (12, 13));
    assert_eq!(payoff.arrears, 0);
    assert_eq!((days[6].opening_arrears, days[6].port_capacity), (0, 10));
    let evidence = settlements::reconcile(&sim, &days).unwrap();
    assert_eq!((evidence.supply, evidence.unpaid_handling), (174, 0));
}

#[test]
fn checkpoint_resumes_the_campaign_at_a_day_boundary() {
    for seed in [1, 42, 99] {
        let (expected, days) = run(seed, 8);
        let (prefix, mut resumed_days) = run(seed, 3);
        let mut resumed = save::decode(&save::encode(&prefix).unwrap(), None).unwrap();
        for _ in 3..8 {
            resumed_days.push(settlements::play_day(&mut resumed, seed).unwrap());
            settlements::reconcile(&resumed, &resumed_days).unwrap();
        }
        assert_eq!(resumed_days, days, "seed {seed}");
        assert_eq!(
            save::encode(&resumed).unwrap(),
            save::encode(&expected).unwrap(),
            "seed {seed}",
        );
    }
}

fn action(
    sim: &mut Simulation,
    serial: u64,
    edits: Vec<Structural>,
) -> Result<(), darkworld_kernel_probe::simulation::Error> {
    let mut plan = Plan::new(
        TxId {
            source: 900,
            serial,
        },
        id(6),
        "population test",
    );
    plan.structural = edits;
    sim.execute(sim.basis(), Mode::Idle { at: sim.now() }, plan)?;
    Ok(())
}

#[test]
fn membership_birth_death_and_rejected_move_are_atomic() {
    let mut sim = settlements::opening().unwrap();
    let pop = sim.world().population();
    assert_eq!(
        (
            pop.total(),
            pop.cohort(cohort(3)).anonymous,
            pop.cohort(cohort(3)).named
        ),
        (14, 5, 1)
    );
    let before = save::encode(&sim).unwrap();
    assert!(action(
        &mut sim,
        1,
        vec![
            Structural::Demography(Change::Birth {
                cohort: cohort(3),
                count: 2
            }),
            Structural::Demography(Change::Migrate {
                from: cohort(3),
                to: cohort(4),
                count: 8,
                cause: Cause::Household
            }),
        ]
    )
    .is_err());
    assert_eq!(save::encode(&sim).unwrap(), before);
    action(
        &mut sim,
        1,
        vec![
            Structural::Demography(Change::Birth {
                cohort: cohort(3),
                count: 2,
            }),
            Structural::Relocate {
                entity: id(9),
                presence: Presence::At(id(4)),
            },
        ],
    )
    .unwrap();
    assert_eq!(sim.world().population().member(id(9)), Some(cohort(4)));
    action(
        &mut sim,
        2,
        vec![
            Structural::Retire {
                entity: id(9),
                reason: "death".into(),
            },
            Structural::Demography(Change::Death {
                cohort: cohort(3),
                count: 1,
            }),
        ],
    )
    .unwrap();
    let pop = sim.world().population();
    assert_eq!(
        (pop.total(), pop.count_at(id(3)), pop.count_at(id(4))),
        (14, 6, 8)
    );
    assert_eq!(pop.member(id(9)), None);
    assert_eq!(
        (pop.cohort(cohort(3)).born, pop.cohort(cohort(4)).died),
        (2, 1)
    );
    sim.audit().unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn recovers_hot_population_and_market_once() {
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{fs, io::Write, path::PathBuf, time::SystemTime};

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        Cleanup(std::env::temp_dir().join(format!("darkworld-s7-{}-{stamp}", std::process::id())));
    let mut store = DurableSimulation::create(&path.0, settlements::opening().unwrap()).unwrap();
    let mut reports = Vec::new();
    for _ in 0..2 {
        reports.push(settlements::play_durable_day(&mut store, 42).unwrap());
    }
    let checkpoint = store.simulation().revision_number();
    store.publish_hot_checkpoint().unwrap();
    reports.push(settlements::play_durable_day(&mut store, 42).unwrap());
    let last = store.simulation().revision_number();
    drop(store);
    let segment = path.0.join(format!("wal-{:020}.seg", checkpoint + 1));
    let mut torn = fs::OpenOptions::new().append(true).open(segment).unwrap();
    torn.write_all(b"DWE2REC1").unwrap();
    torn.sync_all().unwrap();
    drop(torn);

    let (mut store, recovery) = DurableSimulation::open(&path.0).unwrap();
    assert!(recovery.hot_checkpoint);
    assert_eq!(recovery.checkpoint_revision, Some(checkpoint));
    assert_eq!(
        (recovery.replayed, recovery.discarded_tail_bytes),
        (last - checkpoint, 8)
    );
    assert_eq!(store.simulation().revision_number(), last);
    settlements::reconcile(store.simulation(), &reports).unwrap();
    for _ in 3..8 {
        reports.push(settlements::play_durable_day(&mut store, 42).unwrap());
    }
    let (standalone, expected) = run(42, 8);
    assert_eq!(reports, expected);
    assert_eq!(
        store.export_snapshot().unwrap(),
        save::encode(&standalone).unwrap()
    );
    drop(store);

    let (store, again) = DurableSimulation::open(&path.0).unwrap();
    assert_eq!(again.discarded_tail_bytes, 0);
    settlements::reconcile(store.simulation(), &reports).unwrap();
    assert_eq!(
        store.export_snapshot().unwrap(),
        save::encode(&standalone).unwrap()
    );
}
