use darkworld_kernel_probe::composite::{Action, ExecuteError};
use darkworld_kernel_probe::economy_scheduler::{
    Access, Error, Intent, Key, Outcome, Row, Scheduler, Task, Trace,
};
use darkworld_kernel_probe::holds::ReservationId;
use darkworld_kernel_probe::scheduler::{ScheduleError, TaskId};
use darkworld_kernel_probe::simulation::{Mode, Plan, QueueIntent};
use darkworld_kernel_probe::timeline::Edit;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, property as prop, save};
use std::sync::Arc;

#[path = "support/s2b.rs"]
mod data;
#[path = "support/watch.rs"]
mod links;
#[path = "support/s2d.rs"]
mod scenario;

fn task(
    id: u64,
    writes: &[Key],
    action: impl Fn(&darkworld_kernel_probe::economy_scheduler::Projection) -> Result<Option<Intent>, String>
        + Send
        + Sync
        + 'static,
) -> Task {
    Task {
        id: TaskId(id),
        phase: 1,
        after: vec![],
        access: Access {
            writes: writes.iter().copied().collect(),
            ..Access::default()
        },
        handler: Arc::new(action),
    }
}

fn direct(serial: u32, op: darkworld_kernel_probe::composite::Operation) -> Option<Intent> {
    let Action::Economy(economy) = op.action else {
        panic!("economy required")
    };
    let mut plan = Plan::new(data::tx(u64::from(serial)), data::entity(2), "scheduled");
    plan.economy = economy;
    Some(Intent::Direct(Box::new(plan)))
}

fn barrier(mut task: Task) -> Task {
    task.access.exclusive = true;
    task
}

fn contention() -> Vec<Task> {
    let account = Key::Account(l::AccountId(1));
    let reserve = ReservationId(1);
    let from = m::LotId(1);
    let workshop = scenario::workshop();
    let mut check_deal = task(8, &[Key::Asset(workshop)], move |view| {
        assert!(
            matches!(view.row(Key::Asset(workshop)), Some(Some(Row::Asset(a))) if a.title.owner == data::entity(2))
        );
        Ok(direct(
            208,
            data::goods(
                208,
                vec![m::Operation::Property(prop::Action::Transfer {
                    asset: workshop,
                    to: data::entity(3),
                })],
            ),
        ))
    });
    check_deal.after = vec![TaskId(7)];
    check_deal.phase = 2;
    vec![
        task(1, &[account, Key::MoneyHold(reserve)], move |view| {
            assert_eq!(view.row(Key::MoneyHold(reserve)), Some(None));
            assert_eq!(view.row(Key::Lot(from)), None);
            Ok(direct(201, data::pay(201, vec![l::Leg::Hold { account: l::AccountId(1), id: reserve, amount: Money::new(70) }])))
        }),
        task(2, &[Key::Lot(from), Key::GoodsHold(reserve)], move |_| Ok(direct(202, data::goods(202, vec![m::Operation::Hold { lot: from, id: reserve, units: 18 }])))),
        task(3, &[account, Key::Account(l::AccountId(2))], move |view| {
            assert!(matches!(view.row(account), Some(Some(Row::Account(_, balance, available))) if balance.raw() == 100 && available.raw() == 30));
            Ok(direct(203, data::transfer(203, 1, 2, 40)))
        }),
        task(4, &[Key::Lot(from), Key::Lot(m::LotId(9)), Key::Container(m::ContainerId(1)), Key::Container(m::ContainerId(2))], move |view| {
            assert!(matches!(view.row(Key::Lot(from)), Some(Some(Row::Lot(_, 2)))));
            Ok(direct(204, data::delivery(204, 9, 3)))
        }),
        task(5, &[Key::Lot(from), Key::GoodsHold(reserve)], move |_| Ok(direct(205, data::goods(205, vec![m::Operation::Release { id: reserve, units: 16 }])))),
        task(6, &[account, Key::MoneyHold(reserve)], move |_| Ok(direct(206, data::pay(206, vec![l::Leg::Release { id: reserve, amount: Money::new(70) }])))),
        barrier(task(7, &[], |_| Ok(Some(Intent::Composite(scenario::deal(3)))))),
        check_deal,
        barrier(task(9, &[], |_| {
            let mut plan = Plan::new(data::tx(209), data::entity(2), "cancel courier");
            plan.queue.push(QueueIntent::Raw(Edit::Cancel(data::event(2, 0).key)));
            Ok(Some(Intent::Direct(Box::new(plan))))
        })),
    ].into_iter().map(|mut task| { if task.id == TaskId(9) { task.phase = 2; }; task }).collect()
}

fn certify(trace: &[Trace], sim: &darkworld_kernel_probe::simulation::Simulation) {
    assert_eq!(trace.len(), 9);
    assert_eq!(trace[0].wave, trace[1].wave);
    assert!(trace[2].wave > trace[0].wave);
    assert!(matches!(
        trace[2].outcome,
        Outcome::Rejected(ExecuteError::Simulation(_))
    ));
    assert!(matches!(
        trace[3].outcome,
        Outcome::Rejected(ExecuteError::Simulation(_))
    ));
    assert!(trace
        .iter()
        .enumerate()
        .all(|(i, r)| i == 2 || i == 3 || matches!(r.outcome, Outcome::Committed(_))));
    assert_eq!(sim.money().supply(l::CurrencyId(1)), Some(120));
    assert_eq!(sim.money().balance(l::AccountId(1)).unwrap().raw(), 110);
    assert_eq!(sim.goods().load(m::ContainerId(1)).unwrap().mass_g, 17_000);
    assert_eq!(sim.goods().load(m::ContainerId(2)).unwrap().mass_g, 3_000);
    assert_eq!(
        sim.contracts()
            .pledged_to(c::Security::Lien(scenario::collateral())),
        Some(c::ObligationId(1))
    );
    assert_eq!(
        sim.goods().asset(scenario::workshop()).unwrap().title.owner,
        data::entity(3)
    );
    assert!(sim.agenda().get(data::event(2, 0).key).is_none());
    assert_eq!(
        sim.agenda().get(data::event(3, 0).key).unwrap().spec.at,
        data::time(21)
    );
    sim.audit().unwrap();
}

#[test]
fn money_goods_titles_and_nested_deal_are_deterministic_at_all_worker_counts() {
    let mut expected = None;
    for workers in [1, 2, 4, 8, 12] {
        let mut sim = scenario::opening();
        let basis = sim.basis();
        let mut tasks = contention();
        if workers > 1 {
            tasks.reverse();
        }
        let trace = Scheduler::new(workers)
            .unwrap()
            .run(&mut sim, basis, &tasks)
            .unwrap();
        certify(&trace, &sim);
        for serial in [261, 262] {
            let receipt = sim
                .execute(
                    sim.basis(),
                    data::mode(&sim),
                    Plan::new(data::tx(serial), data::entity(2), "process scheduled event"),
                )
                .unwrap();
            assert_eq!(receipt.automatic_action, serial == 262);
        }
        let sample = (trace, save::encode(&sim).unwrap());
        if let Some(first) = &expected {
            assert_eq!(first, &sample);
        } else {
            expected = Some(sample);
        }
    }
}

#[test]
fn scope_violation_and_worker_panic_abort_wave_without_allocating_transaction_ids() {
    for scoped_failure in [false, true] {
        let mut sim = scenario::opening();
        let basis = sim.basis();
        let bytes = save::encode(&sim).unwrap();
        let tasks = [
            task(1, &[], |_| {
                Ok(Some(Intent::Direct(Box::new(Plan::new(
                    data::tx(250),
                    data::entity(2),
                    "valid sibling",
                )))))
            }),
            task(2, &[], move |_| {
                if scoped_failure {
                    Ok(direct(251, data::transfer(251, 1, 2, 1)))
                } else {
                    panic!("injected handler panic")
                }
            }),
        ];
        let err = Scheduler::new(4)
            .unwrap()
            .run(&mut sim, basis, &tasks)
            .unwrap_err();
        assert!(err.completed.is_empty());
        match err.error {
            Error::Scope(TaskId(2)) => assert!(scoped_failure),
            Error::Worker(ScheduleError::Panic(TaskId(2))) => assert!(!scoped_failure),
            other => panic!("{other:?}"),
        }
        assert_eq!(save::encode(&sim).unwrap(), bytes);
        sim.execute(
            basis,
            Mode::Idle { at: data::time(0) },
            Plan::new(data::tx(250), data::entity(2), "retry"),
        )
        .unwrap();
    }
}

#[test]
fn stale_basis_and_cancellation_stop_dependents_without_preventing_other_tasks() {
    let mut sim = scenario::opening();
    let stale = sim.basis();
    sim.execute(
        stale,
        Mode::Idle { at: data::time(0) },
        Plan::new(data::tx(250), data::entity(2), "advance revision"),
    )
    .unwrap();
    let mut blocked = task(2, &[], |_| panic!("cancelled prerequisite"));
    blocked.after.push(TaskId(1));
    let tasks = [
        task(1, &[], |_| Ok(None)),
        blocked,
        task(3, &[], |_| {
            Ok(Some(Intent::Direct(Box::new(Plan::new(
                data::tx(253),
                data::entity(2),
                "independent",
            )))))
        }),
    ];
    let mut scheduler = Scheduler::new(2).unwrap();
    assert!(matches!(
        scheduler.run(&mut sim, stale, &tasks).unwrap_err().error,
        Error::StaleBasis
    ));
    let basis = sim.basis();
    let mut meter = darkworld_kernel_probe::profile::Profiler::default();
    meter.jobs = u64::MAX;
    meter.accepted_transactions = u64::MAX;
    let trace = scheduler
        .run_profiled(&mut sim, basis, &tasks, &mut meter)
        .unwrap();
    assert_eq!(meter.jobs, u64::MAX);
    assert_eq!(meter.accepted_transactions, u64::MAX);
    assert_eq!(trace[0].outcome, Outcome::Cancelled);
    assert_eq!(trace[1].outcome, Outcome::SkippedDependency);
    assert!(matches!(trace[2].outcome, Outcome::Committed(_)));
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn durable_scheduler_restores_same_bytes_and_keeps_cold_history() {
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{fs, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = Scratch(std::env::temp_dir().join(format!("dwe-s4-{}", std::process::id())));
    let mut store = DurableSimulation::create(&dir.0, scenario::opening()).unwrap();
    let basis = store.simulation().basis();
    let trace = Scheduler::new(8)
        .unwrap()
        .run_durable(&mut store, basis, &contention())
        .unwrap();
    certify(&trace, store.simulation());
    let bytes = save::encode(store.simulation()).unwrap();
    store.publish_hot_checkpoint().unwrap();
    drop(store);
    let (mut store, recovery) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(recovery.skipped_archive_frames, 7);
    assert_eq!(store.export_snapshot().unwrap(), bytes);
    assert!(store.receipt(data::tx(11)).is_some());
    assert!(store.receipt(data::tx(203)).is_none());
    for serial in [261, 262] {
        let mode = data::mode(store.simulation());
        let receipt = store
            .execute(
                mode,
                Plan::new(data::tx(serial), data::entity(2), "process scheduled event"),
            )
            .unwrap();
        assert_eq!(receipt.automatic_action, serial == 262);
    }
}

#[test]
fn cross_region_move_is_rejected_without_charging_the_buyer() {
    use darkworld_kernel_probe::exchange::Trade;
    use darkworld_kernel_probe::simulation::Economy;
    use darkworld_kernel_probe::world::Presence;
    let mut sim = data::bootstrap_located(0, true);
    let from = m::ContainerId(1);
    let to = m::ContainerId(2);
    let lot = m::LotId(1);
    let new_lot = m::LotId(6);
    let buyer = l::AccountId(1);
    let seller = l::AccountId(2);
    let mut trade = task(
        1,
        &[
            Key::Account(buyer),
            Key::Account(seller),
            Key::Container(from),
            Key::Container(to),
            Key::Lot(lot),
            Key::Lot(new_lot),
        ],
        move |view| {
            let place = |id| match view.row(Key::Place(id)) {
                Some(Some(Row::Place(Presence::At(place)))) => *place,
                _ => panic!("missing projected actor location"),
            };
            assert_ne!(place(data::entity(2)), place(data::entity(3)));
            let id = data::tx(260);
            let (money, goods) = Trade {
                id,
                actor: data::entity(2),
                memo: "cross-region purchase".into(),
                buyer,
                seller,
                lot,
                destination: to,
                new_lot,
                units: 2,
                unit_price: Money::new(4),
                money_hold: None,
                goods_hold: None,
                approvers: [data::entity(2), data::entity(3)].into_iter().collect(),
            }
            .intents()
            .unwrap();
            let mut plan = Plan::new(id, data::entity(2), "cross-region purchase");
            plan.economy = Economy::Direct {
                money: Some(money),
                goods: Some(goods),
            };
            Ok(Some(Intent::Direct(Box::new(plan))))
        },
    );
    trade
        .access
        .reads
        .extend([Key::Place(data::entity(2)), Key::Place(data::entity(3))]);
    let basis = sim.basis();
    let trace = Scheduler::new(4)
        .unwrap()
        .run(&mut sim, basis, &[trade])
        .unwrap();
    assert_eq!(
        trace[0].outcome,
        Outcome::Rejected(ExecuteError::Simulation(
            darkworld_kernel_probe::simulation::Error::Goods(m::Error::WrongLocation)
        ))
    );
    assert_eq!(sim.money().balance(buyer), Some(Money::new(100)));
    assert_eq!(sim.money().balance(seller), Some(Money::new(20)));
    assert!(sim.goods().lot(new_lot).is_none());
    sim.audit().unwrap();
}
