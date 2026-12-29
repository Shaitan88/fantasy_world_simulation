//! Native candidate. Demonstrates the same contracts as the Python reference.
use darkworld_kernel_probe::entity::{EntityId, WorldKey};
use darkworld_kernel_probe::holds::ReservationId;
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, property as p};
fn e(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}
fn t(n: u64) -> Instant {
    Instant::new(n)
}
fn id(n: u64) -> l::TxId {
    l::TxId {
        source: 1,
        serial: n,
    }
}
fn a(n: u64) -> l::AccountId {
    l::AccountId(n)
}
fn lot(n: u64) -> m::LotId {
    m::LotId(n)
}
fn container(n: u64) -> m::ContainerId {
    m::ContainerId(n)
}
fn o(n: u64) -> c::ObligationId {
    c::ObligationId(n)
}
fn command(n: u64, action: c::Action, people: &[u64]) -> c::Command {
    c::Command {
        id: id(n),
        actor: e(1),
        memo: format!("contract {n}"),
        approvers: people.iter().map(|&x| e(x)).collect(),
        action,
    }
}
fn stage(
    b: &c::Book,
    l: &l::Ledger,
    s: &m::Store,
    n: u64,
    at: u64,
    action: c::Action,
    people: &[u64],
) -> Result<c::Prepared, c::Error> {
    c::prepare(
        b,
        l,
        s,
        b.basis(),
        l.basis(),
        s.basis(),
        t(at),
        command(n, action, people),
    )
}
fn run(
    b: &mut c::Book,
    l: &mut l::Ledger,
    s: &mut m::Store,
    n: u64,
    at: u64,
    action: c::Action,
    people: &[u64],
) -> Result<u64, c::Error> {
    let p = stage(b, l, s, n, at, action, people)?;
    c::commit(b, l, s, p)
}
fn mt(l: &mut l::Ledger, n: u64, at: u64, legs: Vec<l::Leg>, people: &[u64]) {
    l.execute(
        l.basis(),
        t(at),
        &[l::Authorized {
            tx: l::Transaction {
                id: l::TxId {
                    source: 2,
                    serial: n,
                },
                reason: l::Reason::Other,
                memo: "money setup".into(),
                actor: e(1),
                legs,
            },
            approvers: people.iter().map(|&x| e(x)).collect(),
        }],
    )
    .unwrap();
}
fn gt(s: &mut m::Store, n: u64, at: u64, operations: Vec<m::Operation>, people: &[u64]) {
    s.execute(
        s.basis(),
        t(at),
        &[m::Transaction {
            id: l::TxId {
                source: 2,
                serial: n,
            },
            actor: e(1),
            memo: "physical event".into(),
            operations,
            approvers: people.iter().map(|&x| e(x)).collect(),
        }],
    )
    .unwrap();
}
fn main() {
    let w = WorldKey::new(1);
    let mut b = c::Book::new(w).unwrap();
    let mut l = l::Ledger::new(w).unwrap();
    let mut s = m::Store::new(w).unwrap();
    l.register_currency(l::Currency {
        id: l::CurrencyId(1),
        code: "silver".into(),
        decimals: 0,
        issuer: e(2),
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
        controller: e(1),
        initial: 20,
        quality: 9000,
    })
    .unwrap();
    for (n, owner, mass, volume) in [
        (1, 1, 100000, 100000),
        (2, 2, 100000, 100000),
        (3, 2, 1000, 1500),
    ] {
        s.register_container(m::Container {
            id: container(n),
            place: e(10),
            controller: e(owner),
            max_mass_g: mass,
            max_volume_ml: volume,
        })
        .unwrap();
    }
    mt(
        &mut l,
        1,
        1,
        vec![
            l::Leg::Issue {
                to: a(1),
                amount: Money::new(10),
            },
            l::Leg::Issue {
                to: a(2),
                amount: Money::new(100),
            },
        ],
        &[2],
    );
    gt(
        &mut s,
        1,
        1,
        vec![m::Operation::Extract {
            source: m::SourceId(1),
            to: container(1),
            new_lot: lot(1),
            units: 20,
        }],
        &[1],
    );
    let land = p::AssetId::Registered(e(40));
    let h = ReservationId(1);
    gt(
        &mut s,
        2,
        1,
        vec![m::Operation::Property(p::Action::Register {
            entity: e(40),
            kind: p::AssetKind::Land,
            label: "Ashfield".into(),
            owner: e(1),
            holder: e(1),
        })],
        &[1],
    );
    gt(
        &mut s,
        3,
        1,
        vec![m::Operation::Property(p::Action::PlaceLien {
            asset: land,
            creditor: e(2),
        })],
        &[1, 2],
    );
    let ag = |n, label: &str| c::Agreement {
        id: c::AgreementId(n),
        a: e(1),
        b: e(2),
        label: label.into(),
    };
    let promise = |n, terms, amount, due| c::Promise {
        id: o(n),
        debtor: e(1),
        creditor: e(2),
        terms,
        amount,
        due: t(due),
    };
    let currency = c::Terms::Money(l::CurrencyId(1));
    let loan = c::Action::OpenLoan {
        agreement: ag(1, "loan"),
        promise: promise(1, currency, 66, 8),
        from: a(2),
        to: a(1),
        principal: 60,
    };
    run(&mut b, &mut l, &mut s, 1, 2, loan.clone(), &[1, 2]).unwrap();
    assert_eq!(l.supply(l::CurrencyId(1)), Some(110));
    assert_eq!(
        run(&mut b, &mut l, &mut s, 2, 2, loan, &[1, 2]),
        Err(c::Error::Duplicate)
    );
    run(
        &mut b,
        &mut l,
        &mut s,
        2,
        2,
        c::Action::Open {
            agreement: ag(2, "delivery and service"),
            promises: vec![
                promise(
                    2,
                    c::Terms::Goods {
                        resource: m::ResourceId(1),
                        min_quality: 8000,
                    },
                    10,
                    10,
                ),
                promise(3, currency, 12, 12),
            ],
        },
        &[1, 2],
    )
    .unwrap();
    mt(
        &mut l,
        2,
        3,
        vec![l::Leg::Hold {
            account: a(1),
            id: h,
            amount: Money::new(30),
        }],
        &[1],
    );
    gt(
        &mut s,
        4,
        3,
        vec![m::Operation::Hold {
            lot: lot(1),
            id: h,
            units: 8,
        }],
        &[1],
    );
    let attach = |n, key| c::Action::Attach {
        obligation: o(n),
        key,
    };
    run(
        &mut b,
        &mut l,
        &mut s,
        3,
        4,
        attach(1, c::Security::MoneyHold(h)),
        &[1, 2],
    )
    .unwrap();
    assert_eq!(
        run(
            &mut b,
            &mut l,
            &mut s,
            4,
            4,
            attach(3, c::Security::MoneyHold(h)),
            &[1, 2]
        ),
        Err(c::Error::SecurityInUse)
    );
    run(
        &mut b,
        &mut l,
        &mut s,
        4,
        4,
        attach(2, c::Security::GoodsHold(h)),
        &[1, 2],
    )
    .unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        5,
        4,
        attach(3, c::Security::Lien(land)),
        &[1, 2],
    )
    .unwrap();
    let pay = |n, amount, hold| c::Action::Pay {
        obligation: o(n),
        from: a(1),
        to: a(2),
        amount,
        hold,
    };
    assert_eq!(
        run(&mut b, &mut l, &mut s, 6, 5, pay(3, 13, None), &[1]),
        Err(c::Error::Overpay)
    );
    run(&mut b, &mut l, &mut s, 6, 5, pay(1, 20, Some(h)), &[1]).unwrap();
    let delivery = |to, new_lot, hold| c::Action::Deliver {
        obligation: o(2),
        from: lot(1),
        to: container(to),
        new_lot: lot(new_lot),
        units: 5,
        hold,
    };
    assert!(matches!(
        stage(&b, &l, &s, 7, 6, delivery(3, 2, Some(h)), &[1, 2]),
        Err(c::Error::Goods(m::Error::Capacity))
    ));
    let q = stage(&b, &l, &s, 7, 7, delivery(2, 2, Some(h)), &[1, 2]).unwrap();
    gt(
        &mut s,
        5,
        7,
        vec![m::Operation::ForcedLoss {
            from: lot(1),
            units: 3,
            reason: m::Loss::Destroyed,
            broken: vec![m::BrokenHold { id: h, units: 3 }],
        }],
        &[1],
    );
    let before = (b.basis(), l.basis(), s.basis());
    assert_eq!(
        c::commit(&mut b, &mut l, &mut s, q),
        Err(c::Error::Goods(m::Error::StaleBasis))
    );
    assert_eq!((b.basis(), l.basis(), s.basis()), before);
    run(
        &mut b,
        &mut l,
        &mut s,
        7,
        7,
        c::Action::Inspect { obligation: o(2) },
        &[3],
    )
    .unwrap();
    assert_eq!(b.obligation(o(2)).unwrap().security_losses, 1);
    run(
        &mut b,
        &mut l,
        &mut s,
        8,
        8,
        delivery(2, 2, Some(h)),
        &[1, 2],
    )
    .unwrap();
    run(&mut b, &mut l, &mut s, 9, 9, pay(1, 10, Some(h)), &[1]).unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        10,
        10,
        c::Action::Reschedule {
            obligation: o(1),
            due: t(15),
        },
        &[1, 2],
    )
    .unwrap();
    gt(
        &mut s,
        6,
        11,
        vec![m::Operation::Property(p::Action::ReleaseLien {
            asset: land,
        })],
        &[2],
    );
    run(
        &mut b,
        &mut l,
        &mut s,
        11,
        11,
        c::Action::Inspect { obligation: o(3) },
        &[3],
    )
    .unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        12,
        12,
        delivery(2, 3, None),
        &[1, 2],
    )
    .unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        13,
        16,
        c::Action::SetUncollectible {
            obligation: o(1),
            value: true,
        },
        &[2],
    )
    .unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        14,
        16,
        c::Action::Waive {
            obligation: o(1),
            amount: 6,
        },
        &[2],
    )
    .unwrap();
    run(&mut b, &mut l, &mut s, 15, 17, pay(1, 30, None), &[1]).unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        16,
        17,
        c::Action::Detach { obligation: o(1) },
        &[2],
    )
    .unwrap();
    run(
        &mut b,
        &mut l,
        &mut s,
        17,
        17,
        c::Action::SetUncollectible {
            obligation: o(3),
            value: true,
        },
        &[2],
    )
    .unwrap();
    let row = b.obligation(o(1)).unwrap();
    assert_eq!(
        (row.paid, row.waived, row.remaining(), row.late_count),
        (60, 6, 0, 2)
    );
    assert_eq!(b.obligation(o(3)).unwrap().remaining(), 12);
    assert_eq!(
        (l.balance(a(1)), l.balance(a(2)), l.supply(l::CurrencyId(1))),
        (Some(Money::new(10)), Some(Money::new(100)), Some(110))
    );
    assert_eq!(
        (
            s.lot(lot(1)).unwrap().units,
            s.lot(lot(2)).unwrap().units + s.lot(lot(3)).unwrap().units,
            s.lost_mass()
        ),
        (7, 10, 3000)
    );
    b.audit().unwrap();
    l.audit().unwrap();
    s.audit().unwrap();
    c::audit_links(&b, &l, &s).unwrap();
    println!("Loan paid 60, waived 6; uncollectible claim 12; currency supply 110; 20kg reconciled; audits OK");
}
