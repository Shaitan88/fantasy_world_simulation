use super::{data, links};
use darkworld_kernel_probe::composite::{Action, CompositePlan, OpId, WatchAt};
use darkworld_kernel_probe::entity::Kind;
use darkworld_kernel_probe::property::{Action as TitleAction, AssetId, AssetKind};
use darkworld_kernel_probe::simulation::{Mode, Plan, SecuredLoan, Simulation};
use darkworld_kernel_probe::world::{Presence, Structural};
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m};

pub fn collateral() -> AssetId {
    AssetId::Registered(data::entity(4))
}
pub fn workshop() -> AssetId {
    AssetId::Registered(data::entity(5))
}

pub fn opening() -> Simulation {
    let mut sim = data::bootstrap(0);
    let at = Mode::Idle { at: data::time(0) };
    let mut create = Plan::new(data::tx(3), data::entity(2), "existing enterprises");
    create.structural = [("Mill", 1), ("Workshop", 2)]
        .into_iter()
        .map(|(name, key)| Structural::Spawn {
            key,
            kind: Kind::Enterprise,
            name: name.into(),
            presence: Presence::At(data::entity(1)),
        })
        .collect();
    let receipt = sim.execute(sim.basis(), at, create).unwrap();
    assert_eq!(
        receipt.created,
        [(1, data::entity(4)), (2, data::entity(5))]
    );
    let titles = [("Mill", 4, 2), ("Workshop", 5, 3)]
        .into_iter()
        .map(|(label, asset, owner)| {
            m::Operation::Property(TitleAction::Register {
                entity: data::entity(asset),
                kind: AssetKind::Enterprise,
                label: label.into(),
                owner: data::entity(owner),
                holder: data::entity(owner),
            })
        })
        .collect();
    let Action::Economy(economy) = data::goods(4, titles).action else {
        unreachable!()
    };
    let mut register = Plan::new(data::tx(4), data::entity(2), "opening titles");
    register.economy = economy;
    sim.execute(sim.basis(), at, register).unwrap();
    sim
}

pub fn deal(watch_serial: u64) -> CompositePlan {
    let mut plan = data::mixed(2);
    plan.operations
        .retain(|op| matches!(op.id.0, 1 | 2 | 14 | 15));
    let mut promise = data::promise(1);
    promise.amount = 12;
    let Action::Economy(darkworld_kernel_probe::simulation::Economy::Contract(loan)) =
        data::contract(
            10,
            c::Action::OpenLoan {
                agreement: data::agreement(1),
                promise,
                from: l::AccountId(2),
                to: l::AccountId(1),
                principal: 10,
            },
        )
        .action
    else {
        unreachable!()
    };
    let mut secured = data::operation(
        10,
        Action::SecuredLoan(SecuredLoan {
            loan,
            lien: OpId(40),
            asset: collateral(),
            pledge_id: data::tx(11),
        }),
    );
    secured.dependencies.push(OpId(40));
    plan.operations.push(secured);
    plan.operations.push(data::goods(
        40,
        vec![m::Operation::Property(TitleAction::PlaceLien {
            asset: collateral(),
            creditor: data::entity(3),
        })],
    ));
    plan.operations.push(data::goods(
        25,
        vec![m::Operation::Property(TitleAction::Transfer {
            asset: workshop(),
            to: data::entity(2),
        })],
    ));
    plan.operations.push(links::watch(
        plan.id,
        50,
        10,
        1,
        watch_serial,
        WatchAt::Deadline,
    ));
    plan
}
