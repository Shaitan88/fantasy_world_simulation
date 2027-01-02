use darkworld_kernel_probe::composite::ExecuteError;
use darkworld_kernel_probe::economy_scheduler::{Access, Intent, Outcome, Scheduler, Task};
use darkworld_kernel_probe::holds::HoldError;
use darkworld_kernel_probe::scheduler::TaskId;
use darkworld_kernel_probe::simulation::{Error, Mode, Plan, QueueIntent, Simulation};
use darkworld_kernel_probe::timeline::Edit;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, save};
use std::sync::Arc;

#[path = "support/economy_opening.rs"]
mod data;
#[path = "support/s6.rs"]
mod s;

fn run(sim: &mut Simulation, p: Plan) {
    sim.execute(sim.basis(), s::idle(sim), p).unwrap();
}

fn reject(sim: &mut Simulation, p: Plan, expected: Error) {
    let before = save::encode(sim).unwrap();
    assert_eq!(sim.execute(sim.basis(), s::idle(sim), p), Err(expected));
    assert_eq!(save::encode(sim).unwrap(), before);
}

fn process(sim: &mut Simulation, serial: u64) -> bool {
    sim.execute(sim.basis(), s::due(sim), s::event(serial))
        .unwrap()
        .automatic_action
}

fn funded() -> Simulation {
    let mut sim = s::opening();
    for p in [
        s::agreements(),
        s::fund(),
        s::timed_money(),
        s::timed_goods(),
    ] {
        run(&mut sim, p);
    }
    sim
}

fn claim_tasks() -> Vec<Task> {
    [12, 11]
        .into_iter()
        .map(|id| Task {
            id: TaskId(id),
            phase: 1,
            after: vec![],
            access: Access {
                exclusive: true,
                ..Access::default()
            },
            handler: Arc::new(move |_| {
                Ok(Some(Intent::Direct(Box::new(s::claim(
                    300 + id + 10,
                    4,
                    40,
                    s::DEBT,
                )))))
            }),
        })
        .collect()
}

#[test]
fn competing_s4_claims_have_one_deterministic_winner_and_one_partial_payment() {
    let mut snapshot = None;
    for workers in [1, 2, 4, 8, 12] {
        let mut sim = funded();
        let basis = sim.basis();
        let mut tasks = claim_tasks();
        if workers % 4 == 0 {
            tasks.reverse();
        }
        let trace = Scheduler::new(workers)
            .unwrap()
            .run(&mut sim, basis, &tasks)
            .unwrap();
        assert_eq!(trace[0].id, TaskId(11));
        assert!(matches!(trace[0].outcome, Outcome::Committed(_)));
        assert_eq!(trace[1].id, TaskId(12));
        assert!(matches!(
            &trace[1].outcome,
            Outcome::Rejected(ExecuteError::Simulation(Error::Contract(c::Error::Money(
                l::LedgerError::Reservation(HoldError::Overdraw)
            ))))
        ));
        assert_eq!(sim.money().reservation(s::SECURITY).unwrap().units, 30);
        assert_eq!(sim.money().balance(s::DEBTOR), Some(Money::new(60)));
        assert_eq!(sim.money().balance(s::CREDITOR), Some(Money::new(60)));
        assert_eq!(sim.contracts().obligation(s::DEBT).unwrap().paid, 40);
        let observed = (trace, save::encode(&sim).unwrap());
        if let Some(expected) = &snapshot {
            assert_eq!(expected, &observed);
        } else {
            snapshot = Some(observed);
        }
    }
}

#[test]
fn escrow_is_bound_to_the_claim_and_survives_debtor_and_agent_departure() {
    let mut sim = funded();
    reject(
        &mut sim,
        s::claim(305, 5, 10, s::DEBT),
        Error::Contract(c::Error::Unauthorized),
    );
    reject(
        &mut sim,
        s::claim(305, 4, 10, c::ObligationId(2)),
        Error::Contract(c::Error::Money(l::LedgerError::UnauthorizedDebit)),
    );
    reject(
        &mut sim,
        s::money(
            305,
            2,
            &[2],
            l::Leg::Release {
                id: s::SECURITY,
                amount: Money::new(1),
            },
        ),
        Error::Money(l::LedgerError::Reservation(HoldError::Restricted)),
    );
    reject(
        &mut sim,
        s::money(
            305,
            4,
            &[4],
            l::Leg::EscrowPay {
                id: s::SECURITY,
                from: s::DEBTOR,
                to: s::CREDITOR,
                amount: Money::new(1),
                obligation: s::DEBT,
            },
        ),
        Error::WatchMismatch,
    );
    run(&mut sim, s::claim(305, 4, 40, s::DEBT));
    run(&mut sim, s::retire());
    reject(&mut sim, s::claim(306, 4, 10, s::DEBT), Error::Reference);
    run(&mut sim, s::claim(306, 5, 20, s::DEBT));
    assert_eq!(sim.contracts().obligation(s::DEBT).unwrap().remaining(), 30);
    assert_eq!(sim.money().reservation(s::SECURITY).unwrap().units, 10);
    assert!(!process(&mut sim, 323));
    assert!(process(&mut sim, 324));
    assert!(process(&mut sim, 325));
    assert!(process(&mut sim, 326));
    assert_eq!(sim.now(), data::time(10));
    assert!(sim.money().reservation(s::TIMED).is_none());
    assert!(sim.goods().reservation(s::TIMED).is_none());
    assert!(sim.money().reservation(s::SECURITY).is_none());
    assert_eq!(sim.goods().lot(m::LotId(1)).unwrap().units, 20);
    assert_eq!(sim.money().available(s::DEBTOR), Some(Money::new(40)));
    assert_eq!(sim.money().balance(s::CREDITOR), Some(Money::new(80)));
    assert_eq!(sim.money().supply(l::CurrencyId(1)), Some(120));
    assert_eq!(sim.contracts().obligation(s::DEBT).unwrap().paid, 60);
    assert_eq!(
        sim.contracts().obligation(c::ObligationId(2)).unwrap().paid,
        0
    );
    sim.audit().unwrap();
}

#[test]
fn expiry_is_protected_and_an_already_released_reserve_expires_as_a_no_op() {
    let mut sim = funded();
    let mut cancel = s::event(305);
    cancel
        .queue
        .push(QueueIntent::Raw(Edit::Cancel(s::expiry(41, 8).event)));
    reject(&mut sim, cancel, Error::WatchMismatch);
    reject(
        &mut sim,
        s::money(305, 2, &[], l::Leg::Expire { id: s::TIMED }),
        Error::WatchMismatch,
    );
    let at = data::time(8);
    assert_eq!(
        sim.execute(sim.basis(), Mode::Idle { at }, s::event(305)),
        Err(Error::Queue(
            darkworld_kernel_probe::timeline::QueueError::DueEvents
        ))
    );
    run(
        &mut sim,
        s::money(
            305,
            2,
            &[2],
            l::Leg::Release {
                id: s::TIMED,
                amount: Money::new(20),
            },
        ),
    );
    let snapshot = save::encode(&sim).unwrap();
    assert_eq!(&snapshot[8..10], &[7, 0]);
    let mut sim = save::decode(&snapshot, None).unwrap();
    assert!(!process(&mut sim, 306)); // previously scheduled economic cycle
    assert!(!process(&mut sim, 307)); // the consumed money reserve still has its event
    assert!(process(&mut sim, 308)); // goods reserve with the same numeric ID
    assert!(process(&mut sim, 309)); // escrow refund
    assert_eq!(sim.money().balance(s::DEBTOR), Some(Money::new(100)));
    assert_eq!(sim.money().available(s::DEBTOR), Some(Money::new(100)));
    sim.audit().unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn wal_replays_only_the_surviving_claim_and_recovers_expiry_after_a_torn_tail() {
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{fs, io::Write, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = Scratch(std::env::temp_dir().join(format!("dwe-s6-{}", std::process::id())));
    let mut control = s::opening();
    let mut wal = DurableSimulation::create(&dir.0, s::opening()).unwrap();
    for p in [
        s::agreements(),
        s::fund(),
        s::timed_money(),
        s::timed_goods(),
    ] {
        run(&mut control, p.clone());
        wal.execute(s::idle(wal.simulation()), p).unwrap();
    }
    let point = wal.publish_hot_checkpoint().unwrap();
    assert_eq!(&fs::read(point).unwrap()[..8], b"DWE2HOT4");
    drop(wal);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(info.replayed, 0);
    for p in [
        s::claim(305, 4, 40, s::DEBT),
        s::retire(),
        s::claim(306, 5, 20, s::DEBT),
    ] {
        run(&mut control, p.clone());
        wal.execute(s::idle(wal.simulation()), p).unwrap();
    }
    let active = dir.0.join(format!(
        "wal-{:020}.seg",
        info.checkpoint_revision.unwrap() + 1
    ));
    drop(wal);
    let mut torn = fs::OpenOptions::new().append(true).open(active).unwrap();
    torn.write_all(b"DWE2REC1").unwrap();
    torn.sync_all().unwrap();
    drop(torn);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!((info.replayed, info.discarded_tail_bytes), (3, 8));
    assert_eq!(
        wal.simulation()
            .money()
            .reservation(s::SECURITY)
            .unwrap()
            .units,
        10
    );
    assert_eq!(
        wal.export_snapshot().unwrap(),
        save::encode(&control).unwrap()
    );
    assert!(matches!(
        wal.execute(s::idle(wal.simulation()), s::claim(306, 5, 20, s::DEBT)),
        Err(darkworld_kernel_probe::wal::Error::State(Error::Duplicate))
    ));
    for n in 323..=326 {
        assert_eq!(
            process(&mut control, n),
            wal.execute(s::due(wal.simulation()), s::event(n))
                .unwrap()
                .automatic_action
        );
    }
    let final_bytes = save::encode(&control).unwrap();
    wal.publish_hot_checkpoint().unwrap();
    drop(wal);
    let (wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(info.replayed, 0);
    assert_eq!(wal.export_snapshot().unwrap(), final_bytes);
    assert_eq!(
        wal.simulation()
            .contracts()
            .obligation(s::DEBT)
            .unwrap()
            .paid,
        60
    );
    assert!(wal.simulation().money().reservation(s::SECURITY).is_none());
}

#[test]
fn timed_goods_back_a_partial_delivery_and_expiry_releases_only_the_remainder() {
    use darkworld_kernel_probe::simulation::Economy;
    let mut sim = s::opening();
    let command = |n, action, approvals: &[u64]| {
        let mut plan = Plan::new(data::tx(n), data::entity(3), "grain agreement");
        plan.economy = Economy::Contract(c::Command {
            id: plan.id,
            actor: plan.actor,
            memo: plan.memo.clone(),
            approvers: approvals.iter().map(|&id| data::entity(id)).collect(),
            action,
        });
        plan
    };
    run(
        &mut sim,
        command(
            330,
            c::Action::Open {
                agreement: c::Agreement {
                    id: c::AgreementId(3),
                    a: data::entity(3),
                    b: data::entity(2),
                    label: "grain subscription".into(),
                },
                promises: vec![c::Promise {
                    id: c::ObligationId(3),
                    debtor: data::entity(3),
                    creditor: data::entity(2),
                    terms: c::Terms::Goods {
                        resource: m::ResourceId(1),
                        min_quality: 8000,
                    },
                    amount: 5,
                    due: data::time(20),
                }],
            },
            &[2, 3],
        ),
    );
    run(&mut sim, s::timed_goods());
    run(
        &mut sim,
        command(
            331,
            c::Action::Attach {
                obligation: c::ObligationId(3),
                key: c::Security::GoodsHold(s::TIMED),
            },
            &[2, 3],
        ),
    );
    let delivery = command(
        332,
        c::Action::Deliver {
            obligation: c::ObligationId(3),
            from: m::LotId(1),
            to: m::ContainerId(2),
            new_lot: m::LotId(8),
            units: 2,
            hold: Some(s::TIMED),
        },
        &[2, 3],
    );
    run(&mut sim, delivery);
    assert_eq!(sim.goods().reservation(s::TIMED).unwrap().units, 1);
    assert_eq!(sim.goods().lot(m::LotId(8)).unwrap().units, 2);
    let expired = m::Transaction {
        id: data::tx(333),
        actor: data::entity(3),
        memo: "late claim".into(),
        approvers: [data::entity(3)].into_iter().collect(),
        operations: vec![m::Operation::Claim {
            id: s::TIMED,
            units: 1,
        }],
    };
    assert!(matches!(
        sim.goods()
            .prepare(sim.goods().basis(), data::time(8), &[expired]),
        Err(m::Error::Reservation(HoldError::Expired))
    ));
    assert!(!process(&mut sim, 334));
    assert!(process(&mut sim, 335));
    assert!(sim.goods().reservation(s::TIMED).is_none());
    assert_eq!(sim.goods().available(m::LotId(1)), Some(18));
    assert_eq!(
        sim.contracts()
            .obligation(c::ObligationId(3))
            .unwrap()
            .remaining(),
        3
    );
    sim.audit().unwrap();
}
