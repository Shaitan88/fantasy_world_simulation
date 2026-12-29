use darkworld_kernel_probe::composite::{Action, CompositePlan, OpId, Operation, PlanId};
use darkworld_kernel_probe::entity::{Kind, WorldKey};
use darkworld_kernel_probe::simulation::{Economy, Simulation};
use darkworld_kernel_probe::timeline::Edit;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, Structural};
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m};

#[path = "economy_opening.rs"]
mod opening;

pub use opening::{bootstrap_located, entity, event, mode, time, tx};

pub fn bootstrap(extra_entities: usize) -> Simulation {
    bootstrap_located(extra_entities, false)
}

pub fn operation(serial: u32, action: Action) -> Operation {
    Operation::new(OpId(serial), action)
}

pub fn pay(serial: u32, legs: Vec<l::Leg>) -> Operation {
    operation(
        serial,
        Action::Economy(Economy::Direct {
            money: Some(l::Authorized {
                tx: l::Transaction {
                    id: tx(u64::from(serial)),
                    reason: l::Reason::Trade,
                    memo: "payment".into(),
                    actor: entity(2),
                    legs,
                },
                approvers: [entity(2), entity(3)].into_iter().collect(),
            }),
            goods: None,
        }),
    )
}

pub fn transfer(serial: u32, from: u64, to: u64, amount: u64) -> Operation {
    pay(
        serial,
        vec![l::Leg::Transfer {
            from: l::AccountId(from),
            to: l::AccountId(to),
            amount: Money::new(amount),
        }],
    )
}

pub fn goods(serial: u32, operations: Vec<m::Operation>) -> Operation {
    operation(
        serial,
        Action::Economy(Economy::Direct {
            money: None,
            goods: Some(m::Transaction {
                id: tx(u64::from(serial)),
                actor: entity(2),
                memo: "deliver grain".into(),
                operations,
                approvers: [entity(2), entity(3)].into_iter().collect(),
            }),
        }),
    )
}

pub fn delivery(serial: u32, lot: u64, units: u64) -> Operation {
    goods(
        serial,
        vec![m::Operation::Move {
            from: m::LotId(1),
            to: m::ContainerId(2),
            new_lot: m::LotId(lot),
            units,
        }],
    )
}

pub fn agreement(id: u64) -> c::Agreement {
    c::Agreement {
        id: c::AgreementId(id),
        a: entity(2),
        b: entity(3),
        label: "grain supplier".into(),
    }
}

pub fn promise(id: u64) -> c::Promise {
    c::Promise {
        id: c::ObligationId(id),
        debtor: entity(2),
        creditor: entity(3),
        terms: c::Terms::Money(l::CurrencyId(1)),
        amount: 10,
        due: time(20),
    }
}

pub fn contract(serial: u32, action: c::Action) -> Operation {
    operation(
        serial,
        Action::Economy(Economy::Contract(c::Command {
            id: tx(u64::from(serial)),
            actor: entity(2),
            memo: "supply terms".into(),
            action,
            approvers: [entity(2), entity(3)].into_iter().collect(),
        })),
    )
}

pub fn open(serial: u32, id: u64) -> Operation {
    contract(
        serial,
        c::Action::Open {
            agreement: agreement(id),
            promises: vec![promise(id)],
        },
    )
}

pub fn envelope(operations: Vec<Operation>) -> CompositePlan {
    CompositePlan {
        id: PlanId {
            world: WorldKey::new(1),
            transaction: tx(100),
        },
        actor: entity(2),
        memo: "procurement and hiring".into(),
        operations,
    }
}

pub fn mixed(units: u64) -> CompositePlan {
    envelope(vec![
        operation(
            1,
            Action::Structural(Structural::Spawn {
                key: 1,
                kind: Kind::Character,
                name: "Courier".into(),
                presence: Presence::At(entity(1)),
            }),
        ),
        operation(2, Action::Queue(Edit::Schedule(event(2, 2)))),
        open(10, 1),
        transfer(11, 1, 2, 10),
        open(12, 2),
        transfer(13, 1, 2, 5),
        delivery(14, 2, 1),
        delivery(15, 3, units),
    ])
}
