use super::*;
use crate::{exchange::Trade, units::Money, world::Structural};

#[derive(Clone, Copy)]
struct Market {
    site: m::ContainerId,
    pantry: m::ContainerId,
    household: u64,
    housing: u64,
    import_fee: u64,
}
const FARM_MARKET: Market = Market {
    site: MILL,
    pantry: FARM_PANTRY,
    household: FARM_HOUSE,
    housing: 10,
    import_fee: 0,
};
const TOWN_MARKET: Market = Market {
    site: DEPOT,
    pantry: TOWN_PANTRY,
    household: TOWN_HOUSE,
    housing: 12,
    import_fee: 1,
};

fn local(place: u64) -> Market {
    if place == FARM {
        FARM_MARKET
    } else {
        TOWN_MARKET
    }
}

fn food(sim: &Simulation, site: m::ContainerId) -> impl Iterator<Item = (m::LotId, u64)> + '_ {
    sim.goods()
        .lots()
        .filter(move |lot| lot.resource == FOOD && lot.container == site)
        .filter_map(|lot| {
            sim.goods()
                .available(lot.id)
                .filter(|&n| n != 0)
                .map(|n| (lot.id, n))
        })
}

fn stock(sim: &Simulation, site: m::ContainerId) -> u64 {
    food(sim, site).map(|(_, units)| units).sum()
}

fn transfer(from: u64, to: u64, amount: u64) -> l::Leg {
    l::Leg::Transfer {
        from: account(from),
        to: account(to),
        amount: Money::new(amount),
    }
}

pub(super) fn produce(
    engine: &mut impl Engine,
    seed: u64,
    start: u64,
    report: &mut Day,
) -> Result<(), Error> {
    let weather = 10 + crate::draw(seed, report.index, FARM, 1, 0) % 6;
    let reserve = engine
        .state()
        .goods()
        .reserve(SOURCE)
        .ok_or(Error::Invariant)?;
    report.replenish = SOURCE_CAPACITY
        .checked_sub(reserve)
        .ok_or(Error::Invariant)?
        .min(weather);
    if report.replenish > 0 {
        let plan = plan(engine.state(), FIRM, "rain replenishes the grain source")?;
        goods_only(
            engine,
            plan,
            &[FIRM],
            vec![m::Operation::Replenish {
                source: SOURCE,
                units: report.replenish,
            }],
        )?;
    }
    let demand = report
        .farm
        .demand
        .checked_add(report.town.demand)
        .ok_or(Error::Overflow)?;
    let existing = stock(engine.state(), MILL) + stock(engine.state(), DEPOT);
    let quantity = demand
        .saturating_sub(existing)
        .min(weather)
        .min(reserve + report.replenish)
        .min(report.farm.demand.saturating_mul(2).saturating_add(3))
        .min(balance(engine.state(), FIRM)? / WAGE);
    if quantity == 0 {
        return Ok(());
    }

    let harvest = plan(engine.state(), FIRM, "harvest grain")?;
    let raw = lot(&harvest);
    goods_only(
        engine,
        harvest,
        &[FIRM],
        vec![m::Operation::Extract {
            source: SOURCE,
            to: MILL,
            new_lot: raw,
            units: quantity,
        }],
    )?;
    let process = plan(engine.state(), FIRM, "mill starts work")?;
    let finish = Instant::new(start + 4);
    let job = m::ProductionOrder {
        recipe: RECIPE,
        site: MILL,
        worker: entity(FARM_PERSON),
        runs: quantity,
        inputs: vec![m::Draw {
            lot: raw,
            units: quantity,
        }],
        outputs: vec![lot(&process)],
        finish,
        event: event(&process),
        phase: 1,
    };
    goods_only(
        engine,
        process,
        &[FIRM, FARM_PERSON],
        vec![m::Operation::BeginProduction(Box::new(job))],
    )?;
    if !due(engine, finish)?.automatic_action {
        return Err(Error::Invariant);
    }

    let mut wages = plan(engine.state(), FIRM, "pay mill wages")?;
    wages.economy = simulation::Economy::Direct {
        money: Some(money(
            &wages,
            l::Reason::Wage,
            &[FIRM],
            vec![transfer(FIRM, FARM_HOUSE, quantity * WAGE)],
        )),
        goods: None,
    };
    apply(engine, wages)?;
    report.harvest = quantity;
    report.produced = quantity;
    report.wages = quantity * WAGE;
    Ok(())
}

fn contract(
    engine: &mut impl Engine,
    mut plan: Plan,
    approvals: &[u64],
    action: c::Action,
) -> Result<(), Error> {
    plan.economy = simulation::Economy::Contract(c::Command {
        id: plan.id,
        actor: plan.actor,
        memo: plan.memo.clone(),
        approvers: approvals.iter().map(|&id| entity(id)).collect(),
        action,
    });
    apply(engine, plan)
}

pub(super) fn ship(engine: &mut impl Engine, start: u64, report: &mut Day) -> Result<(), Error> {
    let sim = engine.state();
    report.opening_arrears = sim
        .contracts()
        .obligations()
        .filter(|o| o.due <= Instant::new(start))
        .map(|o| u128::from(o.remaining()))
        .sum();
    let credit_limit = ROAD_CAPACITY * HANDLING;
    let unavailable_credit = report.opening_arrears.min(u128::from(credit_limit));
    let unavailable_credit = u64::try_from(unavailable_credit).map_err(|_| Error::Overflow)?;
    report.port_capacity = (credit_limit - unavailable_credit) / HANDLING;
    let quantity = stock(sim, MILL)
        .saturating_sub(report.farm.demand)
        .min(report.town.demand.saturating_sub(stock(sim, DEPOT)))
        .min(report.port_capacity);
    if quantity == 0 {
        return Ok(());
    }
    let arrival = Instant::new(start + 7);
    let mut remaining = quantity;
    let mut departures = 0;
    while remaining > 0 {
        let sim = engine.state();
        let (parent, available) = food(sim, MILL).next().ok_or(Error::Invariant)?;
        let units = remaining.min(available);
        let shipping = plan(sim, FIRM, "dispatch rations to Saltwharf")?;
        let dispatch = m::Dispatch {
            from: parent,
            to: DEPOT,
            cargo: lot(&shipping),
            units,
            arrival,
            event: event(&shipping),
            phase: 2,
        };
        goods_only(
            engine,
            shipping,
            &[FIRM],
            vec![m::Operation::Dispatch(dispatch)],
        )?;
        remaining -= units;
        departures += 1;
    }
    for _ in 0..departures {
        if !due(engine, arrival)?.automatic_action {
            return Err(Error::Invariant);
        }
    }

    let earned = plan(engine.state(), TREASURY, "unloading services due today")?;
    contract(
        engine,
        earned.clone(),
        &[TREASURY, TOWN_HOUSE],
        c::Action::Open {
            agreement: c::Agreement {
                id: c::AgreementId(earned.id.serial),
                a: entity(TREASURY),
                b: entity(TOWN_HOUSE),
                label: "port handling".into(),
            },
            promises: vec![c::Promise {
                id: c::ObligationId(earned.id.serial),
                debtor: entity(TREASURY),
                creditor: entity(TOWN_HOUSE),
                terms: c::Terms::Money(CURRENCY),
                amount: quantity * HANDLING,
                due: Instant::new(start + DAY),
            }],
        },
    )?;
    report.shipped = quantity;
    report.handling_earned = quantity * HANDLING;
    Ok(())
}

fn purchase(
    engine: &mut impl Engine,
    market: Market,
    buyer: u64,
    quantity: u64,
    ask: u64,
    tax_per_unit: u64,
) -> Result<(u64, u64), Error> {
    let target = quantity.min(balance(engine.state(), buyer)? / ask);
    let mut remaining = target;
    while remaining > 0 {
        let sim = engine.state();
        let Some((parent, available)) = food(sim, market.site).next() else {
            break;
        };
        let units = remaining.min(available);
        let mut sale = plan(sim, buyer, "market rations delivered to household")?;
        let (mut payment, delivery) = Trade {
            id: sale.id,
            actor: sale.actor,
            memo: sale.memo.clone(),
            buyer: account(buyer),
            seller: account(FIRM),
            lot: parent,
            destination: market.pantry,
            new_lot: lot(&sale),
            units,
            unit_price: Money::new(ask),
            money_hold: None,
            goods_hold: None,
            approvers: [buyer, FIRM, market.household]
                .into_iter()
                .map(entity)
                .collect(),
        }
        .intents()
        .map_err(|_| Error::Invariant)?;
        if tax_per_unit != 0 {
            payment.tx.legs = vec![
                transfer(buyer, FIRM, units * (ask - tax_per_unit)),
                transfer(buyer, TREASURY, units * tax_per_unit),
            ];
        }
        sale.economy = simulation::Economy::Direct {
            money: Some(payment),
            goods: Some(delivery),
        };
        apply(engine, sale)?;
        remaining -= units;
    }
    let sold = target - remaining;
    Ok((sold, sold * ask))
}

pub(super) fn clear(
    engine: &mut impl Engine,
    place: u64,
    market_day: &mut MarketDay,
) -> Result<(), Error> {
    let market = local(place);
    market_day.offer = stock(engine.state(), market.site);
    let missing = market_day.demand.saturating_sub(market_day.offer);
    let premium = if missing == 0 {
        0
    } else {
        1 + (u128::from(missing) * 2 / u128::from(market_day.demand)) as u64
    };
    market_day.ask = 3 + market.import_fee + premium;
    let willingness = 6 + u64::from(missing > 0);
    if market_day.ask <= willingness {
        let tax = (market_day.ask / 4).max(1);
        (market_day.private, market_day.household_spent) = purchase(
            engine,
            market,
            market.household,
            market_day.demand,
            market_day.ask,
            tax,
        )?;
        market_day.tax = market_day.private * tax;
    }
    Ok(())
}

pub(super) fn settle_budget(engine: &mut impl Engine, report: &mut Day) -> Result<(), Error> {
    let mut unpaid: Vec<_> = engine
        .state()
        .contracts()
        .obligations()
        .filter(|o| o.remaining() > 0)
        .map(|o| (o.due, o.promise.id, o.remaining()))
        .collect();
    unpaid.sort_unstable();
    for (_, id, remainder) in unpaid {
        let amount = remainder.min(balance(engine.state(), TREASURY)?);
        if amount == 0 {
            break;
        }
        let payment = plan(
            engine.state(),
            TREASURY,
            "pay port handling from tax revenue",
        )?;
        contract(
            engine,
            payment,
            &[TREASURY],
            c::Action::Pay {
                obligation: id,
                from: account(TREASURY),
                to: account(TOWN_HOUSE),
                amount,
                hold: None,
            },
        )?;
        report.handling_paid += amount;
    }
    report.arrears = engine
        .state()
        .contracts()
        .obligations()
        .map(c::Obligation::remaining)
        .sum();
    Ok(())
}

pub(super) fn relief(engine: &mut impl Engine, market_day: &mut MarketDay) -> Result<(), Error> {
    let unmet = market_day.demand.saturating_sub(market_day.private);
    (market_day.relief, market_day.relief_spent) =
        purchase(engine, TOWN_MARKET, TREASURY, unmet, market_day.ask, 0)?;
    Ok(())
}

pub(super) fn consume(
    engine: &mut impl Engine,
    place: u64,
    report: &mut MarketDay,
) -> Result<(), Error> {
    let market = local(place);
    let mut missing = report.demand;
    let mut operations = Vec::new();
    for (from, units) in food(engine.state(), market.pantry) {
        let eaten = missing.min(units);
        if eaten == 0 {
            break;
        }
        operations.push(m::Operation::Consume {
            from,
            units: eaten,
            reason: m::Loss::Consumed,
        });
        missing -= eaten;
    }
    if !operations.is_empty() {
        let meal = plan(
            engine.state(),
            market.household,
            "households consume rations",
        )?;
        goods_only(engine, meal, &[market.household], operations)?;
    }
    report.consumed = report.demand - missing;
    Ok(())
}

pub(super) fn migrate(
    engine: &mut impl Engine,
    farm: &MarketDay,
    town: &MarketDay,
) -> Result<Option<Migration>, Error> {
    for (from, to, origin, destination) in [(FARM, TOWN, farm, town), (TOWN, FARM, town, farm)] {
        let shortage = origin.demand.saturating_sub(origin.consumed);
        if shortage == 0
            || destination.demand == 0
            || u128::from(destination.consumed) * u128::from(origin.demand)
                <= u128::from(origin.consumed) * u128::from(destination.demand)
        {
            continue;
        }
        let available = engine
            .state()
            .world()
            .population()
            .cohort(cohort(from))
            .anonymous;
        let vacant = local(to).housing.saturating_sub(destination.demand);
        let people = shortage.min(vacant).min(available).min(2);
        if people == 0 {
            continue;
        }
        let mut moving = plan(
            engine.state(),
            local(from).household,
            "households migrate after a ration shortfall",
        )?;
        moving
            .structural
            .push(Structural::Demography(population::Change::Migrate {
                from: cohort(from),
                to: cohort(to),
                count: people,
                cause: population::Cause::FoodShortage,
            }));
        apply(engine, moving)?;
        return Ok(Some(Migration {
            from: entity(from),
            to: entity(to),
            people,
        }));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_fill_the_route_from_multiple_stock_lots() {
        let mut sim = opening().unwrap();
        let mut day = Day::default();
        day.farm.demand = 5;
        produce(&mut sim, 42, 0, &mut day).unwrap();
        day.farm.demand = 10;
        produce(&mut sim, 42, 4, &mut day).unwrap();
        assert_eq!(
            food(&sim, MILL).map(|(_, units)| units).collect::<Vec<_>>(),
            [5, 5]
        );

        day.farm.demand = 1;
        day.town.demand = 9;
        ship(&mut sim, 8, &mut day).unwrap();

        assert_eq!(
            (day.shipped, stock(&sim, MILL), stock(&sim, DEPOT)),
            (9, 1, 9)
        );
        assert_eq!(day.handling_earned, 27);
        assert_eq!(sim.agenda().pending_count(), 0);
        sim.audit().unwrap();
    }
}
