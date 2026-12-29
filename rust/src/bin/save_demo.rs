//! Candidate cross-language fixture check. Native execution deferred by user.
use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::holds::ReservationId;
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::Disposition;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{
    contracts as c, ledger as l, materials as m, property as p, save, simulation as s,
};
const MID: &[u8] = include_bytes!("../../../fixtures/checkpoint_v1_mid.bin");
const FINAL: &[u8] = include_bytes!("../../../fixtures/checkpoint_v1_final.bin");
const ITEM: &[u8] = include_bytes!("../../../fixtures/checkpoint_v1_item.bin");
fn t(n: u64) -> Instant {
    Instant::new(n)
}
fn id(n: u64) -> l::TxId {
    l::TxId {
        source: 1,
        serial: n,
    }
}
fn e(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}
fn main() {
    let mut sim = save::decode(MID, Some(WorldKey::new(1))).unwrap();
    assert_eq!(save::encode(&sim).unwrap().as_slice(), MID);
    let other = save::decode(MID, Some(WorldKey::new(1))).unwrap();
    let old_handle = other.world().handle(e(5)).unwrap();
    assert!(sim.world().resolve(old_handle).is_none());
    let old_ticket = other.agenda().peek_due(t(100)).unwrap().unwrap();
    let mode = s::Mode::Event {
        ticket: old_ticket,
        disposition: Disposition::Stop,
    };
    assert!(sim
        .prepare(
            sim.basis(),
            mode,
            s::Plan::new(id(11), e(4), "foreign ticket")
        )
        .is_err());
    let ticket = sim.agenda().peek_due(t(100)).unwrap().unwrap();
    assert!(sim
        .prepare(
            other.basis(),
            s::Mode::Event {
                ticket,
                disposition: Disposition::Stop
            },
            s::Plan::new(id(11), e(4), "foreign basis")
        )
        .is_err());
    assert_eq!(sim.now(), t(4));
    assert_eq!(sim.agenda().pending_count(), 6);
    assert_eq!(sim.goods().reservation(ReservationId(1)).unwrap().units, 5);
    assert!(sim.world().record(e(7)).unwrap().retirement.is_some());
    let run = |sim: &mut s::Simulation, n, action: Option<c::Action>| {
        let mut plan = s::Plan::new(id(n), e(4), format!("world action {n}"));
        if let Some(action) = action {
            let approvers = if matches!(&action, c::Action::Deliver { .. }) {
                vec![e(5), e(6)]
            } else {
                vec![e(5)]
            };
            plan.economy = s::Economy::Contract(c::Command {
                id: id(n),
                actor: e(4),
                memo: format!("contract {n}"),
                approvers: approvers.into_iter().collect(),
                action,
            });
        }
        let ticket = sim.agenda().peek_due(t(100)).unwrap().unwrap();
        sim.execute(
            sim.basis(),
            s::Mode::Event {
                ticket,
                disposition: Disposition::Stop,
            },
            plan,
        )
        .unwrap()
    };
    assert!(run(&mut sim, 11, None).automatic_action);
    assert!(run(&mut sim, 13, None).automatic_action);
    run(
        &mut sim,
        6,
        Some(c::Action::Pay {
            obligation: c::ObligationId(1),
            from: l::AccountId(1),
            to: l::AccountId(2),
            amount: 20,
            hold: None,
        }),
    );
    run(&mut sim, 12, None);
    run(
        &mut sim,
        7,
        Some(c::Action::Deliver {
            obligation: c::ObligationId(2),
            from: m::LotId(1),
            to: m::ContainerId(2),
            new_lot: m::LotId(3),
            units: 5,
            hold: Some(ReservationId(1)),
        }),
    );
    run(
        &mut sim,
        8,
        Some(c::Action::Deliver {
            obligation: c::ObligationId(2),
            from: m::LotId(1),
            to: m::ContainerId(2),
            new_lot: m::LotId(4),
            units: 5,
            hold: None,
        }),
    );
    sim.execute(
        sim.basis(),
        s::Mode::Idle { at: t(20) },
        s::Plan::new(id(20), e(4), "world action 20"),
    )
    .unwrap();
    assert_eq!(sim.money().balance(l::AccountId(1)), Some(Money::new(25)));
    assert_eq!(sim.world().record(e(5)).unwrap().kind, Kind::Character);
    assert_eq!(save::encode(&sim).unwrap().as_slice(), FINAL);
    let mut item = save::decode(ITEM, Some(WorldKey::new(9))).unwrap();
    assert_eq!(save::encode(&item).unwrap().as_slice(), ITEM);
    assert_eq!(
        item.goods()
            .asset(p::AssetId::Item(p::ItemId(1)))
            .unwrap()
            .label,
        "Ashblade"
    );
    assert_eq!(item.money().reservation(ReservationId(1)).unwrap().units, 4);
    assert_eq!(item.world().origin(e(3)).unwrap().legacy_id, 42);
    let progress = item
        .run_due(t(10), 10, |_, event| {
            Ok((
                Disposition::Continue,
                s::Plan::new(id(event.occurrence + 1), e(3), "next event"),
            ))
        })
        .unwrap();
    assert_eq!(progress.processed, 2);
    item.audit().unwrap();
    let mut bad = MID.to_vec();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    assert!(save::decode(&bad, None).is_err());
    assert!(save::decode(&MID[..MID.len() - 1], None).is_err());
    println!("Candidate v1 fixtures loaded, continued and compared byte-for-byte; invalid data rejected.");
}
