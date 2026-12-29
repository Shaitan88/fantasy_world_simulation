use super::*;

pub(super) fn permits(sim: &Simulation, access: &Access, intent: &Intent) -> bool {
    if access.exclusive {
        return true;
    }
    let Intent::Direct(plan) = intent else {
        return false;
    };
    if !plan.structural.is_empty() || !plan.components.is_empty() || !plan.queue.is_empty() {
        return false;
    }
    match &plan.economy {
        Economy::None => true,
        Economy::Direct { money, goods } => {
            money
                .iter()
                .flat_map(|auth| &auth.tx.legs)
                .all(|leg| money_writes(sim, &access.writes, leg))
                && goods
                    .iter()
                    .flat_map(|tx| &tx.operations)
                    .all(|op| goods_writes(sim, &access.writes, op))
        }
        Economy::Contract(_) | Economy::Independent(_) => false,
    }
}

fn money_writes(sim: &Simulation, writes: &BTreeSet<Key>, leg: &l::Leg) -> bool {
    use l::Leg::*;
    let account = |id| writes.contains(&Key::Account(id));
    let hold = |id| writes.contains(&Key::MoneyHold(id));
    match *leg {
        Transfer { from, to, .. } => account(from) && account(to),
        Hold {
            account: target,
            id,
            ..
        } => account(target) && hold(id),
        Release { id, .. } | Claim { id, .. } => {
            hold(id)
                && sim
                    .money()
                    .reservation(id)
                    .map_or(true, |r| account(r.target))
        }
        Enforced { .. }
        | HoldUntil { .. }
        | FundEscrow { .. }
        | EscrowPay { .. }
        | Expire { .. }
        | Issue { .. }
        | Destroy { .. }
        | Account(_)
        | Currency(_) => false,
    }
}

fn goods_writes(sim: &Simulation, writes: &BTreeSet<Key>, op: &m::Operation) -> bool {
    use m::Operation::*;
    let lot = |id| writes.contains(&Key::Lot(id));
    let hold = |id| writes.contains(&Key::GoodsHold(id));
    let container = |id| writes.contains(&Key::Container(id));
    match *op {
        Move {
            from, to, new_lot, ..
        } => {
            lot(from)
                && lot(new_lot)
                && container(to)
                && sim
                    .goods()
                    .lot(from)
                    .map_or(true, |r| container(r.container))
        }
        Hold {
            lot: target, id, ..
        } => lot(target) && hold(id),
        Release { id, .. } | Claim { id, .. } => {
            hold(id) && sim.goods().reservation(id).map_or(true, |r| lot(r.target))
        }
        Property(
            p::Action::Transfer { asset, .. }
            | p::Action::ChangeHolder { asset, .. }
            | p::Action::GrantUse { asset, .. }
            | p::Action::RevokeUse { asset },
        ) => writes.contains(&Key::Asset(asset)),
        _ => false,
    }
}
