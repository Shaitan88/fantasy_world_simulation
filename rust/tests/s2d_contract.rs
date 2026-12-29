#[path = "support/s2b.rs"]
mod data;
#[path = "support/watch.rs"]
mod links;
#[path = "support/s2d.rs"]
mod scenario;

use darkworld_kernel_probe::composite::{Action, CompositePlan, ExecuteError, OpId};
use darkworld_kernel_probe::property::{Action as TitleAction, PropertyError};
use darkworld_kernel_probe::simulation::{Economy, Error, Mode, Plan, Simulation, Watch};
use darkworld_kernel_probe::timeline::QueueError;
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, mix, save};
use data::{entity, event, mode, time, tx};
use scenario::{collateral, deal, opening, workshop};

fn reject(sim: &mut Simulation, plan: CompositePlan, expected: Error) {
    let before = save::encode(sim).unwrap();
    let basis = sim.basis();
    let tickets = sim.agenda().pending_count();
    assert_eq!(
        sim.execute_composite(basis, mode(sim), plan),
        Err(ExecuteError::Simulation(expected))
    );
    assert_eq!(sim.basis(), basis);
    assert_eq!(sim.agenda().pending_count(), tickets);
    assert_eq!(save::encode(sim).unwrap(), before);
}

#[test]
fn secured_deal_keeps_money_mass_and_distinct_property_rights() {
    let mut sim = opening();
    let before = sim.revisions();
    let plan = deal(3);
    let accepted = sim
        .execute_composite(sim.basis(), mode(&sim), plan)
        .unwrap();
    assert_eq!(accepted.after.money, before.money + 1);
    assert_eq!(accepted.after.goods, before.goods + 1);
    assert_eq!(accepted.after.contracts, before.contracts + 2);
    assert_eq!(accepted.after.world, before.world + 1);
    assert_eq!(accepted.after.agenda, before.agenda + 1);
    assert_eq!(accepted.created, [(1, entity(6))]);
    assert_eq!(sim.journal().len(), 3); // opening setup plus one deal

    let balances = [1, 2].map(|id| sim.money().balance(l::AccountId(id)).unwrap().raw());
    assert_eq!(balances, [110, 10]);
    assert_eq!(balances.into_iter().sum::<u64>(), 120);
    assert_eq!(sim.money().supply(l::CurrencyId(1)), Some(120));
    let units = [1, 2, 3].map(|id| sim.goods().lot(m::LotId(id)).unwrap().units);
    assert_eq!(units, [17, 1, 2]);
    assert_eq!(
        u128::from(units.into_iter().sum::<u64>()) * 1_000 + sim.goods().lost_mass(),
        20_000
    );
    assert_eq!(sim.goods().load(m::ContainerId(2)).unwrap().mass_g, 3_000);
    let mill = sim.goods().asset(collateral()).unwrap().title;
    assert_eq!(
        (mill.owner, mill.holder, mill.lien),
        (entity(2), entity(2), Some(entity(3)))
    );
    let acquired = sim.goods().asset(workshop()).unwrap().title;
    assert_eq!(
        (acquired.owner, acquired.holder, acquired.lien),
        (entity(2), entity(3), None)
    );
    let obligation = c::ObligationId(1);
    let pledge = c::Security::Lien(collateral());
    let row = sim.contracts().obligation(obligation).unwrap();
    assert_eq!(row.remaining(), 12);
    assert_eq!(
        row.security,
        Some(c::Pledge {
            key: pledge,
            observed: 1
        })
    );
    assert_eq!(sim.contracts().pledged_to(pledge), Some(obligation));
    let key = event(3, 0).key;
    assert_eq!(
        sim.watch(key),
        Some(Watch::Deadline {
            obligation,
            due: time(20)
        })
    );
    assert_eq!(sim.agenda().get(key).unwrap().spec.at, time(21));
    sim.audit().unwrap();

    let bytes = save::encode(&sim).unwrap();
    assert_eq!(&bytes[8..10], &4u16.to_le_bytes());
    let mut restored = save::decode(&bytes, Some(sim.key())).unwrap();
    assert_eq!(save::encode(&restored).unwrap(), bytes);
    for state in [&mut sim, &mut restored] {
        state
            .execute(
                state.basis(),
                mode(state),
                Plan::new(tx(101), entity(2), "next cycle"),
            )
            .unwrap();
        let receipt = state
            .execute(
                state.basis(),
                mode(state),
                Plan::new(tx(102), entity(2), "observe deadline"),
            )
            .unwrap();
        assert!(receipt.automatic_action);
        assert_eq!(
            state.contracts().obligation(obligation).unwrap().late_count,
            1
        );
        assert_eq!(state.contracts().pledged_to(pledge), Some(obligation));
        assert_eq!(state.watch(key), None);
        state.audit().unwrap();
    }
    assert_eq!(
        save::encode(&sim).unwrap(),
        save::encode(&restored).unwrap()
    );
}

#[test]
fn last_agenda_step_rejects_after_valid_deltas_and_all_ids_remain_available() {
    let mut sim = opening();
    let mut insolvent = deal(1);
    let loan = insolvent
        .operations
        .iter_mut()
        .find(|op| op.id == OpId(10))
        .unwrap();
    let Action::SecuredLoan(bundle) = &mut loan.action else {
        unreachable!()
    };
    let c::Action::OpenLoan {
        principal, promise, ..
    } = &mut bundle.loan.action
    else {
        unreachable!()
    };
    *principal = 21;
    promise.amount = 22;
    // Both defects are present. Owner preparation reports the opening-funds failure
    // before the final Agenda check that would reject the watch key.
    reject(
        &mut sim,
        insolvent,
        Error::Contract(c::Error::Money(l::LedgerError::InsufficientFunds)),
    );
    // Event 1 is the event being completed. The only difference is the new watch key.
    reject(&mut sim, deal(1), Error::Queue(QueueError::CurrentEvent));
    let mut clean = opening();
    let retry = sim
        .execute_composite(sim.basis(), mode(&sim), deal(3))
        .unwrap();
    let expected = clean
        .execute_composite(clean.basis(), mode(&clean), deal(3))
        .unwrap();
    assert_eq!(retry, expected);
    assert_eq!(save::encode(&sim).unwrap(), save::encode(&clean).unwrap());
    assert_eq!(
        sim.execute_composite(sim.basis(), mode(&sim), deal(3)),
        Err(ExecuteError::Simulation(Error::Duplicate))
    );
}

#[test]
fn deterministic_in_permuted_inputs_including_reversed_dependency_ids() {
    let mut control = opening();
    let clean = control
        .execute_composite(control.basis(), mode(&control), deal(3))
        .unwrap();
    let bytes = save::encode(&control).unwrap();
    for seed in [1u64, 42, 2026, u64::MAX] {
        let mut sim = opening();
        let mut shuffled = deal(3);
        shuffled
            .operations
            .sort_by_key(|op| (mix(seed ^ u64::from(op.id.0)), op.id));
        let got = sim
            .execute_composite(sim.basis(), mode(&sim), shuffled)
            .unwrap();
        assert_eq!(got, clean, "seed={seed}");
        assert_eq!(save::encode(&sim).unwrap(), bytes, "seed={seed}");
    }
}

#[test]
fn lien_needs_exact_staged_asset_and_borrower_title() {
    let mut sim = opening();
    let mut wrong_producer = deal(3);
    let op = wrong_producer
        .operations
        .iter_mut()
        .find(|op| op.id == OpId(10))
        .unwrap();
    let Action::SecuredLoan(bundle) = &mut op.action else {
        unreachable!()
    };
    bundle.lien = OpId(25);
    op.dependencies = vec![OpId(25)];
    reject(&mut sim, wrong_producer, Error::IndependentConflict);

    // Another real owner can consent to placing the lien, but it does not prove
    // this borrower's pledge under the current contract rules.
    let mut transfer = data::goods(
        24,
        vec![m::Operation::Property(TitleAction::Transfer {
            asset: collateral(),
            to: entity(4),
        })],
    );
    let Action::Economy(Economy::Direct {
        goods: Some(transfer),
        ..
    }) = &mut transfer.action
    else {
        unreachable!()
    };
    transfer.approvers.insert(entity(4));
    let mut old = Plan::new(tx(24), entity(2), "transfer to third party");
    old.economy = Economy::Direct {
        money: None,
        goods: Some(transfer.clone()),
    };
    sim.execute(sim.basis(), Mode::Idle { at: time(0) }, old)
        .unwrap();
    let mut wrong_owner = deal(3);
    let lien = wrong_owner
        .operations
        .iter_mut()
        .find(|op| op.id == OpId(40))
        .unwrap();
    let Action::Economy(Economy::Direct {
        goods: Some(lien), ..
    }) = &mut lien.action
    else {
        unreachable!()
    };
    lien.approvers.insert(entity(4));
    reject(
        &mut sim,
        wrong_owner,
        Error::Contract(c::Error::SecurityMismatch),
    );
}

#[test]
fn conflicting_title_and_duplicate_pledge_identity_fail_atomically() {
    let mut sim = opening();
    let mut duplicate = deal(3);
    let loan = duplicate
        .operations
        .iter_mut()
        .find(|op| op.id == OpId(10))
        .unwrap();
    let Action::SecuredLoan(bundle) = &mut loan.action else {
        unreachable!()
    };
    bundle.pledge_id = tx(14);
    reject(&mut sim, duplicate, Error::Duplicate);
    let mut conflict = deal(3);
    let title = conflict
        .operations
        .iter_mut()
        .find(|op| op.id == OpId(25))
        .unwrap();
    *title = data::goods(
        25,
        vec![m::Operation::Property(TitleAction::Transfer {
            asset: collateral(),
            to: entity(3),
        })],
    );
    reject(
        &mut sim,
        conflict,
        Error::Goods(m::Error::Property(PropertyError::Conflict)),
    );
}

#[test]
fn persisted_lien_effect_must_match_its_material_operation() {
    let mut sim = opening();
    sim.execute_composite(sim.basis(), mode(&sim), deal(3))
        .unwrap();
    let mut bytes = save::encode(&sim).unwrap();
    let marker = [
        40u32.to_le_bytes().as_slice(),
        &[2], // registered asset
        &4u64.to_le_bytes(),
        &200u64.to_le_bytes(),
        &11u64.to_le_bytes(), // attachment TxId
    ]
    .concat();
    let offsets: Vec<_> = bytes
        .windows(marker.len())
        .enumerate()
        .filter_map(|(i, part)| (part == marker).then_some(i))
        .collect();
    assert_eq!(offsets.len(), 1);
    let at = offsets[0];
    bytes[at..at + 4].copy_from_slice(&25u32.to_le_bytes()); // title action rather than lien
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
