//! A two-settlement campaign using the production, transport, market and legal owners.
use crate::entity::EntityId;
use crate::simulation::{self, Mode, Plan, Receipt, Simulation};
use crate::time::Instant;
use crate::{contracts as c, ledger as l, materials as m, population};
mod bootstrap;
#[cfg(any(windows, target_os = "linux"))]
mod durable;
mod market;
mod reconcile;

pub use bootstrap::opening;
#[cfg(any(windows, target_os = "linux"))]
pub use durable::resume_durable_day;
pub use reconcile::{reconcile, Evidence};

const CURRENCY: l::CurrencyId = l::CurrencyId(1);
const RAW: m::ResourceId = m::ResourceId(1);
const FOOD: m::ResourceId = m::ResourceId(2);
const SOURCE: m::SourceId = m::SourceId(1);
const RECIPE: m::RecipeId = m::RecipeId(1);
const FARM: u64 = 3;
const TOWN: u64 = 4;
const FIRM: u64 = 5;
const TREASURY: u64 = 6;
const FARM_HOUSE: u64 = 7;
const TOWN_HOUSE: u64 = 8;
const FARM_PERSON: u64 = 9;
const TOWN_PERSON: u64 = 10;
const MILL: m::ContainerId = m::ContainerId(1);
const DEPOT: m::ContainerId = m::ContainerId(2);
const FARM_PANTRY: m::ContainerId = m::ContainerId(3);
const TOWN_PANTRY: m::ContainerId = m::ContainerId(4);
const INITIAL_MONEY: [u64; 4] = [100, 2, 24, 48];
const INITIAL_POP: [u64; 2] = [6, 8];
const SOURCE_CAPACITY: u64 = 70;
const RAW_MASS: u64 = 1000;
const FOOD_MASS: u64 = 900;
const WAGE: u64 = 2;
const HANDLING: u64 = 3;
const ROAD_CAPACITY: u64 = 10;
pub const DAY: u64 = 16;

#[derive(Debug)]
pub enum Error {
    Setup,
    InvalidClock,
    Overflow,
    Invariant,
    State(simulation::Error),
    #[cfg(any(windows, target_os = "linux"))]
    Durable(crate::wal::Error),
}

impl From<simulation::Error> for Error {
    fn from(value: simulation::Error) -> Self {
        Self::State(value)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarketDay {
    pub demand: u64,
    pub offer: u64,
    pub ask: u64,
    pub private: u64,
    pub relief: u64,
    pub consumed: u64,
    pub household_spent: u64,
    pub relief_spent: u64,
    pub tax: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Migration {
    pub from: EntityId,
    pub to: EntityId,
    pub people: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Day {
    pub index: u64,
    pub first_revision: u64,
    pub last_revision: u64,
    pub replenish: u64,
    pub harvest: u64,
    pub produced: u64,
    pub shipped: u64,
    pub opening_arrears: u128,
    pub port_capacity: u64,
    pub wages: u64,
    pub handling_earned: u64,
    pub handling_paid: u64,
    pub arrears: u64,
    pub farm: MarketDay,
    pub town: MarketDay,
    pub migration: Option<Migration>,
}

pub fn play_day(sim: &mut Simulation, seed: u64) -> Result<Day, Error> {
    day(sim, seed)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn play_durable_day(
    store: &mut crate::wal::DurableSimulation,
    seed: u64,
) -> Result<Day, Error> {
    day(store, seed)
}

trait Engine {
    fn state(&self) -> &Simulation;
    fn execute(&mut self, mode: Mode, plan: Plan) -> Result<Receipt, Error>;
}
impl Engine for Simulation {
    fn state(&self) -> &Simulation {
        self
    }
    fn execute(&mut self, mode: Mode, plan: Plan) -> Result<Receipt, Error> {
        Ok(Simulation::execute(self, self.basis(), mode, plan)?)
    }
}
#[cfg(any(windows, target_os = "linux"))]
impl Engine for crate::wal::DurableSimulation {
    fn state(&self) -> &Simulation {
        self.simulation()
    }
    fn execute(&mut self, mode: Mode, plan: Plan) -> Result<Receipt, Error> {
        crate::wal::DurableSimulation::execute(self, mode, plan).map_err(Error::Durable)
    }
}

fn entity(id: u64) -> EntityId {
    EntityId::from_raw(id).expect("scenario entity")
}
fn account(owner: u64) -> l::AccountId {
    l::AccountId(owner)
}
fn cohort(place: u64) -> population::CohortKey {
    population::CohortKey {
        place: entity(place),
        group: 1,
    }
}
fn people(sim: &Simulation, place: u64) -> Result<u64, Error> {
    u64::try_from(sim.world().population().count_at(entity(place))).map_err(|_| Error::Overflow)
}
fn balance(sim: &Simulation, owner: u64) -> Result<u64, Error> {
    sim.money()
        .available(account(owner))
        .map(|m| m.raw())
        .ok_or(Error::Invariant)
}
fn plan(sim: &Simulation, actor: u64, memo: impl Into<String>) -> Result<Plan, Error> {
    let serial = sim
        .revision_number()
        .checked_add(1)
        .ok_or(Error::Overflow)?;
    Ok(Plan::new(
        l::TxId { source: 71, serial },
        entity(actor),
        memo,
    ))
}
fn lot(plan: &Plan) -> m::LotId {
    m::LotId(plan.id.serial)
}
fn event(plan: &Plan) -> crate::timeline::EventKey {
    crate::timeline::EventKey {
        source: plan.id.source,
        serial: plan.id.serial,
    }
}
fn apply(engine: &mut impl Engine, plan: Plan) -> Result<(), Error> {
    engine.execute(
        Mode::Idle {
            at: engine.state().now(),
        },
        plan,
    )?;
    Ok(())
}
fn goods(plan: &Plan, approvers: &[u64], operations: Vec<m::Operation>) -> m::Transaction {
    m::Transaction {
        id: plan.id,
        actor: plan.actor,
        memo: plan.memo.clone(),
        approvers: approvers.iter().map(|&id| entity(id)).collect(),
        operations,
    }
}
fn money(plan: &Plan, reason: l::Reason, approvers: &[u64], legs: Vec<l::Leg>) -> l::Authorized {
    l::Authorized {
        tx: l::Transaction {
            id: plan.id,
            actor: plan.actor,
            memo: plan.memo.clone(),
            reason,
            legs,
        },
        approvers: approvers.iter().map(|&id| entity(id)).collect(),
    }
}
fn goods_only(
    engine: &mut impl Engine,
    mut plan: Plan,
    approvals: &[u64],
    ops: Vec<m::Operation>,
) -> Result<(), Error> {
    plan.economy = simulation::Economy::Direct {
        money: None,
        goods: Some(goods(&plan, approvals, ops)),
    };
    apply(engine, plan)
}
fn due(engine: &mut impl Engine, until: Instant) -> Result<Receipt, Error> {
    let ticket = engine
        .state()
        .agenda()
        .peek_due(until)
        .map_err(simulation::Error::from)?
        .ok_or(Error::Invariant)?;
    let plan = plan(
        engine.state(),
        FIRM,
        format!("scheduled {:?}", ticket.event().spec.kind),
    )?;
    engine.execute(
        Mode::Event {
            ticket,
            disposition: crate::timeline::Disposition::Stop,
        },
        plan,
    )
}

fn day(engine: &mut impl Engine, seed: u64) -> Result<Day, Error> {
    let start = engine.state().now().seconds();
    if start % DAY != 0 || start > u64::MAX - DAY {
        return Err(Error::InvalidClock);
    }
    let mut result = Day {
        index: start / DAY,
        first_revision: engine
            .state()
            .revision_number()
            .checked_add(1)
            .ok_or(Error::Overflow)?,
        ..Day::default()
    };
    result.farm.demand = people(engine.state(), FARM)?;
    result.town.demand = people(engine.state(), TOWN)?;
    market::produce(engine, seed, start, &mut result)?;
    market::ship(engine, start, &mut result)?;
    market::clear(engine, FARM, &mut result.farm)?;
    market::clear(engine, TOWN, &mut result.town)?;
    market::settle_budget(engine, &mut result)?;
    market::relief(engine, &mut result.town)?;
    market::consume(engine, FARM, &mut result.farm)?;
    market::consume(engine, TOWN, &mut result.town)?;
    result.migration = market::migrate(engine, &result.farm, &result.town)?;
    let plan = plan(
        engine.state(),
        TREASURY,
        format!(
            "day {}: farm rations {}/{}, town rations {}/{}, port capacity {}, opening arrears {}, closing debt {}",
            result.index,
            result.farm.consumed,
            result.farm.demand,
            result.town.consumed,
            result.town.demand,
            result.port_capacity,
            result.opening_arrears,
            result.arrears,
        ),
    )?;
    let receipt = engine.execute(
        Mode::Idle {
            at: Instant::new(start + DAY),
        },
        plan,
    )?;
    result.last_revision = receipt.revision;
    Ok(result)
}
