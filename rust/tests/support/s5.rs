use super::data;
use darkworld_kernel_probe::simulation::{Economy, Mode, Plan, Simulation};
use darkworld_kernel_probe::timeline::{Disposition, Edit};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{ledger as l, materials as m};

pub const ACCOUNT: l::AccountId = l::AccountId(3);
pub const HUB: m::ContainerId = m::ContainerId(3);
pub const FROM: m::ContainerId = m::ContainerId(1);
pub const DESTINATION: m::ContainerId = m::ContainerId(2);
pub const CARGO: m::LotId = m::LotId(30);

pub fn money(serial: u64, approvals: &[u64], leg: l::Leg) -> Plan {
    let mut plan = Plan::new(data::tx(serial), data::entity(2), "account operation");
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

pub fn goods(serial: u64, approvals: &[u64], op: m::Operation) -> Plan {
    let mut plan = Plan::new(data::tx(serial), data::entity(2), "warehouse operation");
    plan.economy = Economy::Direct {
        money: None,
        goods: Some(m::Transaction {
            id: plan.id,
            actor: plan.actor,
            memo: plan.memo.clone(),
            operations: vec![op],
            approvers: approvals.iter().map(|&id| data::entity(id)).collect(),
        }),
    };
    plan
}

pub fn account() -> l::Account {
    l::Account {
        id: ACCOUNT,
        currency: l::CurrencyId(1),
        owner: data::entity(2),
        controller: data::entity(2),
    }
}

pub fn hub() -> m::Container {
    m::Container {
        id: HUB,
        place: data::entity(4),
        controller: data::entity(2),
        max_mass_g: 3_000,
        max_volume_ml: 3_000,
    }
}

pub fn transfer(from: l::AccountId, to: l::AccountId, amount: u64) -> l::Leg {
    l::Leg::Transfer {
        from,
        to,
        amount: Money::new(amount),
    }
}

pub fn dispatch() -> m::Dispatch {
    m::Dispatch {
        from: m::LotId(1),
        to: HUB,
        cargo: CARGO,
        units: 3,
        arrival: data::time(10),
        event: data::event(20, 0).key,
        phase: 2,
    }
}

pub fn setup() -> Vec<Plan> {
    use l::{AccountChange as A, Leg};
    use m::{Operation as O, WarehouseChange as W};
    vec![
        money(200, &[2], Leg::Account(A::Open(account()))),
        money(201, &[2], transfer(l::AccountId(1), ACCOUNT, 10)),
        money(
            202,
            &[2, 3],
            Leg::Account(A::Controller {
                account: ACCOUNT,
                next: data::entity(3),
            }),
        ),
        goods(203, &[2], O::Warehouse(W::Open(hub()))),
        goods(
            204,
            &[2, 3],
            O::Warehouse(W::Controller {
                warehouse: HUB,
                next: data::entity(3),
            }),
        ),
    ]
}

pub fn clear_and_close() -> Vec<Plan> {
    use l::{AccountChange as A, Leg};
    use m::{Operation as O, WarehouseChange as W};
    vec![
        money(211, &[3], transfer(ACCOUNT, l::AccountId(1), 10)),
        money(212, &[2, 3], Leg::Account(A::Close(ACCOUNT))),
        goods(
            213,
            &[2, 3],
            O::Move {
                from: CARGO,
                to: DESTINATION,
                new_lot: m::LotId(31),
                units: 3,
            },
        ),
        goods(214, &[3], O::Warehouse(W::Close(HUB))),
    ]
}

pub fn idle(sim: &Simulation) -> Mode {
    Mode::Idle { at: sim.now() }
}
pub fn opening() -> Simulation {
    data::bootstrap_located(0, true)
}

pub fn arrival(sim: &Simulation) -> Mode {
    Mode::Event {
        ticket: sim.agenda().peek_due(data::time(10)).unwrap().unwrap(),
        disposition: Disposition::Stop,
    }
}

pub fn cancel() -> Plan {
    let mut plan = Plan::new(data::tx(215), data::entity(2), "cancel cargo");
    plan.queue
        .push(darkworld_kernel_probe::simulation::QueueIntent::Raw(
            Edit::Cancel(dispatch().event),
        ));
    plan
}
