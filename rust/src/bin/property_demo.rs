//! Native candidate for the unique item / legal title scenario, uncompiled.
use darkworld_kernel_probe::entity::{EntityId, WorldKey};
use darkworld_kernel_probe::holds::{HoldError, ReservationId};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{exchange as x, ledger as l, materials as m, property as p};
fn e(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}
fn id(serial: u64) -> l::TxId {
    l::TxId { source: 1, serial }
}
fn a(n: u64) -> l::AccountId {
    l::AccountId(n)
}
fn lot(n: u64) -> m::LotId {
    m::LotId(n)
}
fn c(n: u64) -> m::ContainerId {
    m::ContainerId(n)
}
fn cash(n: u64) -> Money {
    Money::new(n)
}
fn op(
    s: &mut m::Store,
    n: u64,
    operations: Vec<m::Operation>,
    approvers: &[u64],
) -> Result<u64, m::Error> {
    s.execute(
        s.basis(),
        Instant::new(n),
        &[m::Transaction {
            id: id(n),
            actor: e(1),
            memo: format!("property {n}"),
            operations,
            approvers: approvers.iter().map(|&n| e(n)).collect(),
        }],
    )
}
fn stage(l: &l::Ledger, s: &m::Store, t: &x::ItemSale) -> Result<x::Prepared, x::Error> {
    t.prepare(l, s, l.basis(), s.basis(), Instant::new(t.id.serial))
}
fn main() {
    let mut l = l::Ledger::new(WorldKey::new(1)).unwrap();
    let mut s = m::Store::new(WorldKey::new(1)).unwrap();
    l.register_currency(l::Currency {
        id: l::CurrencyId(1),
        code: "silver".into(),
        decimals: 0,
        issuer: e(1),
    })
    .unwrap();
    for n in 1..=3 {
        l.open_account(l::Account {
            id: a(n),
            currency: l::CurrencyId(1),
            owner: e(n),
            controller: e(n),
        })
        .unwrap();
    }
    s.register_resource(m::Resource {
        id: m::ResourceId(1),
        key: "blade".into(),
        unit: m::Unit::Count,
        quantum: "piece".into(),
        mass_g: 2000,
        volume_ml: 1200,
    })
    .unwrap();
    s.register_source(m::Source {
        id: m::SourceId(1),
        resource: m::ResourceId(1),
        place: e(10),
        controller: e(2),
        initial: 3,
        quality: 8500,
    })
    .unwrap();
    for (n, owner, mass, volume) in [
        (1, 2, 10000, 10000),
        (2, 1, 10000, 10000),
        (3, 3, 10000, 10000),
        (4, 1, 1000, 1000),
    ] {
        s.register_container(m::Container {
            id: c(n),
            place: e(10),
            controller: e(owner),
            max_mass_g: mass,
            max_volume_ml: volume,
        })
        .unwrap();
    }
    l.execute(
        l.basis(),
        Instant::new(1),
        &[l::Authorized {
            tx: l::Transaction {
                id: id(1),
                reason: l::Reason::Issue,
                memo: "opening money".into(),
                actor: e(1),
                legs: vec![l::Leg::Issue {
                    to: a(1),
                    amount: cash(100),
                }],
            },
            approvers: [e(1)].into_iter().collect(),
        }],
    )
    .unwrap();
    op(
        &mut s,
        1,
        vec![m::Operation::Extract {
            source: m::SourceId(1),
            to: c(1),
            new_lot: lot(1),
            units: 3,
        }],
        &[2],
    )
    .unwrap();
    let item = p::ItemId(1);
    let asset = p::AssetId::Item(item);
    let land = p::AssetId::Registered(e(40));
    let individualize = |new_lot| m::Operation::Individualize {
        from: lot(1),
        new_lot: lot(new_lot),
        item,
        label: "Twilight Blade".into(),
        owner: e(2),
        maker: Some(e(2)),
    };
    op(&mut s, 2, vec![individualize(2)], &[2]).unwrap();
    let before = s.basis();
    assert_eq!(
        op(
            &mut s,
            3,
            vec![m::Operation::Consume {
                from: lot(2),
                units: 1,
                reason: m::Loss::Consumed
            }],
            &[2]
        ),
        Err(m::Error::Property(p::PropertyError::PhysicalItem))
    );
    assert_eq!(
        op(
            &mut s,
            3,
            vec![m::Operation::Hold {
                lot: lot(2),
                id: ReservationId(1),
                units: 1
            }],
            &[2]
        ),
        Err(m::Error::Property(p::PropertyError::PhysicalItem))
    );
    assert_eq!(
        op(&mut s, 3, vec![individualize(3)], &[2]),
        Err(m::Error::Property(p::PropertyError::Duplicate))
    );
    assert_eq!(s.basis(), before);
    op(
        &mut s,
        3,
        vec![m::Operation::Property(p::Action::Register {
            entity: e(40),
            kind: p::AssetKind::Land,
            label: "Ashfield".into(),
            owner: e(2),
            holder: e(3),
        })],
        &[2, 3],
    )
    .unwrap();
    op(
        &mut s,
        4,
        vec![m::Operation::Property(p::Action::GrantUse {
            asset: land,
            user: e(1),
        })],
        &[1, 2],
    )
    .unwrap();
    op(
        &mut s,
        5,
        vec![m::Operation::Property(p::Action::GrantUse {
            asset,
            user: e(3),
        })],
        &[2, 3],
    )
    .unwrap();
    op(
        &mut s,
        6,
        vec![m::Operation::Property(p::Action::Wear {
            item,
            amount: 1200,
        })],
        &[3],
    )
    .unwrap();
    op(
        &mut s,
        7,
        vec![m::Operation::Property(p::Action::PlaceLien {
            asset,
            creditor: e(3),
        })],
        &[2, 3],
    )
    .unwrap();
    let mut t = x::ItemSale {
        id: id(8),
        actor: e(1),
        memo: "purchase named blade".into(),
        buyer: a(1),
        seller: a(2),
        item,
        delivery: Some((c(2), lot(3))),
        price: cash(45),
        money_hold: None,
        approvers: [e(1), e(2)].into_iter().collect(),
    };
    assert!(matches!(
        stage(&l, &s, &t),
        Err(x::Error::Material(m::Error::Property(
            p::PropertyError::Encumbered
        )))
    ));
    op(
        &mut s,
        8,
        vec![m::Operation::Property(p::Action::ReleaseLien { asset })],
        &[3],
    )
    .unwrap();
    t.id = id(9);
    assert!(matches!(
        stage(
            &l,
            &s,
            &x::ItemSale {
                seller: a(3),
                ..t.clone()
            }
        ),
        Err(x::Error::TitleMismatch)
    ));
    assert!(matches!(
        stage(
            &l,
            &s,
            &x::ItemSale {
                delivery: Some((c(4), lot(3))),
                ..t.clone()
            }
        ),
        Err(x::Error::Material(m::Error::Capacity))
    ));
    let prepared = stage(&l, &s, &t).unwrap();
    op(
        &mut s,
        9,
        vec![m::Operation::Property(p::Action::RevokeUse { asset })],
        &[2],
    )
    .unwrap();
    let before = (l.basis(), s.basis());
    assert_eq!(
        x::commit(&mut l, &mut s, prepared),
        Err(x::Error::Material(m::Error::StaleBasis))
    );
    assert_eq!((l.basis(), s.basis()), before);
    t.id = id(10);
    let prepared = stage(&l, &s, &t).unwrap();
    let receipt = x::commit(&mut l, &mut s, prepared).unwrap();
    let r = s.asset(asset).unwrap();
    assert_eq!(
        (r.title.owner, r.title.holder, r.item.unwrap().condition),
        (e(1), e(1), 8800)
    );
    assert_eq!(
        (l.balance(a(1)), l.balance(a(2))),
        (Some(cash(55)), Some(cash(45)))
    );
    op(
        &mut s,
        11,
        vec![m::Operation::Property(p::Action::GrantUse {
            asset,
            user: e(3),
        })],
        &[1, 3],
    )
    .unwrap();
    op(
        &mut s,
        12,
        vec![m::Operation::MoveItem {
            item,
            to: c(3),
            new_lot: lot(4),
            new_owner: None,
        }],
        &[1, 3],
    )
    .unwrap();
    op(
        &mut s,
        13,
        vec![m::Operation::Property(p::Action::PlaceLien {
            asset,
            creditor: e(2),
        })],
        &[1, 2],
    )
    .unwrap();
    op(
        &mut s,
        14,
        vec![m::Operation::Property(p::Action::Transfer {
            asset: land,
            to: e(3),
        })],
        &[2, 3],
    )
    .unwrap();
    op(
        &mut s,
        15,
        vec![m::Operation::DestroyItem {
            item,
            reason: m::Loss::Destroyed,
        }],
        &[3],
    )
    .unwrap();
    let r = s.asset(asset).unwrap();
    assert!(r.retired.is_some());
    assert_eq!(r.title.lien, Some(e(2)));
    assert!(s.lot(lot(4)).is_none());
    assert_eq!(
        op(&mut s, 16, vec![individualize(5)], &[2]),
        Err(m::Error::Property(p::PropertyError::Duplicate))
    );
    op(
        &mut s,
        16,
        vec![m::Operation::Hold {
            lot: lot(1),
            id: ReservationId(1),
            units: 2,
        }],
        &[2],
    )
    .unwrap();
    assert_eq!(
        op(
            &mut s,
            17,
            vec![m::Operation::ForcedLoss {
                from: lot(1),
                units: 1,
                reason: m::Loss::Destroyed,
                broken: vec![]
            }],
            &[2]
        ),
        Err(m::Error::Reservation(HoldError::InsufficientAvailable))
    );
    op(
        &mut s,
        17,
        vec![m::Operation::ForcedLoss {
            from: lot(1),
            units: 1,
            reason: m::Loss::Destroyed,
            broken: vec![m::BrokenHold {
                id: ReservationId(1),
                units: 1,
            }],
        }],
        &[2],
    )
    .unwrap();
    assert_eq!(
        (
            s.lost_mass(),
            s.lot(lot(1)).unwrap().units,
            s.reservation(ReservationId(1)).unwrap().units
        ),
        (4000, 1, 1)
    );
    l.audit().unwrap();
    s.audit().unwrap();
    x::audit_links(&l, &s).unwrap();
    println!(
        "{receipt:?}; stock 2000g, losses 4000g, currency supply {}, audits OK",
        l.supply(l::CurrencyId(1)).unwrap()
    );
}
