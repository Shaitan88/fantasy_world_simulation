#[path = "support/s2b.rs"]
mod data;

use darkworld_kernel_probe::composite::{Action, ExecuteError, PlanError};
use darkworld_kernel_probe::holds::ReservationId;
use darkworld_kernel_probe::simulation::{Economy, Error, Mode, Plan};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, save};
use data::*;

fn reject(
    sim: &mut darkworld_kernel_probe::simulation::Simulation,
    plan: darkworld_kernel_probe::composite::CompositePlan,
    expected: ExecuteError,
) {
    let before = save::encode(sim).unwrap();
    assert_eq!(
        sim.execute_composite(sim.basis(), mode(sim), plan),
        Err(expected)
    );
    assert_eq!(save::encode(sim).unwrap(), before);
}

#[test]
fn independent_bundle_applies_one_receipt_and_roundtrips() {
    let mut first = bootstrap(0);
    let mut second = bootstrap(0);
    let before = first.revisions();
    let plan = mixed(2);
    let mut reversed = plan.clone();
    reversed.operations.reverse();
    let a = first
        .execute_composite(first.basis(), mode(&first), plan)
        .unwrap();
    let b = second
        .execute_composite(second.basis(), mode(&second), reversed)
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(a.after.money, before.money + 1);
    assert_eq!(a.after.goods, before.goods + 1);
    assert_eq!(a.after.contracts, before.contracts + 2);
    assert_eq!(a.created, [(1, entity(4))]);
    assert_eq!(first.journal().len(), 1);
    assert_eq!(first.agenda().pending_count(), 1);
    assert_eq!(
        first.agenda().get(event(2, 2).key).unwrap().spec.at,
        time(2)
    );
    assert_eq!(first.money().balance(l::AccountId(1)), Some(Money::new(85)));
    assert_eq!(first.money().balance(l::AccountId(2)), Some(Money::new(35)));
    assert_eq!(first.money().supply(l::CurrencyId(1)), Some(120));
    assert_eq!(
        [1, 2, 3].map(|id| first.goods().lot(m::LotId(id)).unwrap().units),
        [17, 1, 2]
    );
    for id in [1, 2] {
        assert_eq!(
            first
                .contracts()
                .obligation(c::ObligationId(id))
                .unwrap()
                .remaining(),
            10
        );
    }

    first.audit().unwrap();
    let bytes = save::encode(&first).unwrap();
    assert_eq!(&bytes[8..10], &2u16.to_le_bytes());
    assert_eq!(save::encode(&second).unwrap(), bytes);
    let mut restored = save::decode(&bytes, Some(first.key())).unwrap();
    assert_eq!(save::encode(&restored).unwrap(), bytes);
    for sim in [&mut first, &mut restored] {
        let plan = Plan::new(tx(101), entity(2), "continue after composite");
        sim.execute(sim.basis(), mode(sim), plan).unwrap();
    }
    assert_eq!(
        save::encode(&first).unwrap(),
        save::encode(&restored).unwrap()
    );
}

#[test]
fn late_capacity_failure_preserves_ids_queue_and_every_owner() {
    let mut sim = bootstrap(0);
    reject(
        &mut sim,
        mixed(3),
        ExecuteError::Simulation(Error::Goods(m::Error::Capacity)),
    );
    let basis = sim.basis();
    let before = save::encode(&sim).unwrap();
    let prepared = sim.prepare_composite(basis, mode(&sim), mixed(2)).unwrap();
    assert_eq!(save::encode(&sim).unwrap(), before);
    let committed = sim.commit(prepared).unwrap();
    let mut control = bootstrap(0);
    let clean = control
        .execute_composite(control.basis(), mode(&control), mixed(2))
        .unwrap();
    assert_eq!(committed, clean);
    assert_eq!(save::encode(&sim).unwrap(), save::encode(&control).unwrap());
}

#[test]
fn incoming_money_and_released_holds_cannot_fund_opening_spend() {
    let mut sim = bootstrap(0);
    reject(
        &mut sim,
        envelope(vec![transfer(20, 1, 2, 50), transfer(21, 2, 1, 21)]),
        ExecuteError::Simulation(Error::Money(l::LedgerError::InsufficientFunds)),
    );
    let mut old = Plan::new(tx(24), entity(2), "reserve opening funds");
    old.economy = match pay(
        24,
        vec![l::Leg::Hold {
            account: l::AccountId(2),
            id: ReservationId(1),
            amount: Money::new(15),
        }],
    )
    .action
    {
        Action::Economy(e) => e,
        _ => unreachable!(),
    };
    sim.execute(sim.basis(), Mode::Idle { at: time(0) }, old)
        .unwrap();
    reject(
        &mut sim,
        envelope(vec![
            pay(
                20,
                vec![l::Leg::Release {
                    id: ReservationId(1),
                    amount: Money::new(15),
                }],
            ),
            transfer(21, 2, 1, 6),
        ]),
        ExecuteError::Simulation(Error::Money(l::LedgerError::Reservation(
            darkworld_kernel_probe::holds::HoldError::InsufficientAvailable,
        ))),
    );
}

#[test]
fn aggregate_gross_debits_and_duplicate_lots_are_rejected() {
    let mut sim = bootstrap(0);
    reject(
        &mut sim,
        envelope(vec![transfer(20, 1, 2, 60), transfer(21, 1, 2, 60)]),
        ExecuteError::Simulation(Error::Money(l::LedgerError::InsufficientFunds)),
    );
    reject(
        &mut sim,
        envelope(vec![delivery(20, 2, 1), delivery(21, 2, 1)]),
        ExecuteError::Simulation(Error::Goods(m::Error::DuplicateLot)),
    );
}

#[test]
fn contract_settlement_can_commit_with_other_owner_but_rejects_same_owner() {
    let mut sim = bootstrap(0);
    let loan = || {
        contract(
            20,
            c::Action::OpenLoan {
                agreement: agreement(1),
                promise: promise(1),
                from: l::AccountId(2),
                to: l::AccountId(1),
                principal: 10,
            },
        )
    };
    reject(
        &mut sim,
        envelope(vec![loan(), transfer(21, 1, 2, 1)]),
        ExecuteError::Simulation(Error::IndependentConflict),
    );
    let before = sim.revisions();
    let receipt = sim
        .execute_composite(
            sim.basis(),
            mode(&sim),
            envelope(vec![loan(), open(21, 2), delivery(22, 2, 1)]),
        )
        .unwrap();
    assert_eq!(receipt.after.money, before.money + 1);
    assert_eq!(receipt.after.goods, before.goods + 1);
    assert_eq!(receipt.after.contracts, before.contracts + 2);
    assert_eq!(sim.money().balance(l::AccountId(1)), Some(Money::new(110)));
    assert_eq!(sim.money().balance(l::AccountId(2)), Some(Money::new(10)));
    assert!(sim.money().journal().last().unwrap().contract);
    assert!(!sim.goods().journal().last().unwrap().contract);
    sim.audit().unwrap();
}

#[test]
fn conflicts_reject_duplicate_child_or_colliding_contract_output() {
    let mut sim = bootstrap(0);
    let mut duplicate = transfer(21, 1, 2, 10);
    duplicate.id.0 = 22;
    reject(
        &mut sim,
        envelope(vec![transfer(21, 1, 2, 5), duplicate]),
        ExecuteError::Simulation(Error::Duplicate),
    );
    let mut bootstrap_id = transfer(1, 1, 2, 5);
    bootstrap_id.id.0 = 23;
    reject(
        &mut sim,
        envelope(vec![open(20, 1), bootstrap_id]),
        ExecuteError::Simulation(Error::Duplicate),
    );
    reject(
        &mut sim,
        envelope(vec![open(20, 1), open(21, 1)]),
        ExecuteError::Simulation(Error::IndependentConflict),
    );
    let with_child = envelope(vec![
        transfer(21, 1, 2, 5),
        open(22, 1),
        operation(
            23,
            Action::Queue(darkworld_kernel_probe::timeline::Edit::Schedule(event(
                2, 2,
            ))),
        ),
    ]);
    sim.execute_composite(sim.basis(), mode(&sim), with_child)
        .unwrap();
    let mut reuse = mixed(1);
    reuse.id.transaction = tx(21);
    reject(&mut sim, reuse, ExecuteError::Simulation(Error::Duplicate));
    let mut reused = envelope(vec![transfer(21, 1, 2, 5), open(24, 2)]);
    reused.id.transaction = tx(101);
    reject(&mut sim, reused, ExecuteError::Simulation(Error::Duplicate));
}

#[test]
fn stale_and_foreign_prepared_bundle_do_not_mutate() {
    let mut first = bootstrap(0);
    let mut other = bootstrap(0);
    let before = save::encode(&other).unwrap();
    let foreign = first
        .prepare_composite(first.basis(), mode(&first), mixed(2))
        .unwrap();
    assert_eq!(other.commit(foreign), Err(Error::ForeignBasis));
    assert_eq!(save::encode(&other).unwrap(), before);
    let stale = first
        .prepare_composite(first.basis(), mode(&first), mixed(2))
        .unwrap();
    first
        .execute(
            first.basis(),
            mode(&first),
            Plan::new(tx(900), entity(2), "complete event"),
        )
        .unwrap();
    let after_event = save::encode(&first).unwrap();
    assert_eq!(first.commit(stale), Err(Error::StaleBasis));
    assert_eq!(save::encode(&first).unwrap(), after_event);
}

#[test]
fn local_dependency_and_mixing_paired_with_unpaired_require_later_staging() {
    let mut sim = bootstrap(0);
    let mut plan = mixed(2);
    let parent = plan.operations[3].id;
    plan.operations[5].dependencies.push(parent);
    reject(
        &mut sim,
        plan,
        ExecuteError::Plan(PlanError::UnsupportedLegacy),
    );
    let mut paired = transfer(21, 1, 2, 5);
    let Action::Economy(Economy::Direct { goods: slot, .. }) = &mut paired.action else {
        unreachable!()
    };
    let Action::Economy(Economy::Direct {
        goods: delivery, ..
    }) = delivery(21, 2, 1).action
    else {
        unreachable!()
    };
    *slot = delivery;
    reject(
        &mut sim,
        envelope(vec![paired.clone(), transfer(23, 1, 2, 1), open(22, 1)]),
        ExecuteError::Simulation(Error::IndependentConflict),
    );
    sim.execute_composite(sim.basis(), mode(&sim), envelope(vec![paired, open(22, 1)]))
        .unwrap();
    assert!(sim.money().journal().last().unwrap().joint);
    assert!(sim.goods().journal().last().unwrap().joint);
    let bytes = save::encode(&sim).unwrap();
    assert_eq!(
        save::encode(&save::decode(&bytes, None).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn collateral_read_conflicts_with_opening_owner_write() {
    let mut sim = bootstrap(0);
    let bases = [
        open(24, 1),
        pay(
            25,
            vec![l::Leg::Hold {
                account: l::AccountId(1),
                id: ReservationId(1),
                amount: Money::new(10),
            }],
        ),
    ];
    for (serial, operation) in [(24, bases[0].clone()), (25, bases[1].clone())] {
        let Action::Economy(economy) = operation.action else {
            unreachable!()
        };
        let mut plan = Plan::new(tx(serial), entity(2), "opening collateral");
        plan.economy = economy;
        sim.execute(sim.basis(), Mode::Idle { at: time(0) }, plan)
            .unwrap();
    }
    let attach = || {
        contract(
            30,
            c::Action::Attach {
                obligation: c::ObligationId(1),
                key: c::Security::MoneyHold(ReservationId(1)),
            },
        )
    };
    let release = pay(
        31,
        vec![l::Leg::Release {
            id: ReservationId(1),
            amount: Money::new(10),
        }],
    );
    reject(
        &mut sim,
        envelope(vec![attach(), release]),
        ExecuteError::Simulation(Error::IndependentConflict),
    );
    let accepted = envelope(vec![attach(), delivery(31, 2, 1)]);
    sim.execute_composite(sim.basis(), mode(&sim), accepted)
        .unwrap();
    assert_eq!(
        sim.contracts()
            .obligation(c::ObligationId(1))
            .unwrap()
            .security
            .unwrap()
            .observed,
        10
    );
    let bytes = save::encode(&sim).unwrap();
    assert_eq!(
        save::encode(&save::decode(&bytes, None).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn snapshot_version_cannot_hide_or_invent_composite_history() {
    fn relabel(bytes: &mut [u8], version: u16) {
        bytes[8..10].copy_from_slice(&version.to_le_bytes());
        let schema = 0x44574532534e0000u64 | u64::from(version);
        bytes[12..20].copy_from_slice(&schema.to_le_bytes());
        let digest = bytes[..36]
            .iter()
            .chain(&bytes[44..])
            .fold(0xcbf29ce484222325u64, |hash, &byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        bytes[36..44].copy_from_slice(&digest.to_le_bytes());
    }
    let mut sim = bootstrap(0);
    let mut v1 = save::encode(&sim).unwrap();
    relabel(&mut v1, 2);
    assert!(matches!(
        save::decode(&v1, None),
        Err(save::Error::NonCanonical)
    ));
    sim.execute_composite(sim.basis(), mode(&sim), mixed(2))
        .unwrap();
    let mut v2 = save::encode(&sim).unwrap();
    relabel(&mut v2, 1);
    assert!(matches!(
        save::decode(&v2, None),
        Err(save::Error::NonCanonical)
    ));
}
