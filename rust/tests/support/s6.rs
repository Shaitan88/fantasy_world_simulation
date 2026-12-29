use super::data;
use darkworld_kernel_probe::holds::{Escrow, Expiry, ReservationId};
use darkworld_kernel_probe::simulation::{Economy, Mode, Plan, Simulation};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::Structural;
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m};

pub const DEBTOR: l::AccountId = l::AccountId(1);
pub const CREDITOR: l::AccountId = l::AccountId(2);
pub const SECURITY: ReservationId = ReservationId(10);
pub const TIMED: ReservationId = ReservationId(11);
pub const DEBT: c::ObligationId = c::ObligationId(1);

pub fn opening() -> Simulation {
    data::bootstrap_located(2, false)
}
pub fn idle(sim: &Simulation) -> Mode {
    Mode::Idle { at: sim.now() }
}
pub fn due(sim: &Simulation) -> Mode {
    data::mode(sim)
}

pub fn expiry(serial: u64, at: u64) -> Expiry {
    Expiry {
        event: data::event(serial, 0).key,
        at: data::time(at),
    }
}

pub fn money(n: u64, actor: u64, approvals: &[u64], leg: l::Leg) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(actor), "escrow operation");
    plan.economy = Economy::Direct {
        money: Some(l::Authorized {
            tx: l::Transaction {
                id: plan.id,
                reason: l::Reason::Trade,
                memo: plan.memo.clone(),
                actor: plan.actor,
                legs: vec![leg],
            },
            approvers: approvals.iter().map(|&id| data::entity(id)).collect(),
        }),
        goods: None,
    };
    plan
}

pub fn claim(n: u64, actor: u64, amount: u64, debt: c::ObligationId) -> Plan {
    let mut plan = Plan::new(
        data::tx(n),
        data::entity(actor),
        "partial escrow settlement",
    );
    plan.economy = Economy::Contract(c::Command {
        id: plan.id,
        actor: plan.actor,
        memo: plan.memo.clone(),
        approvers: [plan.actor].into_iter().collect(),
        action: c::Action::PayEscrow {
            obligation: debt,
            from: DEBTOR,
            to: CREDITOR,
            amount,
            hold: SECURITY,
        },
    });
    plan
}

pub fn agreements() -> Plan {
    let mut plan = Plan::new(data::tx(300), data::entity(2), "agreement");
    plan.economy = Economy::Contract(c::Command {
        id: plan.id,
        actor: plan.actor,
        memo: plan.memo.clone(),
        approvers: [data::entity(2), data::entity(3)].into_iter().collect(),
        action: c::Action::Open {
            agreement: c::Agreement {
                id: c::AgreementId(1),
                a: data::entity(2),
                b: data::entity(3),
                label: "merchant credit".into(),
            },
            promises: [1, 2]
                .into_iter()
                .map(|n| c::Promise {
                    id: c::ObligationId(n),
                    debtor: data::entity(2),
                    creditor: data::entity(3),
                    terms: c::Terms::Money(l::CurrencyId(1)),
                    amount: 90,
                    due: data::time(30),
                })
                .collect(),
        },
    });
    plan
}

pub fn fund() -> Plan {
    money(
        301,
        2,
        &[2, 3, 4, 5],
        l::Leg::FundEscrow {
            account: DEBTOR,
            id: SECURITY,
            amount: Money::new(70),
            expiry: expiry(40, 10),
            terms: Escrow {
                obligation: DEBT,
                beneficiary: CREDITOR,
                agent: data::entity(4),
                successor: Some(data::entity(5)),
            },
        },
    )
}

pub fn timed_money() -> Plan {
    money(
        302,
        2,
        &[2],
        l::Leg::HoldUntil {
            account: DEBTOR,
            id: TIMED,
            amount: Money::new(20),
            expiry: expiry(41, 8),
        },
    )
}

pub fn timed_goods() -> Plan {
    let mut plan = Plan::new(data::tx(303), data::entity(3), "grain reservation");
    plan.economy = Economy::Direct {
        money: None,
        goods: Some(m::Transaction {
            id: plan.id,
            memo: plan.memo.clone(),
            actor: plan.actor,
            approvers: [plan.actor].into_iter().collect(),
            operations: vec![m::Operation::HoldUntil {
                lot: m::LotId(1),
                id: TIMED,
                units: 3,
                expiry: expiry(42, 8),
            }],
        }),
    };
    plan
}

pub fn retire() -> Plan {
    let mut plan = Plan::new(data::tx(310), data::entity(3), "record the deaths");
    plan.structural = [2, 4]
        .into_iter()
        .map(|n| Structural::Retire {
            entity: data::entity(n),
            reason: "death registered".into(),
        })
        .collect();
    plan
}

pub fn event(n: u64) -> Plan {
    Plan::new(data::tx(n), data::entity(3), "process expiry")
}
