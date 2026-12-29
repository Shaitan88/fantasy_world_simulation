use super::data;
use darkworld_kernel_probe::simulation::{Economy, Mode, Plan, Simulation};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, Structural};
use darkworld_kernel_probe::{ledger as l, materials as m};

pub const ACCOUNT: l::AccountId = l::AccountId(3);
pub const CURRENCY: l::CurrencyId = l::CurrencyId(2);
pub const RAW: m::ResourceId = m::ResourceId(2);
pub const PLANK: m::ResourceId = m::ResourceId(3);
pub const SOURCE: m::SourceId = m::SourceId(2);
pub const SITE: m::ContainerId = m::ContainerId(3);
pub const DESTINATION: m::ContainerId = m::ContainerId(4);
pub const RECIPE: m::RecipeId = m::RecipeId(1);
pub const INPUT: m::LotId = m::LotId(31);
pub const OUTPUT: m::LotId = m::LotId(32);
pub const SHIPMENT: m::LotId = m::LotId(33);

pub fn opening() -> Simulation {
    data::bootstrap_located(1, true)
}
pub fn idle(sim: &Simulation) -> Mode {
    Mode::Idle { at: sim.now() }
}
pub fn due(sim: &Simulation) -> Mode {
    data::mode(sim)
}

pub fn money(n: u64, approvals: &[u64], leg: l::Leg) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(2), "royal office");
    plan.economy = Economy::Direct {
        money: Some(l::Authorized {
            tx: l::Transaction {
                id: plan.id,
                reason: l::Reason::Wage,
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

pub fn goods(n: u64, approvals: &[u64], op: m::Operation) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(2), "sawmill");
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

pub fn currency() -> l::Leg {
    l::Leg::Currency(Box::new(l::Currency {
        id: CURRENCY,
        code: "copper".into(),
        decimals: 0,
        issuer: data::entity(2),
    }))
}

pub fn resource(id: m::ResourceId, key: &str, mass_g: u64, volume_ml: u64) -> m::Resource {
    m::Resource {
        id,
        key: key.into(),
        unit: m::Unit::Count,
        quantum: "piece".into(),
        mass_g,
        volume_ml,
    }
}

pub fn recipe() -> m::Recipe {
    m::Recipe {
        id: RECIPE,
        key: "saw_planks".into(),
        inputs: vec![m::Quantity {
            resource: RAW,
            units: 1,
        }],
        outputs: vec![m::Quantity {
            resource: PLANK,
            units: 2,
        }],
        loss_mass_g: 200,
        quality_ceiling: 8000,
    }
}

pub fn setup() -> Vec<Plan> {
    use l::{AccountChange as A, Leg};
    use m::{Operation as O, WarehouseChange as W};
    let mut worker = Plan::new(data::tx(300), data::entity(2), "worker arrives");
    worker.structural.push(Structural::Relocate {
        entity: data::entity(5),
        presence: Presence::At(data::entity(1)),
    });
    vec![
        worker,
        money(301, &[2], currency()),
        money(
            302,
            &[2, 3],
            Leg::Account(A::Open(l::Account {
                id: ACCOUNT,
                currency: CURRENCY,
                owner: data::entity(2),
                controller: data::entity(3),
            })),
        ),
        money(
            303,
            &[2],
            Leg::Issue {
                to: ACCOUNT,
                amount: Money::new(12),
            },
        ),
        money(
            304,
            &[2, 3, 5],
            Leg::Account(A::Nominate {
                account: ACCOUNT,
                successor: Some(data::entity(5)),
            }),
        ),
        goods(
            305,
            &[2],
            O::RegisterResource(resource(RAW, "timber", 1000, 1000)),
        ),
        goods(
            306,
            &[2],
            O::RegisterResource(resource(PLANK, "plank", 400, 300)),
        ),
        goods(
            307,
            &[5],
            O::RegisterSource(m::Source {
                id: SOURCE,
                resource: RAW,
                place: data::entity(1),
                controller: data::entity(5),
                initial: 10,
                quality: 9000,
            }),
        ),
        goods(308, &[2], O::RegisterRecipe(Box::new(recipe()))),
        goods(
            309,
            &[3],
            O::Warehouse(W::Open(m::Container {
                id: SITE,
                place: data::entity(1),
                controller: data::entity(3),
                max_mass_g: 10_000,
                max_volume_ml: 10_000,
            })),
        ),
        goods(
            310,
            &[2],
            O::Warehouse(W::Open(m::Container {
                id: DESTINATION,
                place: data::entity(4),
                controller: data::entity(2),
                max_mass_g: 3200,
                max_volume_ml: 2400,
            })),
        ),
        goods(
            311,
            &[3, 5],
            O::Warehouse(W::Nominate {
                warehouse: SITE,
                successor: Some(data::entity(5)),
            }),
        ),
    ]
}

pub fn retire() -> Plan {
    let mut plan = Plan::new(data::tx(312), data::entity(2), "record death");
    plan.structural.push(Structural::Retire {
        entity: data::entity(3),
        reason: "death registered".into(),
    });
    plan
}

pub fn assume() -> Vec<Plan> {
    vec![
        money(
            313,
            &[5],
            l::Leg::Account(l::AccountChange::Succeed {
                account: ACCOUNT,
                former: data::entity(3),
            }),
        ),
        goods(
            314,
            &[5],
            m::Operation::Warehouse(m::WarehouseChange::Succeed {
                warehouse: SITE,
                former: data::entity(3),
            }),
        ),
    ]
}

pub fn inputs() -> Vec<Plan> {
    vec![
        goods(
            315,
            &[5],
            m::Operation::Extract {
                source: SOURCE,
                to: SITE,
                new_lot: INPUT,
                units: 4,
            },
        ),
        goods(
            316,
            &[5],
            m::Operation::Replenish {
                source: SOURCE,
                units: 3,
            },
        ),
    ]
}

pub fn work() -> Plan {
    goods(
        317,
        &[5],
        m::Operation::BeginProduction(Box::new(m::ProductionOrder {
            recipe: RECIPE,
            site: SITE,
            worker: data::entity(5),
            runs: 4,
            inputs: vec![m::Draw {
                lot: INPUT,
                units: 4,
            }],
            outputs: vec![OUTPUT],
            finish: data::time(4),
            event: data::event(40, 0).key,
            phase: 2,
        })),
    )
}

pub fn ship() -> Plan {
    goods(
        320,
        &[2, 5],
        m::Operation::Dispatch(m::Dispatch {
            from: OUTPUT,
            to: DESTINATION,
            cargo: SHIPMENT,
            units: 8,
            arrival: data::time(10),
            event: data::event(41, 0).key,
            phase: 2,
        }),
    )
}

pub fn loss(n: u64, units: u64, cargo: m::LotId) -> Plan {
    goods(
        n,
        &[2, 5],
        m::Operation::TransitLoss {
            cargo,
            units,
            reason: m::Loss::Spilled,
        },
    )
}

pub fn delay() -> Plan {
    goods(
        326,
        &[2, 5],
        m::Operation::DelayTransit {
            cargo: SHIPMENT,
            arrival: data::time(12),
        },
    )
}
