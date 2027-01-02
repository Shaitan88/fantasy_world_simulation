use darkworld_kernel_probe::simulation::{Error, Mode, Plan, Simulation};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{contracts as c, ledger as l, property as p, save};

#[path = "support/economy_opening.rs"]
mod data;
#[path = "support/s6_rights.rs"]
mod s;

fn run(sim: &mut Simulation, plan: Plan) {
    sim.execute(sim.basis(), s::idle(sim), plan).unwrap();
}

fn reject(sim: &mut Simulation, mode: Mode, plan: Plan, expected: Error) {
    let before = save::encode(sim).unwrap();
    assert_eq!(sim.execute(sim.basis(), mode, plan), Err(expected));
    assert_eq!(save::encode(sim).unwrap(), before);
}

fn initial() -> Simulation {
    let mut sim = s::opening();
    for plan in s::setup() {
        run(&mut sim, plan);
    }
    sim
}

fn authorized() -> Simulation {
    let mut sim = initial();
    for plan in s::transition().into_iter().chain(s::security()) {
        run(&mut sim, plan);
    }
    sim
}

#[test]
fn shared_title_and_recipient_changes_require_consent_and_preserve_history() {
    let mut sim = initial();
    let mode = s::idle(&sim);
    reject(&mut sim, mode, s::inherit_asset(), Error::Reference);
    reject(&mut sim, mode, s::inherit_claim(), Error::Reference);
    reject(
        &mut sim,
        mode,
        s::property(
            452,
            3,
            &[2, 3],
            p::Action::SetShares {
                asset: s::asset(),
                representative: data::entity(3),
                shares: [(data::entity(3), 6000), (data::entity(2), 3999)]
                    .into_iter()
                    .collect(),
            },
        ),
        Error::Goods(darkworld_kernel_probe::materials::Error::Property(
            p::PropertyError::Invalid,
        )),
    );
    reject(
        &mut sim,
        mode,
        s::property(
            452,
            3,
            &[3],
            p::Action::GrantUse {
                asset: s::asset(),
                user: data::entity(3),
            },
        ),
        Error::Goods(darkworld_kernel_probe::materials::Error::Property(
            p::PropertyError::Unauthorized,
        )),
    );
    reject(
        &mut sim,
        mode,
        s::contract(
            452,
            9,
            &[7, 9],
            c::Action::ReplaceParty {
                obligation: s::JUNIOR,
                side: c::Party::Creditor,
                former: data::entity(7),
                next: data::entity(9),
            },
        ),
        Error::Contract(c::Error::Unauthorized),
    );
    for plan in s::transition() {
        run(&mut sim, plan);
    }
    let row = sim.goods().asset(s::asset()).unwrap();
    assert_eq!(row.share(data::entity(4)), 6000);
    assert_eq!(row.share(data::entity(2)), 4000);
    assert_eq!(row.share(data::entity(3)), 0);
    assert_eq!(row.title.holder, data::entity(2));
    assert!(sim.goods().owned(data::entity(2)).contains(&s::asset()));
    assert!(sim.goods().owned(data::entity(4)).contains(&s::asset()));
    assert!(!sim.goods().owned(data::entity(3)).contains(&s::asset()));
    let senior = sim.contracts().obligation(s::SENIOR).unwrap();
    assert_eq!(senior.promise.creditor, data::entity(4));
    assert_eq!(
        senior.original_parties,
        Some((data::entity(2), data::entity(3)))
    );
    assert_eq!(senior.remaining(), 70);
    assert_eq!(
        sim.contracts()
            .obligation(s::JUNIOR)
            .unwrap()
            .promise
            .creditor,
        data::entity(9)
    );
    let bytes = save::encode(&sim).unwrap();
    assert_eq!(&bytes[8..10], &[8, 0]);
    assert_eq!(
        save::encode(&save::decode(&bytes, None).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn nominated_debtor_inherits_the_unpaid_balance_and_can_pay_from_his_account() {
    let mut sim = initial();
    run(
        &mut sim,
        s::money(
            450,
            2,
            l::Leg::Transfer {
                from: s::OFFICE,
                to: l::AccountId(6),
                amount: Money::new(20),
            },
        ),
    );
    run(
        &mut sim,
        s::contract(
            451,
            2,
            &[2, 3, 8],
            c::Action::NominateHeir {
                obligation: s::SENIOR,
                side: c::Party::Debtor,
                heir: Some(data::entity(8)),
            },
        ),
    );
    run(&mut sim, s::retire(452, 2));
    run(
        &mut sim,
        s::contract(
            453,
            8,
            &[8],
            c::Action::InheritParty {
                obligation: s::SENIOR,
                side: c::Party::Debtor,
                former: data::entity(2),
                heir: data::entity(8),
            },
        ),
    );
    assert_eq!(
        sim.contracts().obligation(s::SENIOR).unwrap().remaining(),
        70
    );
    run(
        &mut sim,
        s::contract(
            454,
            8,
            &[8],
            c::Action::Pay {
                obligation: s::SENIOR,
                from: l::AccountId(6),
                to: l::AccountId(2),
                amount: 10,
                hold: None,
            },
        ),
    );
    assert_eq!(
        sim.contracts().obligation(s::SENIOR).unwrap().remaining(),
        60
    );
    assert_eq!(sim.money().balance(l::AccountId(6)), Some(Money::new(10)));
    assert_eq!(sim.money().balance(l::AccountId(2)), Some(Money::new(30)));
    sim.audit().unwrap();
}

fn confirm_end(sim: &Simulation) {
    let senior = sim.contracts().obligation(s::SENIOR).unwrap();
    assert_eq!(senior.paid, 55);
    assert_eq!(senior.guarantee.unwrap().paid, 15);
    assert_eq!(senior.mandate.unwrap().collected, 40);
    assert_eq!(senior.remaining(), 15);
    let junior = sim.contracts().obligation(s::JUNIOR).unwrap();
    assert_eq!(junior.paid, 30);
    assert_eq!(junior.remaining(), 20);
    assert_eq!(sim.money().balance(s::OFFICE), Some(Money::new(0)));
    assert_eq!(sim.money().balance(s::HEIR), Some(Money::new(55)));
    assert_eq!(sim.money().balance(s::GUARANTOR), Some(Money::new(15)));
    assert_eq!(sim.money().balance(s::NEW_CREDITOR), Some(Money::new(30)));
    assert_eq!(sim.money().supply(l::CurrencyId(1)), Some(120));
    assert!(sim.money().reservation(s::HOLD).is_none());
    sim.audit().unwrap();
}

#[test]
fn guarantee_and_enforcement_pay_exactly_their_limits_in_creditor_priority() {
    let mut sim = authorized();
    let mode = s::idle(&sim);
    reject(
        &mut sim,
        mode,
        s::guarantee(430, 15),
        Error::Contract(c::Error::NotDue),
    );
    reject(
        &mut sim,
        mode,
        s::enforce(431, s::SENIOR, 20, Some(s::HOLD)),
        Error::Contract(c::Error::NotDue),
    );
    reject(
        &mut sim,
        mode,
        s::money(
            450,
            6,
            l::Leg::Enforced {
                obligation: s::SENIOR,
                from: s::OFFICE,
                to: s::HEIR,
                amount: Money::new(20),
                hold: Some(s::HOLD),
            },
        ),
        Error::WatchMismatch,
    );
    reject(
        &mut sim,
        mode,
        s::contract(
            450,
            8,
            &[2, 4, 8],
            c::Action::ReplaceParty {
                obligation: s::SENIOR,
                side: c::Party::Debtor,
                former: data::entity(2),
                next: data::entity(8),
            },
        ),
        Error::Contract(c::Error::EncumberedParty),
    );
    sim.execute(sim.basis(), s::due(&sim), s::event(425))
        .unwrap();
    reject(
        &mut sim,
        s::late(),
        s::guarantee(430, 16),
        Error::Contract(c::Error::Limit),
    );
    sim.execute(sim.basis(), s::late(), s::guarantee(430, 15))
        .unwrap();
    reject(
        &mut sim,
        s::late(),
        s::enforce(431, s::JUNIOR, 30, None),
        Error::Contract(c::Error::Priority),
    );
    run(&mut sim, s::enforce(431, s::SENIOR, 20, Some(s::HOLD)));
    assert_eq!(
        sim.contracts()
            .first_enforceable(data::entity(2), l::CurrencyId(1), data::time(4)),
        Some(s::SENIOR)
    );
    run(&mut sim, s::enforce(432, s::SENIOR, 20, None));
    assert_eq!(
        sim.contracts()
            .first_enforceable(data::entity(2), l::CurrencyId(1), data::time(4)),
        Some(s::JUNIOR)
    );
    run(&mut sim, s::enforce(433, s::JUNIOR, 30, None));
    confirm_end(&sim);
}

#[test]
fn same_rank_uses_due_time_then_stable_obligation_id() {
    let mut sim = initial();
    for plan in s::transition() {
        run(&mut sim, plan);
    }
    for mut plan in s::security() {
        if let darkworld_kernel_probe::simulation::Economy::Contract(cmd) = &mut plan.economy {
            if let c::Action::AuthorizeEnforcement { rank, .. } = &mut cmd.action {
                *rank = 1;
            }
        }
        run(&mut sim, plan);
    }
    assert_eq!(
        sim.contracts()
            .first_enforceable(data::entity(2), l::CurrencyId(1), data::time(4)),
        Some(s::SENIOR)
    );
    run(
        &mut sim,
        s::contract(
            453,
            9,
            &[2, 9],
            c::Action::Reschedule {
                obligation: s::JUNIOR,
                due: data::time(2),
            },
        ),
    );
    assert_eq!(
        sim.contracts()
            .first_enforceable(data::entity(2), l::CurrencyId(1), data::time(4)),
        Some(s::JUNIOR)
    );
    assert_eq!(
        sim.contracts()
            .first_enforceable(data::entity(2), l::CurrencyId(1), data::time(2)),
        None
    );
    sim.audit().unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn wal_preserves_inherited_shares_and_rank_after_a_torn_enforcement_tail() {
    use darkworld_kernel_probe::wal::{DurableSimulation, Error as WalError};
    use std::{fs, io::Write, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let dir = Scratch(std::env::temp_dir().join(format!("dwe-s6-rights-{}", std::process::id())));
    let mut wal = DurableSimulation::create(&dir.0, s::opening()).unwrap();
    let mut control = s::opening();
    for plan in s::setup() {
        run(&mut control, plan.clone());
        wal.execute(s::idle(wal.simulation()), plan).unwrap();
    }
    let point = wal.publish_hot_checkpoint().unwrap();
    assert_eq!(&fs::read(point).unwrap()[..8], b"DWE2HOT5");
    drop(wal);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(info.replayed, 0);
    for plan in s::transition().into_iter().chain(s::security()) {
        run(&mut control, plan.clone());
        wal.execute(s::idle(wal.simulation()), plan).unwrap();
    }
    wal.publish_hot_checkpoint().unwrap();
    let plan = s::event(425);
    assert_eq!(
        wal.execute(s::due(wal.simulation()), plan.clone()).unwrap(),
        control
            .execute(control.basis(), s::due(&control), plan)
            .unwrap()
    );
    let plan = s::guarantee(430, 15);
    assert_eq!(
        wal.execute(s::late(), plan.clone()).unwrap(),
        control.execute(control.basis(), s::late(), plan).unwrap()
    );
    let plan = s::enforce(431, s::SENIOR, 20, Some(s::HOLD));
    let first = wal.execute(s::late(), plan.clone()).unwrap();
    assert_eq!(
        first,
        control.execute(control.basis(), s::late(), plan).unwrap()
    );
    let active = wal.location_for_tx(first.id).unwrap().segment_start;
    let active = dir.0.join(format!("wal-{active:020}.seg"));
    drop(wal);
    let mut torn = fs::OpenOptions::new().append(true).open(active).unwrap();
    torn.write_all(b"DWE2REC1").unwrap();
    torn.sync_all().unwrap();
    drop(torn);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!((info.replayed, info.discarded_tail_bytes), (3, 8));
    assert_eq!(
        wal.simulation()
            .goods()
            .asset(s::asset())
            .unwrap()
            .share(data::entity(4)),
        6000
    );
    assert_eq!(
        wal.simulation()
            .contracts()
            .obligation(s::SENIOR)
            .unwrap()
            .promise
            .creditor,
        data::entity(4)
    );
    assert!(matches!(
        wal.execute(s::late(), s::enforce(433, s::JUNIOR, 30, None)),
        Err(WalError::State(Error::Contract(c::Error::Priority)))
    ));
    assert!(matches!(
        wal.execute(s::late(), s::enforce(431, s::SENIOR, 20, Some(s::HOLD))),
        Err(WalError::State(Error::Duplicate))
    ));
    for plan in [
        s::enforce(432, s::SENIOR, 20, None),
        s::enforce(433, s::JUNIOR, 30, None),
    ] {
        assert_eq!(
            wal.execute(s::late(), plan.clone()).unwrap(),
            control.execute(control.basis(), s::late(), plan).unwrap()
        );
    }
    assert_eq!(
        wal.export_snapshot().unwrap(),
        save::encode(&control).unwrap()
    );
    confirm_end(wal.simulation());
}
