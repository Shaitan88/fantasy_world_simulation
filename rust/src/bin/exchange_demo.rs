//! Native candidate for the paired transaction demonstration; not yet compiled.
use darkworld_kernel_probe::entity::{EntityId, WorldKey};
use darkworld_kernel_probe::holds::{HoldError, ReservationId};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{exchange as x, ledger as l, materials as m};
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
fn mt(n: u64, legs: Vec<l::Leg>) -> l::Authorized {
    l::Authorized {
        tx: l::Transaction {
            id: id(n),
            reason: l::Reason::Other,
            memo: format!("money {n}"),
            actor: e(1),
            legs,
        },
        approvers: [e(1)].into_iter().collect(),
    }
}
fn gt(n: u64, operations: Vec<m::Operation>) -> m::Transaction {
    m::Transaction {
        id: id(n),
        memo: format!("goods {n}"),
        actor: e(1),
        operations,
        approvers: [e(2)].into_iter().collect(),
    }
}
fn pay(l: &mut l::Ledger, n: u64, legs: Vec<l::Leg>) -> Result<u64, l::LedgerError> {
    l.execute(l.basis(), Instant::new(n), &[mt(n, legs)])
}
fn move_goods(s: &mut m::Store, n: u64, ops: Vec<m::Operation>) -> Result<u64, m::Error> {
    s.execute(s.basis(), Instant::new(n), &[gt(n, ops)])
}
fn stage(l: &l::Ledger, s: &m::Store, t: &x::Trade) -> Result<x::Prepared, x::Error> {
    let (a, b) = t.intents()?;
    x::prepare(
        l,
        s,
        l.basis(),
        s.basis(),
        Instant::new(t.id.serial),
        &[a],
        &[b],
    )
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
    for n in 1..=2 {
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
        key: "grain".into(),
        unit: m::Unit::Mass,
        quantum: "kg".into(),
        mass_g: 1000,
        volume_ml: 1500,
    })
    .unwrap();
    s.register_source(m::Source {
        id: m::SourceId(1),
        resource: m::ResourceId(1),
        place: e(10),
        controller: e(2),
        initial: 100,
        quality: 9000,
    })
    .unwrap();
    for (n, owner, mass, volume) in [
        (1, 2, 100000, 150000),
        (2, 1, 100000, 150000),
        (3, 1, 1000, 1500),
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
    pay(
        &mut l,
        1,
        vec![l::Leg::Issue {
            to: a(1),
            amount: cash(100),
        }],
    )
    .unwrap();
    move_goods(
        &mut s,
        1,
        vec![m::Operation::Extract {
            source: m::SourceId(1),
            to: c(1),
            new_lot: lot(1),
            units: 20,
        }],
    )
    .unwrap();
    let h = ReservationId(1);
    let p = x::prepare(
        &l,
        &s,
        l.basis(),
        s.basis(),
        Instant::new(2),
        &[mt(
            2,
            vec![l::Leg::Hold {
                account: a(1),
                id: h,
                amount: cash(60),
            }],
        )],
        &[gt(
            2,
            vec![m::Operation::Hold {
                lot: lot(1),
                id: h,
                units: 12,
            }],
        )],
    )
    .unwrap();
    x::commit(&mut l, &mut s, p).unwrap();
    assert_eq!(
        (l.available(a(1)), s.available(lot(1))),
        (Some(cash(40)), Some(8))
    );
    let before = (l.basis(), s.basis());
    assert_eq!(
        pay(
            &mut l,
            3,
            vec![l::Leg::Transfer {
                from: a(1),
                to: a(2),
                amount: cash(41)
            }]
        ),
        Err(l::LedgerError::Reservation(
            HoldError::InsufficientAvailable
        ))
    );
    assert_eq!(
        move_goods(
            &mut s,
            3,
            vec![m::Operation::Consume {
                from: lot(1),
                units: 9,
                reason: m::Loss::Consumed
            }]
        ),
        Err(m::Error::Reservation(HoldError::InsufficientAvailable))
    );
    assert_eq!(
        pay(
            &mut l,
            3,
            vec![l::Leg::Claim {
                id: h,
                amount: cash(1)
            }]
        ),
        Err(l::LedgerError::Reservation(HoldError::UnmatchedClaim))
    );
    let mut t = x::Trade {
        id: id(3),
        actor: e(1),
        memo: "six kg grain".into(),
        buyer: a(1),
        seller: a(2),
        lot: lot(1),
        destination: c(2),
        new_lot: lot(2),
        units: 6,
        unit_price: cash(5),
        money_hold: Some(h),
        goods_hold: Some(h),
        approvers: [e(1), e(2)].into_iter().collect(),
    };
    assert!(matches!(
        stage(
            &l,
            &s,
            &x::Trade {
                destination: c(3),
                ..t.clone()
            }
        ),
        Err(x::Error::Material(m::Error::Capacity))
    ));
    assert!(matches!(
        stage(
            &l,
            &s,
            &x::Trade {
                unit_price: cash(20),
                money_hold: None,
                ..t.clone()
            }
        ),
        Err(x::Error::Money(l::LedgerError::InsufficientFunds))
    ));
    assert_eq!(before, (l.basis(), s.basis()));
    let p = stage(&l, &s, &t).unwrap();
    move_goods(&mut s, 3, vec![m::Operation::Release { id: h, units: 1 }]).unwrap();
    let before = (l.basis(), s.basis());
    assert_eq!(
        x::commit(&mut l, &mut s, p),
        Err(x::Error::Material(m::Error::StaleBasis))
    );
    assert_eq!(before, (l.basis(), s.basis()));
    t.id = id(4);
    let p = stage(&l, &s, &t).unwrap();
    let receipt = x::commit(&mut l, &mut s, p).unwrap();
    assert_eq!(
        (l.balance(a(1)), l.balance(a(2)), l.available(a(1))),
        (Some(cash(70)), Some(cash(30)), Some(cash(40)))
    );
    assert_eq!(
        (
            s.lot(lot(1)).unwrap().units,
            s.lot(lot(2)).unwrap().units,
            s.available(lot(1))
        ),
        (14, 6, Some(9))
    );
    pay(
        &mut l,
        5,
        vec![l::Leg::Release {
            id: h,
            amount: cash(30),
        }],
    )
    .unwrap();
    move_goods(&mut s, 5, vec![m::Operation::Release { id: h, units: 5 }]).unwrap();
    l.audit().unwrap();
    s.audit().unwrap();
    x::audit_links(&l, &s).unwrap();
    println!("{receipt:?}");
    println!(
        "Available: buyer cash {}, seller grain {} kg; supply {}, audits OK",
        l.available(a(1)).unwrap().raw(),
        s.available(lot(1)).unwrap(),
        l.supply(l::CurrencyId(1)).unwrap()
    );
}
