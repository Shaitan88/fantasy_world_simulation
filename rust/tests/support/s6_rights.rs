use super::data;
use darkworld_kernel_probe::entity::Kind;
use darkworld_kernel_probe::holds::ReservationId;
use darkworld_kernel_probe::simulation::{Economy, Mode, Plan, Simulation};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, Structural};
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m, property as p};

pub const SENIOR: c::ObligationId = c::ObligationId(1);
pub const JUNIOR: c::ObligationId = c::ObligationId(2);
pub const HOLD: ReservationId = ReservationId(30);
pub const OFFICE: l::AccountId = l::AccountId(1);
pub const HEIR: l::AccountId = l::AccountId(3);
pub const GUARANTOR: l::AccountId = l::AccountId(4);
pub const NEW_CREDITOR: l::AccountId = l::AccountId(7);

pub fn opening() -> Simulation {
    data::bootstrap_located(6, false)
}
pub fn idle(sim: &Simulation) -> Mode {
    Mode::Idle { at: sim.now() }
}
pub fn due(sim: &Simulation) -> Mode {
    data::mode(sim)
}
pub fn asset() -> p::AssetId {
    p::AssetId::Registered(data::entity(10))
}

pub fn money(n: u64, actor: u64, leg: l::Leg) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(actor), "estate accounting");
    plan.economy = Economy::Direct {
        money: Some(l::Authorized {
            tx: l::Transaction {
                id: plan.id,
                reason: l::Reason::Other,
                memo: plan.memo.clone(),
                actor: plan.actor,
                legs: vec![leg],
            },
            approvers: [plan.actor].into_iter().collect(),
        }),
        goods: None,
    };
    plan
}

pub fn property(n: u64, actor: u64, approvals: &[u64], action: p::Action) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(actor), "registered title");
    plan.economy = Economy::Direct {
        money: None,
        goods: Some(m::Transaction {
            id: plan.id,
            memo: plan.memo.clone(),
            actor: plan.actor,
            operations: vec![m::Operation::Property(action)],
            approvers: approvals.iter().map(|&id| data::entity(id)).collect(),
        }),
    };
    plan
}

pub fn contract(n: u64, actor: u64, approvals: &[u64], action: c::Action) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(actor), "contract rights");
    plan.economy = Economy::Contract(c::Command {
        id: plan.id,
        actor: plan.actor,
        memo: plan.memo.clone(),
        approvers: approvals.iter().map(|&id| data::entity(id)).collect(),
        action,
    });
    plan
}

pub fn opening_claim(n: u64, id: c::ObligationId, creditor: u64, amount: u64) -> Plan {
    contract(
        n,
        2,
        &[2, creditor],
        c::Action::Open {
            agreement: c::Agreement {
                id: c::AgreementId(id.0),
                a: data::entity(2),
                b: data::entity(creditor),
                label: "merchant credit".into(),
            },
            promises: vec![c::Promise {
                id,
                debtor: data::entity(2),
                creditor: data::entity(creditor),
                terms: c::Terms::Money(l::CurrencyId(1)),
                amount,
                due: data::time(3),
            }],
        },
    )
}

pub fn setup() -> Vec<Plan> {
    let mut plans: Vec<_> = (3..=7)
        .map(|n| {
            let owner = data::entity(n + 1 + u64::from(n >= 5));
            money(
                400 + n,
                owner.raw(),
                l::Leg::Account(l::AccountChange::Open(l::Account {
                    id: l::AccountId(n),
                    currency: l::CurrencyId(1),
                    owner,
                    controller: owner,
                })),
            )
        })
        .collect();
    let mut spawn = Plan::new(data::tx(408), data::entity(2), "merchant hall");
    spawn.structural.push(Structural::Spawn {
        key: 1,
        kind: Kind::Enterprise,
        name: "Merchant hall".into(),
        presence: Presence::At(data::entity(1)),
    });
    plans.extend([
        spawn,
        property(
            409,
            3,
            &[2, 3],
            p::Action::Register {
                entity: data::entity(10),
                kind: p::AssetKind::Enterprise,
                label: "Merchant hall".into(),
                owner: data::entity(3),
                holder: data::entity(2),
            },
        ),
        property(
            410,
            3,
            &[2, 3],
            p::Action::SetShares {
                asset: asset(),
                representative: data::entity(3),
                shares: [(data::entity(3), 6000), (data::entity(2), 4000)]
                    .into_iter()
                    .collect(),
            },
        ),
        property(
            411,
            3,
            &[3, 4],
            p::Action::NominateHeir {
                asset: asset(),
                owner: data::entity(3),
                heir: Some(data::entity(4)),
            },
        ),
        opening_claim(412, SENIOR, 3, 70),
        opening_claim(413, JUNIOR, 7, 50),
        contract(
            414,
            3,
            &[2, 3, 4],
            c::Action::NominateHeir {
                obligation: SENIOR,
                side: c::Party::Creditor,
                heir: Some(data::entity(4)),
            },
        ),
        money(
            415,
            2,
            l::Leg::Transfer {
                from: OFFICE,
                to: GUARANTOR,
                amount: Money::new(30),
            },
        ),
    ]);
    plans
}

pub fn retire(n: u64, person: u64) -> Plan {
    let mut plan = Plan::new(data::tx(n), data::entity(4), "register death");
    plan.structural.push(Structural::Retire {
        entity: data::entity(person),
        reason: "death registered".into(),
    });
    plan
}

pub fn inherit_asset() -> Plan {
    property(
        417,
        4,
        &[4],
        p::Action::InheritShare {
            asset: asset(),
            former: data::entity(3),
            heir: data::entity(4),
        },
    )
}

pub fn inherit_claim() -> Plan {
    contract(
        418,
        4,
        &[4],
        c::Action::InheritParty {
            obligation: SENIOR,
            side: c::Party::Creditor,
            former: data::entity(3),
            heir: data::entity(4),
        },
    )
}

pub fn transition() -> Vec<Plan> {
    vec![
        retire(416, 3),
        inherit_asset(),
        inherit_claim(),
        contract(
            419,
            9,
            &[2, 7, 9],
            c::Action::ReplaceParty {
                obligation: JUNIOR,
                side: c::Party::Creditor,
                former: data::entity(7),
                next: data::entity(9),
            },
        ),
    ]
}

pub fn security() -> Vec<Plan> {
    vec![
        contract(
            420,
            5,
            &[2, 4, 5],
            c::Action::Guarantee {
                obligation: SENIOR,
                guarantor: data::entity(5),
                limit: 15,
            },
        ),
        contract(
            421,
            6,
            &[2, 4, 6],
            c::Action::AuthorizeEnforcement {
                obligation: SENIOR,
                officer: data::entity(6),
                rank: 1,
                limit: 40,
            },
        ),
        contract(
            422,
            6,
            &[2, 6, 9],
            c::Action::AuthorizeEnforcement {
                obligation: JUNIOR,
                officer: data::entity(6),
                rank: 2,
                limit: 30,
            },
        ),
        money(
            423,
            2,
            l::Leg::Hold {
                account: OFFICE,
                id: HOLD,
                amount: Money::new(20),
            },
        ),
        contract(
            424,
            4,
            &[2, 4],
            c::Action::Attach {
                obligation: SENIOR,
                key: c::Security::MoneyHold(HOLD),
            },
        ),
    ]
}

pub fn guarantee(n: u64, amount: u64) -> Plan {
    contract(
        n,
        5,
        &[5],
        c::Action::PayGuarantee {
            obligation: SENIOR,
            from: GUARANTOR,
            to: HEIR,
            amount,
        },
    )
}

pub fn enforce(n: u64, id: c::ObligationId, amount: u64, hold: Option<ReservationId>) -> Plan {
    contract(
        n,
        6,
        &[6],
        c::Action::Enforce {
            obligation: id,
            from: OFFICE,
            to: if id == SENIOR { HEIR } else { NEW_CREDITOR },
            amount,
            hold,
        },
    )
}

pub fn event(n: u64) -> Plan {
    Plan::new(data::tx(n), data::entity(2), "processing queue")
}
pub fn late() -> Mode {
    Mode::Idle { at: data::time(4) }
}
