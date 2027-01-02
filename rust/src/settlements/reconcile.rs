use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evidence {
    /// Mill, treasury, farm household, town household.
    pub balances: [u64; 4],
    pub supply: u128,
    /// Merefield, Saltwharf.
    pub people: [u64; 2],
    pub source_units: u64,
    pub stock_mass_g: u128,
    pub loss_mass_g: u128,
    pub introduced_mass_g: u128,
    pub unpaid_handling: u128,
}

/// Independently reconstruct the end-of-day accounts and stocks from opening values and daily flows.
pub fn reconcile(sim: &Simulation, days: &[Day]) -> Result<Evidence, Error> {
    sim.audit()?;
    let mut cash = INITIAL_MONEY.map(i128::from);
    let mut residents = INITIAL_POP.map(i128::from);
    let mut source = i128::from(SOURCE_CAPACITY);
    let mut input_units = u128::from(SOURCE_CAPACITY);
    let mut loss = 0u128;
    let mut handling = 0i128;
    let mut revision = 1u64; // The opening commit names two people without changing the headcount.
    let mut food = [0i128; 2];
    for (index, d) in days.iter().enumerate() {
        if d.index != index as u64
            || revision.checked_add(1) != Some(d.first_revision)
            || d.last_revision < d.first_revision
            || d.harvest != d.produced
        {
            return Err(Error::Invariant);
        }
        let credit_limit = i128::from(ROAD_CAPACITY) * i128::from(HANDLING);
        let capacity = (credit_limit - handling).max(0) / i128::from(HANDLING);
        let expected_shipment = (food[0] + i128::from(d.produced) - residents[0])
            .max(0)
            .min((residents[1] - food[1]).max(0))
            .min(capacity);
        if u128::try_from(handling) != Ok(d.opening_arrears)
            || capacity != i128::from(d.port_capacity)
            || expected_shipment != i128::from(d.shipped)
            || i128::from(d.shipped) * i128::from(HANDLING) != i128::from(d.handling_earned)
        {
            return Err(Error::Invariant);
        }
        revision = d.last_revision;
        let wages = i128::from(d.wages);
        let paid = i128::from(d.handling_paid);
        cash[0] -= wages;
        cash[2] += wages;
        cash[1] -= paid;
        cash[3] += paid;
        handling += i128::from(d.handling_earned) - paid;
        if handling != i128::from(d.arrears) {
            return Err(Error::Invariant);
        }

        food[0] += i128::from(d.produced) - i128::from(d.shipped);
        food[1] += i128::from(d.shipped);
        input_units += u128::from(d.replenish);
        source += i128::from(d.replenish) - i128::from(d.harvest);
        loss += u128::from(d.produced) * u128::from(RAW_MASS - FOOD_MASS);
        for (i, m) in [&d.farm, &d.town].into_iter().enumerate() {
            if i128::from(m.demand) != residents[i]
                || food[i] != i128::from(m.offer)
                || m.private.checked_add(m.relief) != Some(m.consumed)
                || m.consumed > m.demand
                || u128::from(m.private) * u128::from(m.ask) != u128::from(m.household_spent)
                || u128::from(m.relief) * u128::from(m.ask) != u128::from(m.relief_spent)
                || u128::from(m.private) * u128::from((m.ask / 4).max(1)) != u128::from(m.tax)
            {
                return Err(Error::Invariant);
            }
            cash[i + 2] -= i128::from(m.household_spent);
            cash[1] += i128::from(m.tax) - i128::from(m.relief_spent);
            cash[0] +=
                i128::from(m.household_spent) + i128::from(m.relief_spent) - i128::from(m.tax);
            food[i] -= i128::from(m.consumed);
            if food[i] < 0 {
                return Err(Error::Invariant);
            }
            loss += u128::from(m.consumed) * u128::from(FOOD_MASS);
        }
        if let Some(migration) = d.migration {
            let from = match migration.from.raw() {
                FARM => 0,
                TOWN => 1,
                _ => return Err(Error::Invariant),
            };
            let to = 1 - from;
            let target = [FARM, TOWN][to];
            let moved = i128::from(migration.people);
            if migration.to != entity(target) || moved == 0 {
                return Err(Error::Invariant);
            }
            residents[from] -= moved;
            residents[to] += moved;
            if residents[from] < 1 {
                return Err(Error::Invariant);
            }
        }
        if cash.iter().any(|&value| value < 0) || source < 0 {
            return Err(Error::Invariant);
        }
    }

    let actual_cash = [
        balance(sim, FIRM)?,
        balance(sim, TREASURY)?,
        balance(sim, FARM_HOUSE)?,
        balance(sim, TOWN_HOUSE)?,
    ];
    let actual_people = [people(sim, FARM)?, people(sim, TOWN)?];
    let supply = INITIAL_MONEY.into_iter().map(u128::from).sum::<u128>();
    let actual_source = sim.goods().reserve(SOURCE).ok_or(Error::Invariant)?;
    let named: Vec<_> = sim.world().population().named().collect();
    let mut actual_food = [0u128; 2];
    for lot in sim.goods().lots() {
        match (lot.resource, lot.container) {
            (FOOD, MILL) => actual_food[0] += u128::from(lot.units),
            (FOOD, DEPOT) => actual_food[1] += u128::from(lot.units),
            _ => return Err(Error::Invariant),
        }
    }
    let stock_mass_g = actual_food.into_iter().sum::<u128>() * u128::from(FOOD_MASS);
    let input_mass_g = input_units * u128::from(RAW_MASS);
    let actual_handling = sim
        .contracts()
        .obligations()
        .map(|o| u128::from(o.remaining()))
        .sum::<u128>();

    if cash != actual_cash.map(i128::from)
        || sim.money().supply(CURRENCY) != Some(supply)
        || residents != actual_people.map(i128::from)
        || sim.world().population().total() != INITIAL_POP.into_iter().map(u128::from).sum::<u128>()
        || named
            != [
                (entity(FARM_PERSON), cohort(FARM)),
                (entity(TOWN_PERSON), cohort(TOWN)),
            ]
        || i128::from(actual_source) != source
        || food.map(|n| n as u128) != actual_food
        || sim.goods().lost_mass() != loss
        || input_mass_g != u128::from(actual_source) * u128::from(RAW_MASS) + stock_mass_g + loss
        || u128::try_from(handling) != Ok(actual_handling)
        || sim.agenda().pending_count() != 0
        || Some(sim.now().seconds()) != (days.len() as u64).checked_mul(DAY)
        || sim.revision_number() != revision
    {
        return Err(Error::Invariant);
    }

    Ok(Evidence {
        balances: actual_cash,
        supply,
        people: actual_people,
        source_units: actual_source,
        stock_mass_g,
        loss_mass_g: loss,
        introduced_mass_g: input_mass_g,
        unpaid_handling: actual_handling,
    })
}
