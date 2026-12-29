//! Candidate native workload matching reference/benchmark_simulation.py.
//! Native compilation and measurement deferred. No external dependencies.
use darkworld_kernel_probe::entity::{Kind, WorldKey};
use darkworld_kernel_probe::profile::{Phase, Profiler};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::{Agenda, Disposition, Edit, EventKey, EventKind, EventSpec};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, Structural, World};
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, simulation as s};
use std::time::Instant as Clock;
fn t(n: u64) -> Instant {
    Instant::new(n)
}
fn key(i: u64, offset: u64) -> EventKey {
    EventKey {
        source: 10,
        serial: 8 * i + offset,
    }
}
fn main() {
    let mut cycles = 1000u64;
    let mut profiled = false;
    for arg in std::env::args().skip(1) {
        if arg == "--profile" {
            profiled = true;
        } else {
            cycles = arg.parse().unwrap();
        }
    }
    let mut profiler = Profiler::default();
    assert!((1..=100000).contains(&cycles));
    let start = Clock::now();
    let wk = WorldKey::new(1);
    let mut world = World::new(wk);
    let province = world
        .spawn(Kind::Province, "March", Presence::Anchor, t(0))
        .unwrap();
    let town = world
        .spawn(Kind::Settlement, "Town", Presence::At(province), t(0))
        .unwrap();
    let actor = world
        .spawn(Kind::Character, "Steward", Presence::At(town), t(0))
        .unwrap();
    let debtor = world
        .spawn(Kind::Character, "Debtor", Presence::At(town), t(0))
        .unwrap();
    let creditor = world
        .spawn(Kind::Character, "Creditor", Presence::At(town), t(0))
        .unwrap();
    let mut money = l::Ledger::new(wk).unwrap();
    let mut goods = m::Store::new(wk).unwrap();
    let book = c::Book::new(wk).unwrap();
    let mut agenda = Agenda::new(100000).unwrap();
    let currency = l::CurrencyId(1);
    let a = l::AccountId(1);
    let b = l::AccountId(2);
    money
        .register_currency(l::Currency {
            id: currency,
            code: "silver".into(),
            decimals: 0,
            issuer: creditor,
        })
        .unwrap();
    for (account, person) in [(a, debtor), (b, creditor)] {
        money
            .open_account(l::Account {
                id: account,
                currency,
                owner: person,
                controller: person,
            })
            .unwrap();
    }
    money
        .execute(
            money.basis(),
            t(0),
            &[l::Authorized {
                tx: l::Transaction {
                    id: l::TxId {
                        source: 2,
                        serial: 1,
                    },
                    reason: l::Reason::Other,
                    memo: "opening".into(),
                    actor,
                    legs: vec![
                        l::Leg::Issue {
                            to: a,
                            amount: Money::new(3 * cycles + 100),
                        },
                        l::Leg::Issue {
                            to: b,
                            amount: Money::new(100),
                        },
                    ],
                },
                approvers: [creditor].into_iter().collect(),
            }],
        )
        .unwrap();
    let resource = m::ResourceId(1);
    let source = m::SourceId(1);
    let from = m::ContainerId(1);
    let to = m::ContainerId(2);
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
            id: source,
            resource,
            place: town,
            controller: debtor,
            initial: cycles,
            quality: 9000,
        })
        .unwrap();
    for (id, controller) in [(from, debtor), (to, creditor)] {
        goods
            .register_container(m::Container {
                id,
                controller,
                place: town,
                max_mass_g: cycles as u128 * 1000,
                max_volume_ml: cycles as u128 * 1000,
            })
            .unwrap();
    }
    goods
        .execute(
            goods.basis(),
            t(0),
            &[m::Transaction {
                id: l::TxId {
                    source: 2,
                    serial: 2,
                },
                actor,
                memo: "opening".into(),
                approvers: [debtor].into_iter().collect(),
                operations: vec![m::Operation::Extract {
                    source,
                    to: from,
                    new_lot: m::LotId(1),
                    units: cycles,
                }],
            }],
        )
        .unwrap();
    let edits: Vec<_> = (0..cycles)
        .flat_map(|i| {
            [1, 2, 3, 7, 8].into_iter().map(move |offset| {
                Edit::Schedule(EventSpec {
                    key: key(i, offset),
                    at: t(10 * i + offset),
                    phase: 0,
                    kind: EventKind::EconomicCycle,
                    subject: Some(actor),
                    repeat: None,
                })
            })
        })
        .collect();
    agenda.edit(&edits).unwrap();
    drop(edits);
    let mut sim = s::Simulation::new(world, agenda, money, goods, book).unwrap();
    let setup = start.elapsed();
    let start = Clock::now();
    let mut last = None;
    let mut processed = 0;
    let mut auto = 0;
    let mut noop = 0;
    while let Some(ticket) = sim.agenda().peek_due(t(10 * cycles)).unwrap() {
        let sec = ticket.event().spec.at.seconds();
        let i = sec / 10;
        let offset = sec % 10;
        let num = i + 1;
        let tx = l::TxId {
            source: 1,
            serial: 8 * i + offset,
        };
        let o = c::ObligationId(num);
        let plan_start = profiled.then(Clock::now);
        let mut plan = s::Plan::new(tx, actor, "cycle");
        let command = |action, approvers| {
            s::Economy::Contract(c::Command {
                id: tx,
                actor,
                memo: "economic step".into(),
                approvers,
                action,
            })
        };
        match offset {
            1 => {
                plan.economy = command(
                    c::Action::OpenLoan {
                        agreement: c::Agreement {
                            id: c::AgreementId(num),
                            a: debtor,
                            b: creditor,
                            label: "Loan".into(),
                        },
                        promise: c::Promise {
                            id: o,
                            debtor,
                            creditor,
                            terms: c::Terms::Money(currency),
                            amount: 11,
                            due: t(10 * i + 3),
                        },
                        from: b,
                        to: a,
                        principal: 10,
                    },
                    [debtor, creditor].into_iter().collect(),
                );
                plan.queue.push(s::QueueIntent::Deadline {
                    key: key(i, 4),
                    obligation: o,
                    phase: 0,
                });
            }
            2 => {
                plan.economy = command(
                    c::Action::Reschedule {
                        obligation: o,
                        due: t(10 * i + 5),
                    },
                    [debtor, creditor].into_iter().collect(),
                );
                plan.queue.push(s::QueueIntent::Deadline {
                    key: key(i, 6),
                    obligation: o,
                    phase: 0,
                });
            }
            3 => {
                let payment = l::Authorized {
                    tx: l::Transaction {
                        id: tx,
                        actor,
                        reason: l::Reason::Trade,
                        memo: "purchase".into(),
                        legs: vec![l::Leg::Transfer {
                            from: a,
                            to: b,
                            amount: Money::new(1),
                        }],
                    },
                    approvers: [debtor].into_iter().collect(),
                };
                let move_goods = m::Transaction {
                    id: tx,
                    actor,
                    memo: "grain".into(),
                    approvers: [debtor, creditor].into_iter().collect(),
                    operations: vec![m::Operation::Move {
                        from: m::LotId(1),
                        to,
                        new_lot: m::LotId(num + 1),
                        units: 1,
                    }],
                };
                plan.economy = s::Economy::Direct {
                    money: Some(payment),
                    goods: Some(move_goods),
                };
            }
            7 => {
                plan.economy = command(
                    c::Action::Pay {
                        obligation: o,
                        from: a,
                        to: b,
                        amount: 11,
                        hold: None,
                    },
                    [debtor].into_iter().collect(),
                )
            }
            8 => {
                plan.structural.push(Structural::Spawn {
                    key: 1,
                    kind: Kind::Character,
                    name: "Courier".into(),
                    presence: Presence::At(town),
                });
                if let Some(entity) = last {
                    plan.structural.push(Structural::Retire {
                        entity,
                        reason: "cycle ended".into(),
                    });
                }
            }
            _ => {}
        }
        if let Some(start) = plan_start {
            profiler.record(Phase::PlanIntent, start.elapsed());
        }
        let basis = sim.basis();
        let mode = s::Mode::Event {
            ticket,
            disposition: Disposition::Stop,
        };
        let r = if profiled {
            sim.execute_profiled(basis, mode, plan, &mut profiler)
        } else {
            sim.execute(basis, mode, plan)
        }
        .unwrap();
        if let Some(&(_, id)) = r.created.first() {
            last = Some(id);
        }
        if r.watch.is_some() {
            if r.automatic_action {
                auto += 1;
            } else {
                noop += 1;
            }
        }
        processed += 1;
    }
    let elapsed = start.elapsed();
    let start = Clock::now();
    if profiled {
        sim.audit_profiled(&mut profiler).unwrap();
    } else {
        sim.audit().unwrap();
    }
    let audit = start.elapsed();
    assert_eq!((processed, auto, noop), (7 * cycles, cycles, cycles));
    assert_eq!(sim.money().balance(a), Some(Money::new(cycles + 100)));
    assert_eq!(sim.money().balance(b), Some(Money::new(2 * cycles + 100)));
    assert_eq!(
        sim.money().supply(currency),
        Some((3 * cycles + 200) as u128)
    );
    assert_eq!(sim.goods().load(to).unwrap().mass_g, cycles as u128 * 1000);
    assert_eq!(sim.goods().load(from).unwrap().mass_g, 0);
    for n in 1..=cycles {
        let o = sim.contracts().obligation(c::ObligationId(n)).unwrap();
        assert_eq!((o.remaining(), o.late_count), (0, 1));
    }
    println!("cycles={cycles} commits={processed} auto={auto} stale_noop={noop} setup_s={:.6} commit_s={:.6} audit_s={:.6} commits_per_s={:.2}",setup.as_secs_f64(),elapsed.as_secs_f64(),audit.as_secs_f64(),processed as f64/elapsed.as_secs_f64());
    if profiled {
        let bytes = darkworld_kernel_probe::save::encode_profiled(&sim, &mut profiler).unwrap();
        let restored =
            darkworld_kernel_probe::save::decode_profiled(&bytes, Some(wk), &mut profiler).unwrap();
        assert_eq!(
            darkworld_kernel_probe::save::encode(&restored).unwrap(),
            bytes
        );
        profiler.print();
    }
}
