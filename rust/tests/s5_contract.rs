use darkworld_kernel_probe::simulation::{Error, Plan, Simulation, Watch};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{ledger as l, materials as m, save};
use l::{AccountChange as A, Leg};
use m::{Operation as O, WarehouseChange as W};

#[path = "support/economy_opening.rs"]
mod data;
#[path = "support/s5.rs"]
mod s5;

fn execute(sim: &mut Simulation, plan: Plan) {
    sim.execute(sim.basis(), s5::idle(sim), plan).unwrap();
}

fn reject(sim: &mut Simulation, plan: Plan, error: Error) {
    let bytes = save::encode(sim).unwrap();
    assert_eq!(sim.execute(sim.basis(), s5::idle(sim), plan), Err(error));
    assert_eq!(save::encode(sim).unwrap(), bytes);
}

fn check_transit(sim: &Simulation) {
    let d = s5::dispatch();
    let t = sim.goods().transit(d.cargo).unwrap();
    assert_eq!(t.cargo.units, 3);
    assert_eq!(t.cargo.parent, Some(d.from));
    assert_eq!(t.cargo.origin, sim.goods().lot(d.from).unwrap().origin);
    assert!(sim.goods().lot(d.cargo).is_none());
    assert_eq!(sim.goods().lot(d.from).unwrap().units, 17);
    assert_eq!(sim.goods().load(d.to).unwrap().mass_g, 0);
    assert_eq!(sim.goods().incoming_load(d.to).unwrap().mass_g, 3000);
    assert_eq!(sim.goods().lost_mass(), 0);
    assert_eq!(
        sim.watch(d.event),
        Some(Watch::Cargo {
            lot: d.cargo,
            arrival: d.arrival
        })
    );
    sim.audit().unwrap();
}

#[test]
fn s5_registration_controls_and_tombstones_are_checked() {
    let mut sim = s5::opening();
    reject(
        &mut sim,
        s5::money(200, &[3], Leg::Account(A::Open(s5::account()))),
        Error::Money(l::LedgerError::UnauthorizedDebit),
    );
    let before = save::encode(&sim).unwrap();
    assert_eq!(&before[8..10], &[1, 0]);
    for plan in s5::setup() {
        execute(&mut sim, plan);
    }
    assert_eq!(
        sim.money()
            .account_definition(s5::ACCOUNT)
            .unwrap()
            .controller,
        data::entity(3)
    );
    assert_eq!(
        sim.goods()
            .container_definition(s5::HUB)
            .unwrap()
            .controller,
        data::entity(3)
    );
    reject(
        &mut sim,
        s5::money(211, &[2], s5::transfer(s5::ACCOUNT, l::AccountId(1), 10)),
        Error::Money(l::LedgerError::UnauthorizedDebit),
    );
    reject(
        &mut sim,
        s5::money(212, &[2, 3], Leg::Account(A::Close(s5::ACCOUNT))),
        Error::Money(l::LedgerError::AccountInUse),
    );
    reject(
        &mut sim,
        s5::goods(214, &[2], O::Warehouse(W::Close(s5::HUB))),
        Error::Goods(m::Error::Unauthorized),
    );
    for plan in s5::clear_and_close()
        .into_iter()
        .filter(|p| p.id != data::tx(213))
    {
        execute(&mut sim, plan);
    }
    assert!(sim.money().account_definition(s5::ACCOUNT).is_none());
    assert_eq!(sim.money().supply(l::CurrencyId(1)), Some(120));
    assert!(sim.goods().container_definition(s5::HUB).is_none());
    let bytes = save::encode(&sim).unwrap();
    assert_eq!(&bytes[8..10], &[5, 0]);
    let mut sim = save::decode(&bytes, None).unwrap();
    reject(
        &mut sim,
        s5::money(220, &[2], Leg::Account(A::Open(s5::account()))),
        Error::Money(l::LedgerError::DuplicateAccount),
    );
    reject(
        &mut sim,
        s5::goods(221, &[2], O::Warehouse(W::Open(s5::hub()))),
        Error::Goods(m::Error::DuplicateDefinition),
    );
    assert_eq!(save::encode(&sim).unwrap(), bytes);
}

#[test]
fn s5_transport_reserves_space_and_custody_until_its_event() {
    let mut sim = s5::opening();
    for plan in s5::setup() {
        execute(&mut sim, plan);
    }
    let d = s5::dispatch();
    reject(
        &mut sim,
        s5::goods(205, &[2], O::Dispatch(d)),
        Error::Goods(m::Error::Unauthorized),
    );
    execute(&mut sim, s5::goods(205, &[3], O::Dispatch(d)));
    check_transit(&sim);
    let bytes = save::encode(&sim).unwrap();
    let mut sim = save::decode(&bytes, None).unwrap();
    assert_eq!(save::encode(&sim).unwrap(), bytes);
    reject(
        &mut sim,
        s5::goods(214, &[3], O::Warehouse(W::Close(s5::HUB))),
        Error::Goods(m::Error::WarehouseInUse),
    );
    reject(
        &mut sim,
        s5::goods(222, &[3], O::Warehouse(W::Close(s5::FROM))),
        Error::Goods(m::Error::WarehouseInUse),
    );
    reject(
        &mut sim,
        s5::goods(223, &[], O::Arrive { cargo: d.cargo }),
        Error::WatchMismatch,
    );
    reject(&mut sim, s5::cancel(), Error::WatchMismatch);
    let mut second = d;
    second.units = 1;
    second.cargo = m::LotId(40);
    second.event = data::event(21, 0).key;
    reject(
        &mut sim,
        s5::goods(224, &[3], O::Dispatch(second)),
        Error::Goods(m::Error::Capacity),
    );
    check_transit(&sim);
    let mode = data::mode(&sim);
    sim.execute(
        sim.basis(),
        mode,
        Plan::new(data::tx(210), data::entity(2), "opening event"),
    )
    .unwrap();
    let receipt = sim
        .execute(
            sim.basis(),
            s5::arrival(&sim),
            Plan::new(data::tx(216), data::entity(2), "arrival"),
        )
        .unwrap();
    assert!(receipt.automatic_action);
    assert_eq!(receipt.at, data::time(10));
    assert!(sim.goods().transit(d.cargo).is_none());
    assert_eq!(sim.goods().lot(d.cargo).unwrap().units, 3);
    assert_eq!(sim.goods().incoming_load(d.to).unwrap().mass_g, 0);
    for plan in s5::clear_and_close() {
        execute(&mut sim, plan);
    }
    assert_eq!(sim.goods().load(s5::DESTINATION).unwrap().mass_g, 3000);
    assert_eq!(sim.goods().load(s5::FROM).unwrap().mass_g, 17000);
    assert_eq!(sim.money().balance(l::AccountId(1)), Some(Money::new(100)));
    sim.audit().unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn s5_wal_replays_dispatch_once_then_restores_hot_cargo_and_closures() {
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{fs, io::Write, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = Scratch(std::env::temp_dir().join(format!("dwe-s5-{}", std::process::id())));
    let mut store = DurableSimulation::create(&dir.0, s5::opening()).unwrap();
    for plan in s5::setup() {
        store.execute(s5::idle(store.simulation()), plan).unwrap();
    }
    store.publish_hot_checkpoint().unwrap();
    store
        .execute(
            s5::idle(store.simulation()),
            s5::goods(205, &[3], O::Dispatch(s5::dispatch())),
        )
        .unwrap();
    let pending = save::encode(store.simulation()).unwrap();
    drop(store);
    let (mut store, recovery) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(recovery.replayed, 1);
    check_transit(store.simulation());
    assert_eq!(store.export_snapshot().unwrap(), pending);
    store.publish_hot_checkpoint().unwrap();
    drop(store);
    let active = dir.0.join(format!(
        "wal-{:020}.seg",
        recovery.checkpoint_revision.unwrap() + 2
    ));
    let mut interrupted = fs::OpenOptions::new().append(true).open(active).unwrap();
    interrupted.write_all(b"DWE2REC1").unwrap();
    interrupted.sync_all().unwrap();
    drop(interrupted);
    let (mut store, recovery) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(recovery.replayed, 0);
    assert_eq!(recovery.discarded_tail_bytes, 8);
    check_transit(store.simulation());
    assert_eq!(store.export_snapshot().unwrap(), pending);
    let mut control = save::decode(&pending, None).unwrap();
    for serial in [210, 216] {
        let plan = Plan::new(data::tx(serial), data::entity(2), "dispatch due event");
        let a = control
            .execute(control.basis(), s5::arrival(&control), plan.clone())
            .unwrap();
        let b = store
            .execute(s5::arrival(store.simulation()), plan)
            .unwrap();
        assert_eq!(a, b);
    }
    for plan in s5::clear_and_close() {
        execute(&mut control, plan.clone());
        store.execute(s5::idle(store.simulation()), plan).unwrap();
    }
    let expected = save::encode(&control).unwrap();
    assert_eq!(store.export_snapshot().unwrap(), expected);
    store.publish_hot_checkpoint().unwrap();
    drop(store);
    let (mut store, recovery) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(recovery.replayed, 0);
    assert_eq!(store.export_snapshot().unwrap(), expected);
    assert!(store.receipt(data::tx(205)).is_some());
    assert!(store.receipt(data::tx(216)).unwrap().automatic_action);
    assert!(matches!(
        store.execute(
            s5::idle(store.simulation()),
            s5::goods(225, &[2], O::Warehouse(W::Open(s5::hub())))
        ),
        Err(darkworld_kernel_probe::wal::Error::State(Error::Goods(
            m::Error::DuplicateDefinition
        )))
    ));
    assert!(matches!(
        store.execute(
            s5::idle(store.simulation()),
            s5::money(226, &[2], Leg::Account(A::Open(s5::account())))
        ),
        Err(darkworld_kernel_probe::wal::Error::State(Error::Money(
            l::LedgerError::DuplicateAccount
        )))
    ));
}

#[test]
fn s5_last_settlement_account_cannot_close_with_unpaid_debt() {
    use darkworld_kernel_probe::contracts::{self as c, Action};
    use darkworld_kernel_probe::simulation::Economy;
    let mut sim = s5::opening();
    execute(
        &mut sim,
        s5::money(
            250,
            &[3],
            s5::transfer(l::AccountId(2), l::AccountId(1), 20),
        ),
    );
    let debtor = data::entity(3);
    let creditor = data::entity(2);
    let agreement = c::Agreement {
        id: c::AgreementId(1),
        a: debtor,
        b: creditor,
        label: "supplier loan".into(),
    };
    let promise = c::Promise {
        id: c::ObligationId(1),
        debtor,
        creditor,
        terms: c::Terms::Money(l::CurrencyId(1)),
        amount: 5,
        due: data::time(30),
    };
    let mut plan = Plan::new(data::tx(251), creditor, "open promise");
    plan.economy = Economy::Contract(c::Command {
        id: plan.id,
        actor: creditor,
        memo: plan.memo.clone(),
        approvers: [debtor, creditor].into_iter().collect(),
        action: Action::Open {
            agreement,
            promises: vec![promise],
        },
    });
    execute(&mut sim, plan);
    reject(
        &mut sim,
        s5::money(252, &[3], Leg::Account(A::Close(l::AccountId(2)))),
        Error::Money(l::LedgerError::AccountInUse),
    );
    assert_eq!(
        sim.contracts()
            .obligation(c::ObligationId(1))
            .unwrap()
            .remaining(),
        5
    );
}
