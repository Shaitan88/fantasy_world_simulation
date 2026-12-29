#[path = "support/s2b.rs"]
mod data;
#[path = "support/s2c.rs"]
mod links;

use darkworld_kernel_probe::composite::{
    Action, CompositePlan, ExecuteError, Local, OpId, PlanError, Reference, WatchAt,
};
use darkworld_kernel_probe::simulation::{Economy, Error, Plan, Simulation, Watch, WatchLink};
use darkworld_kernel_probe::timeline::{EventKind, QueueError};
use darkworld_kernel_probe::{contracts as c, ledger as l, save};
use data::*;

fn reject(sim: &mut Simulation, plan: CompositePlan, expected: ExecuteError) {
    let before = save::encode(sim).unwrap();
    let basis = sim.basis();
    assert_eq!(sim.execute_composite(basis, mode(sim), plan), Err(expected));
    assert_eq!(sim.basis(), basis);
    assert_eq!(save::encode(sim).unwrap(), before);
}

fn single(action: c::Action, when: WatchAt) -> CompositePlan {
    let mut plan = envelope(vec![contract(100, action)]);
    plan.operations
        .insert(0, links::watch(plan.id, 3, 100, 1, 3, when));
    plan
}

#[test]
fn same_plan_deadline_observes_the_local_obligation_after_restore() {
    let (plan, key) = links::mixed_with_deadline(2);
    let mut reversed = plan.clone();
    reversed.operations.reverse();
    let mut sim = bootstrap(0);
    let mut shuffled = bootstrap(0);
    let before = save::encode(&sim).unwrap();
    let staged = sim
        .prepare_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    assert_eq!(save::encode(&sim).unwrap(), before);
    let receipt = sim.commit(staged).unwrap();
    let permuted = shuffled
        .execute_composite(shuffled.basis(), mode(&shuffled), reversed)
        .unwrap();
    assert_eq!(receipt, permuted);
    assert_eq!(sim.journal().len(), 1);
    let obligation = c::ObligationId(2);
    assert_eq!(
        sim.watch(key),
        Some(Watch::Deadline {
            obligation,
            due: time(20)
        })
    );
    let spec = sim.agenda().get(key).unwrap().spec;
    assert_eq!(
        (spec.at, spec.kind),
        (time(21), EventKind::ContractDeadline)
    );
    assert_eq!(
        sim.journal()[0].watch_links,
        [WatchLink {
            producer: OpId(12),
            watcher: OpId(3),
            slot: 1,
            key,
        }]
    );

    let bytes = save::encode(&sim).unwrap();
    assert_eq!(&bytes[8..10], &3u16.to_le_bytes());
    assert_eq!(save::encode(&shuffled).unwrap(), bytes);
    let mut restored = save::decode(&bytes, Some(sim.key())).unwrap();
    assert_eq!(save::encode(&restored).unwrap(), bytes);
    for state in [&mut sim, &mut restored] {
        let signal = state
            .execute(
                state.basis(),
                mode(state),
                Plan::new(tx(101), entity(2), "next cycle"),
            )
            .unwrap();
        assert!(!signal.automatic_action);
        let deadline = state
            .execute(
                state.basis(),
                mode(state),
                Plan::new(tx(102), entity(2), "observe deadline"),
            )
            .unwrap();
        assert!(deadline.automatic_action);
        assert_eq!(deadline.at, time(21));
        assert_eq!(state.watch(key), None);
        let book = state.contracts();
        assert_eq!(book.obligation(obligation).unwrap().late_count, 1);
        assert!(!book.obligation(c::ObligationId(1)).unwrap().late_recorded);
        state.audit().unwrap();
    }
    assert_eq!(
        save::encode(&sim).unwrap(),
        save::encode(&restored).unwrap()
    );
}

#[test]
fn loan_can_fund_principal_and_schedule_its_own_deadline() {
    let mut sim = bootstrap(0);
    let plan = single(
        c::Action::OpenLoan {
            agreement: agreement(1),
            promise: promise(1),
            from: l::AccountId(2),
            to: l::AccountId(1),
            principal: 10,
        },
        WatchAt::Deadline,
    );
    let old_revisions = sim.revisions();
    let receipt = sim
        .execute_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    assert_eq!(receipt.after.money, old_revisions.money + 1);
    assert_eq!(receipt.after.contracts, old_revisions.contracts + 1);
    assert_eq!(sim.money().balance(l::AccountId(1)).unwrap().raw(), 110);
    assert_eq!(sim.money().balance(l::AccountId(2)).unwrap().raw(), 10);
    assert_eq!(sim.agenda().get(event(3, 0).key).unwrap().spec.at, time(21));
    sim.audit().unwrap();
}

#[test]
fn promise_slots_follow_declaration_order_and_links_follow_watcher_ids() {
    let mut sim = bootstrap(0);
    let mut second = promise(1);
    second.due = time(25);
    let mut plan = single(
        c::Action::Open {
            agreement: agreement(1),
            promises: vec![promise(9), second],
        },
        WatchAt::Deadline,
    );
    plan.operations
        .push(links::watch(plan.id, 2, 100, 2, 4, WatchAt::Deadline));
    sim.execute_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    for (serial, obligation, due) in [(3, 9, 20), (4, 1, 25)] {
        let key = event(serial, 0).key;
        assert_eq!(
            sim.watch(key),
            Some(Watch::Deadline {
                obligation: c::ObligationId(obligation),
                due: time(due)
            })
        );
    }
    assert_eq!(
        sim.journal()[0]
            .watch_links
            .iter()
            .map(|link| link.watcher)
            .collect::<Vec<_>>(),
        [OpId(2), OpId(3)]
    );
    sim.audit().unwrap();
}

#[test]
fn failed_causal_schedule_or_authorization_preserves_opening_state() {
    let mut sim = bootstrap(0);
    let open = || c::Action::Open {
        agreement: agreement(1),
        promises: vec![promise(1)],
    };
    let mut overflow = promise(1);
    overflow.due = time(u64::MAX);
    reject(
        &mut sim,
        single(
            c::Action::Open {
                agreement: agreement(1),
                promises: vec![overflow],
            },
            WatchAt::Deadline,
        ),
        ExecuteError::Simulation(Error::Overflow),
    );
    reject(
        &mut sim,
        single(open(), WatchAt::Inspect(time(1))),
        ExecuteError::Simulation(Error::Queue(QueueError::CausalOrder)),
    );

    let mut no_approval = single(open(), WatchAt::Deadline);
    let Action::Economy(Economy::Contract(cmd)) = &mut no_approval.operations[1].action else {
        unreachable!()
    };
    cmd.approvers.remove(&entity(3));
    reject(
        &mut sim,
        no_approval,
        ExecuteError::Simulation(Error::Contract(c::Error::Unauthorized)),
    );
    let plan = single(open(), WatchAt::Deadline);
    sim.execute_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    assert_eq!(sim.journal().len(), 1);
}

#[test]
fn existing_reference_in_mixed_economy_cannot_bypass_the_local_edge() {
    let mut sim = bootstrap(0);
    let (mut plan, _) = links::mixed_with_deadline(2);
    let watch = plan.operations.last_mut().unwrap();
    watch.dependencies.clear();
    let Action::Watch { obligation, .. } = &mut watch.action else {
        unreachable!()
    };
    *obligation = Reference::Existing(c::ObligationId(2));
    reject(
        &mut sim,
        plan,
        ExecuteError::Simulation(Error::WatchMismatch),
    );
}

#[test]
fn local_watch_rejects_missing_edge_wrong_slot_and_foreign_plan() {
    let mut sim = bootstrap(0);
    let (plan, _) = links::mixed_with_deadline(2);
    let mut unordered = plan.clone();
    unordered
        .operations
        .last_mut()
        .unwrap()
        .dependencies
        .clear();
    reject(
        &mut sim,
        unordered,
        ExecuteError::Plan(PlanError::UnorderedLocal(OpId(3), OpId(12))),
    );

    let mut wrong_slot = plan.clone();
    let Action::Watch { obligation, .. } = &mut wrong_slot.operations.last_mut().unwrap().action
    else {
        unreachable!()
    };
    *obligation = Reference::Local(Local::new(plan.id, OpId(12), 0));
    reject(
        &mut sim,
        wrong_slot,
        ExecuteError::Plan(PlanError::OutputKind(OpId(12), 0)),
    );

    let mut foreign = plan;
    let mut other = foreign.id;
    other.transaction = tx(101);
    let Action::Watch { obligation, .. } = &mut foreign.operations.last_mut().unwrap().action
    else {
        unreachable!()
    };
    *obligation = Reference::Local(Local::new(other, OpId(12), 1));
    reject(
        &mut sim,
        foreign,
        ExecuteError::Plan(PlanError::ForeignLocal(OpId(3))),
    );
}

#[test]
fn changed_producer_is_rejected_even_with_recomputed_file_checksum() {
    let mut sim = bootstrap(0);
    let (plan, _) = links::mixed_with_deadline(2);
    sim.execute_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    let mut bytes = save::encode(&sim).unwrap();
    // The final entry has one fixed-width v3 link, followed by no other fields.
    let link = bytes.len() - 26;
    assert_eq!(&bytes[link..link + 4], &12u32.to_le_bytes());
    bytes[link..link + 4].copy_from_slice(&10u32.to_le_bytes());
    let digest = bytes[..36]
        .iter()
        .chain(&bytes[44..])
        .fold(0xcbf29ce484222325u64, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    bytes[36..44].copy_from_slice(&digest.to_le_bytes());
    assert!(matches!(
        save::decode(&bytes, None),
        Err(save::Error::State(Error::Invariant))
    ));
}

#[test]
fn linked_inspection_at_same_instant_needs_a_later_phase() {
    let mut sim = bootstrap(0);
    let mut plan = single(
        c::Action::Open {
            agreement: agreement(1),
            promises: vec![promise(1)],
        },
        WatchAt::Inspect(time(1)),
    );
    let Action::Watch { phase, .. } = &mut plan.operations[0].action else {
        unreachable!()
    };
    *phase = 2;
    sim.execute_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    let key = event(3, 0).key;
    let pending = sim.agenda().peek_due(time(1)).unwrap().unwrap().event();
    assert_eq!((pending.spec.key, pending.spec.phase), (key, 2));
    assert_eq!(
        sim.watch(key),
        Some(Watch::Inspect {
            obligation: c::ObligationId(1)
        })
    );
    let receipt = sim
        .execute(
            sim.basis(),
            mode(&sim),
            Plan::new(tx(101), entity(2), "inspect"),
        )
        .unwrap();
    assert!(!receipt.automatic_action);
    assert_eq!(sim.watch(key), None);
    sim.audit().unwrap();
}
