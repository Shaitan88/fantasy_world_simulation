//! Candidate native scenario: atomic loan, birth and scheduled observation.
use darkworld_kernel_probe::entity::{Kind, WorldKey};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::{Agenda, Disposition, Edit, EventKey, EventKind, EventSpec};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, Structural, World};
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, simulation as s};
fn t(n: u64) -> Instant {
    Instant::new(n)
}
fn id(n: u64) -> l::TxId {
    l::TxId {
        source: 1,
        serial: n,
    }
}
fn key(n: u64) -> EventKey {
    EventKey {
        source: 1,
        serial: n,
    }
}
fn main() {
    let wk = WorldKey::new(1);
    let mut world = World::new(wk);
    let province = world
        .spawn(Kind::Province, "Ash March", Presence::Anchor, t(0))
        .unwrap();
    let town = world
        .spawn(Kind::Settlement, "Blackhaven", Presence::At(province), t(0))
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
                    memo: "opening issue".into(),
                    actor,
                    legs: vec![
                        l::Leg::Issue {
                            to: a,
                            amount: Money::new(10),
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
    let goods = m::Store::new(wk).unwrap();
    let book = c::Book::new(wk).unwrap();
    let mut agenda = Agenda::new(100).unwrap();
    agenda
        .edit(&[Edit::Schedule(EventSpec {
            key: key(1),
            at: t(1),
            phase: 0,
            kind: EventKind::EconomicCycle,
            subject: Some(actor),
            repeat: None,
        })])
        .unwrap();
    let mut sim = s::Simulation::new(world, agenda, money, goods, book).unwrap();
    let ticket = sim.agenda().peek_due(t(10)).unwrap().unwrap();
    let mode = s::Mode::Event {
        ticket,
        disposition: Disposition::Stop,
    };
    let o = c::ObligationId(1);
    let plan = |principal, amount| {
        let mut plan = s::Plan::new(id(1), actor, "loan and recruitment");
        plan.structural.push(Structural::Spawn {
            key: 1,
            kind: Kind::Character,
            name: "Courier".into(),
            presence: Presence::At(town),
        });
        plan.queue.push(s::QueueIntent::Deadline {
            key: key(2),
            obligation: o,
            phase: 0,
        });
        plan.economy = s::Economy::Contract(c::Command {
            id: id(1),
            actor,
            memo: "loan".into(),
            approvers: [debtor, creditor].into_iter().collect(),
            action: c::Action::OpenLoan {
                agreement: c::Agreement {
                    id: c::AgreementId(1),
                    a: debtor,
                    b: creditor,
                    label: "Loan".into(),
                },
                promise: c::Promise {
                    id: o,
                    debtor,
                    creditor,
                    terms: c::Terms::Money(currency),
                    amount,
                    due: t(4),
                },
                from: b,
                to: a,
                principal,
            },
        });
        plan
    };
    let before = sim.revisions();
    let reused = s::Plan::new(
        l::TxId {
            source: 2,
            serial: 1,
        },
        actor,
        "reuse bootstrap ID",
    );
    assert!(matches!(
        sim.prepare(sim.basis(), mode, reused),
        Err(s::Error::Duplicate)
    ));
    let progress = sim
        .run_due(t(10), 0, |_, _| panic!("zero budget cannot invoke handler"))
        .unwrap();
    assert_eq!(
        progress,
        s::DueProgress {
            processed: 0,
            no_due_work: false
        }
    );
    assert!(sim.prepare(sim.basis(), mode, plan(101, 110)).is_err());
    assert_eq!(sim.revisions(), before);
    assert_eq!(sim.agenda().pending_count(), 1);
    assert!(sim.journal().is_empty());
    let receipt = sim.execute(sim.basis(), mode, plan(40, 44)).unwrap();
    assert_eq!(receipt.created.len(), 1);
    assert_eq!(sim.money().balance(a), Some(Money::new(50)));
    let ticket = sim.agenda().peek_due(t(10)).unwrap().unwrap();
    let receipt = sim
        .execute(
            sim.basis(),
            s::Mode::Event {
                ticket,
                disposition: Disposition::Stop,
            },
            s::Plan::new(id(2), actor, "observe deadline"),
        )
        .unwrap();
    assert!(receipt.automatic_action);
    assert_eq!(sim.contracts().obligation(o).unwrap().late_count, 1);
    assert_eq!(sim.money().supply(currency), Some(110));
    sim.audit().unwrap();
    println!("Loan 40, obligation 44; failed command retained event; creation and deadline committed; audits OK.");
}
