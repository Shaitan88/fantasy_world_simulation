//! Native acceptance of economic owner contracts, plus deterministic model-based tests.
//! No external dependencies. A failure reports the reproducible seed and operation.
use darkworld_kernel_probe::entity::Kind;
use darkworld_kernel_probe::entity::{EntityId, WorldKey};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::Disposition;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, Structural};
use darkworld_kernel_probe::{ledger as l, materials as m, mix, save, simulation as s};

fn e(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}
fn a(n: u64) -> l::AccountId {
    l::AccountId(n)
}
fn cash(n: u64) -> Money {
    Money::new(n)
}
fn t(n: u64) -> Instant {
    Instant::new(n)
}
fn id(n: u64) -> l::TxId {
    l::TxId {
        source: 91,
        serial: n,
    }
}
fn tx(n: u64, legs: Vec<l::Leg>, approvers: &[u64]) -> l::Authorized {
    l::Authorized {
        tx: l::Transaction {
            id: id(n),
            reason: l::Reason::Other,
            memo: format!("acceptance {n}"),
            actor: e(1),
            legs,
        },
        approvers: approvers.iter().map(|&n| e(n)).collect(),
    }
}
fn transfer(from: u64, to: u64, amount: u64) -> l::Leg {
    l::Leg::Transfer {
        from: a(from),
        to: a(to),
        amount: cash(amount),
    }
}
fn ledger(opening: &[u64]) -> l::Ledger {
    let mut l = l::Ledger::new(WorldKey::new(1)).unwrap();
    l.register_currency(l::Currency {
        id: l::CurrencyId(1),
        code: "silver".into(),
        decimals: 0,
        issuer: e(1),
    })
    .unwrap();
    for (i, _) in opening.iter().enumerate() {
        let n = i as u64 + 1;
        l.open_account(l::Account {
            id: a(n),
            currency: l::CurrencyId(1),
            owner: e(n),
            controller: e(n),
        })
        .unwrap();
    }
    let legs = opening
        .iter()
        .enumerate()
        .filter(|(_, x)| **x != 0)
        .map(|(i, n)| l::Leg::Issue {
            to: a(i as u64 + 1),
            amount: cash(*n),
        })
        .collect();
    l.execute(l.basis(), t(0), &[tx(1, legs, &[1])]).unwrap();
    l
}
fn balances(l: &l::Ledger, n: usize) -> Vec<u64> {
    (1..=n)
        .map(|i| l.balance(a(i as u64)).unwrap().raw())
        .collect()
}

#[test]
fn money_model_many_valid_and_invalid_operations() {
    for seed in [1u64, 42, 2026, u64::MAX] {
        let mut expected = vec![1000u64; 8];
        let mut ledger = ledger(&expected);
        let mut rng = seed;
        let mut accepted = 0;
        let mut rejected = 0;
        for i in 2u64..=1001 {
            rng = mix(rng);
            let from = (rng % 8) as usize;
            rng = mix(rng);
            let to = (from + 1 + (rng % 7) as usize) % 8;
            rng = mix(rng);
            let amount = 1 + rng % 1800;
            let basis = ledger.basis();
            let count = ledger.journal().len();
            let action = tx(
                i,
                vec![transfer(from as u64 + 1, to as u64 + 1, amount)],
                &[from as u64 + 1],
            );
            let result = ledger.execute(basis, t(i), &[action]);
            if expected[from] >= amount {
                assert!(result.is_ok(), "seed={seed} serial={i}: {result:?}");
                expected[from] -= amount;
                expected[to] += amount;
                accepted += 1;
                assert!(ledger.has_transaction(id(i)));
            } else {
                assert_eq!(
                    result,
                    Err(l::LedgerError::InsufficientFunds),
                    "seed={seed} serial={i}"
                );
                assert_eq!(ledger.basis(), basis);
                assert_eq!(ledger.journal().len(), count);
                assert!(!ledger.has_transaction(id(i)));
                rejected += 1;
            }
            assert_eq!(balances(&ledger, 8), expected, "seed={seed} serial={i}");
            assert_eq!(ledger.supply(l::CurrencyId(1)), Some(8000));
        }
        assert!(accepted > 0 && rejected > 0);
        ledger.audit().unwrap();
        println!("money model seed={seed}: accepted={accepted} rejected={rejected}, supply=8000");
    }
}

#[test]
fn ledger_overflow_gross_opening_and_authority_are_atomic() {
    let mut l = ledger(&[u64::MAX, 1, 0]);
    let before = l.basis();
    let journal = l.journal().to_vec();
    let initial = balances(&l, 3);
    let cases = [
        (
            tx(2, vec![transfer(2, 1, 1)], &[2]),
            l::LedgerError::Overflow,
        ),
        (
            tx(3, vec![transfer(1, 3, 10), transfer(3, 2, 1)], &[1, 3]),
            l::LedgerError::InsufficientFunds,
        ),
        (
            tx(4, vec![transfer(1, 2, 1)], &[2]),
            l::LedgerError::UnauthorizedDebit,
        ),
        (
            tx(5, vec![transfer(1, 2, 0)], &[1]),
            l::LedgerError::ZeroAmount,
        ),
    ];
    for (action, error) in cases {
        assert_eq!(l.execute(before, t(1), &[action]), Err(error));
        assert_eq!(l.basis(), before);
        assert_eq!(l.journal(), journal.as_slice());
        assert_eq!(balances(&l, 3), initial);
    }
    let a = tx(6, vec![transfer(1, 2, 2)], &[1]);
    let b = tx(7, vec![transfer(1, 3, 3)], &[1]);
    let p = l.prepare(before, t(1), &[a]).unwrap();
    let q = l.prepare(before, t(1), &[b]).unwrap();
    l.commit(p).unwrap();
    let new = l.basis();
    assert_eq!(l.commit(q), Err(l::LedgerError::StaleBasis));
    assert_eq!(l.basis(), new);
    assert_eq!(balances(&l, 3), vec![u64::MAX - 2, 3, 0]);
    assert_eq!(l.supply(l::CurrencyId(1)), Some(u64::MAX as u128 + 1));
    l.audit().unwrap();
}

#[test]
fn material_model_mass_capacity_and_rejected_lot_ids() {
    let mut s = m::Store::new(WorldKey::new(1)).unwrap();
    let resource = m::ResourceId(1);
    let source = m::SourceId(1);
    let container = m::ContainerId(1);
    s.register_resource(m::Resource {
        id: resource,
        key: "ore".into(),
        unit: m::Unit::Mass,
        quantum: "kg".into(),
        mass_g: 1000,
        volume_ml: 5,
    })
    .unwrap();
    s.register_source(m::Source {
        id: source,
        resource,
        place: e(10),
        controller: e(1),
        initial: 300,
        quality: 9000,
    })
    .unwrap();
    s.register_container(m::Container {
        id: container,
        place: e(10),
        controller: e(1),
        max_mass_g: 60_000,
        max_volume_ml: 300,
    })
    .unwrap();
    let mut reserve = 300u64;
    let mut stock = 0u64;
    let mut lost = 0u64;
    let mut lots = Vec::<(m::LotId, u64)>::new();
    let mut rng = 2026u64;
    for i in 1u64..=500 {
        rng = mix(rng);
        let units = 1 + rng % 20;
        let lot = m::LotId(i);
        let (op, valid, consume) = if rng % 2 == 0 || lots.is_empty() {
            (
                m::Operation::Extract {
                    source,
                    to: container,
                    new_lot: lot,
                    units,
                },
                reserve >= units && stock + units <= 60,
                None,
            )
        } else {
            let idx = (rng as usize) % lots.len();
            (
                m::Operation::Consume {
                    from: lots[idx].0,
                    units,
                    reason: m::Loss::Consumed,
                },
                lots[idx].1 >= units,
                Some(idx),
            )
        };
        let before = s.basis();
        let count = s.journal().len();
        let res = s.execute(
            before,
            t(i),
            &[m::Transaction {
                id: id(i),
                actor: e(1),
                memo: format!("material {i}"),
                operations: vec![op],
                approvers: [e(1)].into_iter().collect(),
            }],
        );
        assert_eq!(res.is_ok(), valid, "seed=2026 serial={i} result={res:?}");
        if valid {
            if let Some(idx) = consume {
                stock -= units;
                lost += units;
                lots[idx].1 -= units;
                if lots[idx].1 == 0 {
                    lots.swap_remove(idx);
                }
            } else {
                stock += units;
                reserve -= units;
                lots.push((lot, units));
            }
        } else {
            assert_eq!(s.basis(), before);
            assert_eq!(s.journal().len(), count);
            assert!(!s.has_transaction(id(i)));
        }
        assert_eq!(s.reserve(source), Some(reserve));
        assert_eq!(s.load(container).unwrap().mass_g, stock as u128 * 1000);
        assert_eq!(s.load(container).unwrap().volume_ml, stock as u128 * 5);
        assert_eq!(s.lost_mass(), lost as u128 * 1000);
        assert_eq!(reserve + stock + lost, 300);
        for &(lot, n) in &lots {
            assert_eq!(s.lot(lot).unwrap().units, n);
        }
    }
    s.audit().unwrap();
    println!("material model seed=2026: reserve={reserve} stock={stock} lost={lost}");
}

#[test]
fn coordinator_rejects_dead_actor_and_invalid_plan_without_any_state_change() {
    let bytes = include_bytes!("../../fixtures/checkpoint_v1_mid.bin");
    let mut sim = save::decode(bytes, Some(WorldKey::new(1))).unwrap();
    let before = save::encode(&sim).unwrap();
    let ticket = sim.agenda().peek_due(t(100)).unwrap().unwrap();
    let mode = s::Mode::Event {
        ticket,
        disposition: Disposition::Stop,
    };
    // First pending ticket is typed, so use a non-economic structural rejection
    // and a retired actor; both must leave every owner and queue unchanged.
    let dead = s::Plan::new(id(1), e(7), "retired actor");
    assert!(matches!(
        sim.execute(sim.basis(), mode, dead),
        Err(s::Error::Reference)
    ));
    assert_eq!(save::encode(&sim).unwrap(), before);
    let mut invalid = s::Plan::new(id(2), e(4), "invalid structural spawn");
    invalid.structural.push(Structural::Spawn {
        key: 0,
        kind: Kind::Character,
        name: "Invalid".into(),
        presence: Presence::Unknown,
    });
    assert!(sim.execute(sim.basis(), mode, invalid).is_err());
    assert_eq!(save::encode(&sim).unwrap(), before);
    let mut invalid = s::Plan::new(id(3), e(4), "invalid economy");
    invalid.economy = s::Economy::Direct {
        money: None,
        goods: None,
    };
    assert!(sim.execute(sim.basis(), mode, invalid).is_err());
    assert_eq!(save::encode(&sim).unwrap(), before);
    let p = sim
        .run_due(t(100), 0, |_, _| panic!("zero budget invoked handler"))
        .unwrap();
    assert_eq!(p.processed, 0);
    assert!(!p.no_due_work);
    assert_eq!(save::encode(&sim).unwrap(), before);
}

#[test]
fn direct_cross_owner_failed_goods_rolls_back_money_world_and_queue() {
    use darkworld_kernel_probe::{
        contracts as c,
        timeline::{Agenda, Edit, EventKey, EventKind, EventSpec},
        world::World,
    };
    let wk = WorldKey::new(1);
    let mut world = World::new(wk);
    let place = world
        .spawn(Kind::Province, "March", Presence::Anchor, t(0))
        .unwrap();
    let actor = world
        .spawn(Kind::Character, "Buyer", Presence::At(place), t(0))
        .unwrap();
    let seller = world
        .spawn(Kind::Character, "Seller", Presence::At(place), t(0))
        .unwrap();
    let mut money = l::Ledger::new(wk).unwrap();
    let currency = l::CurrencyId(1);
    money
        .register_currency(l::Currency {
            id: currency,
            code: "silver".into(),
            decimals: 0,
            issuer: actor,
        })
        .unwrap();
    for (n, who) in [(1, actor), (2, seller)] {
        money
            .open_account(l::Account {
                id: a(n),
                currency,
                owner: who,
                controller: who,
            })
            .unwrap();
    }
    money
        .execute(
            money.basis(),
            t(0),
            &[l::Authorized {
                tx: l::Transaction {
                    id: id(1),
                    reason: l::Reason::Issue,
                    memo: "opening".into(),
                    actor,
                    legs: vec![l::Leg::Issue {
                        to: a(1),
                        amount: cash(100),
                    }],
                },
                approvers: [actor].into_iter().collect(),
            }],
        )
        .unwrap();
    let mut goods = m::Store::new(wk).unwrap();
    let resource = m::ResourceId(1);
    goods
        .register_resource(m::Resource {
            id: resource,
            key: "grain".into(),
            unit: m::Unit::Mass,
            quantum: "kg".into(),
            mass_g: 1000,
            volume_ml: 1000,
        })
        .unwrap();
    goods
        .register_source(m::Source {
            id: m::SourceId(1),
            resource,
            place,
            controller: seller,
            initial: 10,
            quality: 9000,
        })
        .unwrap();
    for (n, who, limit) in [(1, seller, 10_000), (2, actor, 1_000)] {
        goods
            .register_container(m::Container {
                id: m::ContainerId(n),
                place,
                controller: who,
                max_mass_g: limit,
                max_volume_ml: limit,
            })
            .unwrap();
    }
    goods
        .execute(
            goods.basis(),
            t(0),
            &[m::Transaction {
                id: id(2),
                actor: seller,
                memo: "opening stock".into(),
                approvers: [seller].into_iter().collect(),
                operations: vec![m::Operation::Extract {
                    source: m::SourceId(1),
                    to: m::ContainerId(1),
                    new_lot: m::LotId(1),
                    units: 10,
                }],
            }],
        )
        .unwrap();
    let mut agenda = Agenda::new(100).unwrap();
    agenda
        .edit(&[Edit::Schedule(EventSpec {
            key: EventKey {
                source: 1,
                serial: 1,
            },
            at: t(1),
            phase: 0,
            kind: EventKind::EconomicCycle,
            subject: Some(actor),
            repeat: None,
        })])
        .unwrap();
    let mut sim =
        s::Simulation::new(world, agenda, money, goods, c::Book::new(wk).unwrap()).unwrap();
    let before = save::encode(&sim).unwrap();
    let make = |units| {
        let mut plan = s::Plan::new(id(3), actor, "purchase and recruit");
        plan.structural.push(Structural::Spawn {
            key: 1,
            kind: Kind::Character,
            name: "Courier".into(),
            presence: Presence::At(place),
        });
        let money = l::Authorized {
            tx: l::Transaction {
                id: id(3),
                reason: l::Reason::Trade,
                memo: "payment".into(),
                actor,
                legs: vec![transfer(1, 2, 10)],
            },
            approvers: [actor].into_iter().collect(),
        };
        let goods = m::Transaction {
            id: id(3),
            actor,
            memo: "delivery".into(),
            approvers: [actor, seller].into_iter().collect(),
            operations: vec![m::Operation::Move {
                from: m::LotId(1),
                to: m::ContainerId(2),
                new_lot: m::LotId(2),
                units,
            }],
        };
        plan.economy = s::Economy::Direct {
            money: Some(money),
            goods: Some(goods),
        };
        plan
    };
    let ticket = sim.agenda().peek_due(t(10)).unwrap().unwrap();
    let mode = s::Mode::Event {
        ticket,
        disposition: Disposition::Stop,
    };
    assert!(matches!(
        sim.execute(sim.basis(), mode, make(2)),
        Err(s::Error::Goods(m::Error::Capacity))
    ));
    assert_eq!(save::encode(&sim).unwrap(), before);
    assert!(matches!(
        sim.run_due(t(10), 1, |_, _| Err(s::Error::Invalid)),
        Err(s::Error::Invalid)
    ));
    assert_eq!(save::encode(&sim).unwrap(), before);
    let receipt = sim.execute(sim.basis(), mode, make(1)).unwrap();
    assert_eq!(receipt.created.len(), 1);
    assert_eq!(sim.money().balance(a(1)), Some(cash(90)));
    assert_eq!(sim.goods().lot(m::LotId(2)).unwrap().units, 1);
    assert_eq!(sim.agenda().pending_count(), 0);
    sim.audit().unwrap();
}

#[test]
fn money_hold_stateful_mixed_model() {
    use darkworld_kernel_probe::holds::ReservationId;
    for seed in [42u64, 2026] {
        let mut book = ledger(&[1000, 1000]);
        let mut balance = [1000u64, 1000];
        let mut held = 0u64;
        let mut active = ReservationId(0);
        let mut rng = seed;
        let mut accepted = 0;
        let mut rejected = 0;
        for i in 2..258u64 {
            rng = mix(rng);
            let op = rng % 5;
            rng = mix(rng);
            let amount = 1 + rng % 400;
            let (legs, valid) = match op {
                0 => (
                    vec![l::Leg::Hold {
                        account: a(1),
                        id: ReservationId(i),
                        amount: cash(amount),
                    }],
                    held == 0 && amount <= balance[0],
                ),
                1 => (
                    vec![l::Leg::Release {
                        id: active,
                        amount: cash(amount),
                    }],
                    amount <= held,
                ),
                2 => (
                    vec![
                        l::Leg::Claim {
                            id: active,
                            amount: cash(amount),
                        },
                        transfer(1, 2, amount),
                    ],
                    amount <= held,
                ),
                3 => (vec![transfer(1, 2, amount)], amount <= balance[0] - held),
                _ => (vec![transfer(2, 1, amount)], amount <= balance[1]),
            };
            // Only one active reservation in this independent model. Skip creating additional holds.
            if op == 0 && held > 0 {
                continue;
            }
            let before = book.basis();
            let journal = book.journal().len();
            let result = book.execute(before, t(i), &[tx(i, legs, &[1, 2])]);
            assert_eq!(
                result.is_ok(),
                valid,
                "seed={seed} i={i} op={op}: {result:?}"
            );
            if valid {
                accepted += 1;
                match op {
                    0 => {
                        held = amount;
                        active = ReservationId(i);
                    }
                    1 => held -= amount,
                    2 => {
                        held -= amount;
                        balance[0] -= amount;
                        balance[1] += amount;
                    }
                    3 => {
                        balance[0] -= amount;
                        balance[1] += amount;
                    }
                    _ => {
                        balance[1] -= amount;
                        balance[0] += amount;
                    }
                }
                assert!(book.has_transaction(id(i)));
            } else {
                rejected += 1;
                assert_eq!(book.basis(), before);
                assert_eq!(book.journal().len(), journal);
                assert!(!book.has_transaction(id(i)));
            }
            assert_eq!(balances(&book, 2).as_slice(), balance.as_slice());
            assert_eq!(book.available(a(1)), Some(cash(balance[0] - held)));
            assert_eq!(book.reservation(active).map(|r| r.units).unwrap_or(0), held);
            assert_eq!(book.supply(l::CurrencyId(1)), Some(2000));
        }
        assert!(accepted > 0 && rejected > 0);
        book.audit().unwrap();
        println!("mixed money holds seed={seed} accepted={accepted} rejected={rejected}");
    }
}
