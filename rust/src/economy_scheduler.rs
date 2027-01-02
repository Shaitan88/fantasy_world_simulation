//! Read-only economic projections and deterministic intent scheduling.
use crate::composite::{CompositePlan, ExecuteError};
use crate::entity::{EntityId, WorldKey};
use crate::holds::{Reservation, ReservationId};
use crate::profile::{self, Phase, Profiler};
use crate::scheduler::{Pool, ScheduleError, TaskId, Worker};
use crate::simulation::{Basis, Economy, Mode, Plan, Prepared, Receipt, Simulation};
use crate::time::Instant;
use crate::timeline::{Event, EventKey};
use crate::units::Money;
use crate::world::Presence;
use crate::{contracts as c, ledger as l, materials as m, property as p};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const MAX_TASKS: usize = 65_536;
pub const MAX_ROWS_PER_TASK: usize = 256;
const MAX_WAVE_TASKS: usize = 256;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Key {
    Account(l::AccountId),
    MoneyHold(ReservationId),
    Lot(m::LotId),
    GoodsHold(ReservationId),
    Container(m::ContainerId),
    IncomingCapacity(m::ContainerId),
    Asset(p::AssetId),
    Obligation(c::ObligationId),
    Place(EntityId),
    Event(EventKey),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Row {
    Account(l::Account, Money, Money),
    MoneyHold(Reservation<l::AccountId>),
    Lot(m::Lot, u64),
    GoodsHold(Reservation<m::LotId>),
    Container(m::Container, m::Load),
    IncomingCapacity(m::Load),
    Asset(p::Asset),
    Obligation(c::Obligation),
    Place(Presence),
    Event(Event),
}

impl Key {
    fn read(self, sim: &Simulation) -> Option<Row> {
        let money = sim.money();
        let goods = sim.goods();
        Some(match self {
            Self::Account(id) => Row::Account(
                money.account_definition(id)?,
                money.balance(id)?,
                money.available(id)?,
            ),
            Self::MoneyHold(id) => Row::MoneyHold(money.reservation(id)?),
            Self::Lot(id) => Row::Lot(*goods.lot(id)?, goods.available(id)?),
            Self::GoodsHold(id) => Row::GoodsHold(goods.reservation(id)?),
            Self::Container(id) => Row::Container(goods.container_definition(id)?, goods.load(id)?),
            Self::IncomingCapacity(id) => Row::IncomingCapacity(goods.incoming_load(id)?),
            Self::Asset(id) => Row::Asset(goods.asset(id)?.clone()),
            Self::Obligation(id) => Row::Obligation(sim.contracts().obligation(id)?.clone()),
            Self::Place(id) => Row::Place(sim.world().presence(id).ok()?),
            Self::Event(id) => Row::Event(*sim.agenda().get(id)?),
        })
    }
}

/// A missing row is distinct from a key that was never declared.
pub struct Projection {
    world: WorldKey,
    now: Instant,
    rows: BTreeMap<Key, Option<Row>>,
}

impl Projection {
    pub fn world(&self) -> WorldKey {
        self.world
    }
    pub fn now(&self) -> Instant {
        self.now
    }
    pub fn row(&self, key: Key) -> Option<Option<&Row>> {
        self.rows.get(&key).map(Option::as_ref)
    }
    fn capture(sim: &Simulation, access: &Access) -> Self {
        let rows = access
            .reads
            .union(&access.writes)
            .map(|&key| (key, key.read(sim)))
            .collect();
        Self {
            world: sim.key(),
            now: sim.now(),
            rows,
        }
    }
    fn still_current(&self, sim: &Simulation) -> bool {
        self.now == sim.now() && self.rows.iter().all(|(&key, row)| key.read(sim) == *row)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Access {
    pub reads: BTreeSet<Key>,
    pub writes: BTreeSet<Key>,
    /// Required for composite plans and operations with owner-wide effects.
    pub exclusive: bool,
}

pub enum Intent {
    Direct(Box<Plan>),
    Composite(CompositePlan),
}

pub type Handler = Worker<Projection, Option<Intent>>;

pub struct Task {
    pub id: TaskId,
    pub phase: u16,
    /// Prerequisites must precede this task in (phase, id) order.
    pub after: Vec<TaskId>,
    pub access: Access,
    pub handler: Handler,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Outcome {
    Committed(Box<Receipt>),
    Cancelled,
    SkippedDependency,
    StaleProjection,
    Rejected(ExecuteError),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Trace {
    pub wave: usize,
    pub id: TaskId,
    pub outcome: Outcome,
}

#[derive(Debug)]
pub enum Error {
    InvalidTask(TaskId),
    InvalidDependency(TaskId, TaskId),
    DuplicateTask(TaskId),
    TaskLimit,
    StaleBasis,
    Scope(TaskId),
    Worker(ScheduleError),
    Commit(crate::simulation::Error),
    #[cfg(any(windows, target_os = "linux"))]
    Durable(crate::wal::Error),
}

#[derive(Debug)]
pub struct Failure {
    /// Earlier waves and any confirmed commits before an ambiguous durable error.
    pub completed: Vec<Trace>,
    pub error: Error,
}

pub struct Scheduler {
    pool: Pool<Projection, Option<Intent>>,
}

impl Scheduler {
    pub fn new(workers: usize) -> Result<Self, ScheduleError> {
        Ok(Self {
            pool: Pool::new(workers)?,
        })
    }

    pub fn run(
        &mut self,
        sim: &mut Simulation,
        basis: Basis,
        tasks: &[Task],
    ) -> Result<Vec<Trace>, Failure> {
        self.run_inner(sim, basis, tasks, None)
    }

    pub fn run_profiled(
        &mut self,
        sim: &mut Simulation,
        basis: Basis,
        tasks: &[Task],
        meter: &mut Profiler,
    ) -> Result<Vec<Trace>, Failure> {
        self.run_inner(sim, basis, tasks, Some(meter))
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub fn run_durable(
        &mut self,
        store: &mut crate::wal::DurableSimulation,
        basis: Basis,
        tasks: &[Task],
    ) -> Result<Vec<Trace>, Failure> {
        store.ensure_writable().map_err(|error| Failure {
            completed: vec![],
            error: Error::Durable(error),
        })?;
        self.run_inner(store, basis, tasks, None)
    }

    fn run_inner(
        &mut self,
        target: &mut impl Target,
        basis: Basis,
        tasks: &[Task],
        mut meter: Option<&mut Profiler>,
    ) -> Result<Vec<Trace>, Failure> {
        let early = |error| Failure {
            completed: vec![],
            error,
        };
        if basis != target.state().basis() {
            return Err(early(Error::StaleBasis));
        }
        let waves =
            profile::measure(&mut meter, Phase::PlanWaves, || plan_waves(tasks)).map_err(early)?;
        let mut completed = Vec::with_capacity(tasks.len());
        let mut committed = BTreeSet::new();
        for (index, wave) in waves.into_iter().enumerate() {
            if let Err(error) = self.run_wave(
                target,
                index,
                wave,
                &mut committed,
                &mut completed,
                &mut meter,
            ) {
                return Err(Failure { completed, error });
            }
        }
        Ok(completed)
    }

    fn run_wave(
        &mut self,
        target: &mut impl Target,
        index: usize,
        wave: Vec<&Task>,
        committed: &mut BTreeSet<TaskId>,
        completed: &mut Vec<Trace>,
        meter: &mut Option<&mut Profiler>,
    ) -> Result<(), Error> {
        let jobs: Vec<_> = profile::measure(meter, Phase::Projection, || {
            wave.iter()
                .filter(|t| t.after.iter().all(|id| committed.contains(id)))
                .map(|t| {
                    (
                        t.id,
                        Arc::new(Projection::capture(target.state(), &t.access)),
                        Arc::clone(&t.handler),
                    )
                })
                .collect()
        });
        if let Some(p) = meter.as_deref_mut() {
            p.jobs = p.jobs.saturating_add(jobs.len() as u64);
            let rows = jobs.iter().map(|(_, view, _)| view.rows.len() as u64).sum();
            p.projected_rows = p.projected_rows.saturating_add(rows);
        }
        let mut intents = self
            .pool
            .execute(
                &jobs,
                |intent| usize::from(intent.is_some()),
                meter.as_deref_mut(),
            )
            .map_err(Error::Worker)?;
        let projections: BTreeMap<_, _> =
            jobs.into_iter().map(|(id, view, _)| (id, view)).collect();
        for task in &wave {
            if let Some(Some(intent)) = intents.get(&task.id) {
                if !scope::permits(target.state(), &task.access, intent) {
                    return Err(Error::Scope(task.id));
                }
            }
        }
        let mut changed = false;
        for task in wave {
            let outcome = match intents.remove(&task.id) {
                None => Outcome::SkippedDependency,
                Some(None) => Outcome::Cancelled,
                Some(Some(_))
                    if changed && !projections[&task.id].still_current(target.state()) =>
                {
                    Outcome::StaleProjection
                }
                Some(Some(intent)) => {
                    let opening = target.state();
                    let mode = Mode::Idle { at: opening.now() };
                    let result =
                        profile::measure(meter, Phase::PrepareTransaction, || match intent {
                            Intent::Direct(plan) => opening
                                .prepare(opening.basis(), mode, *plan)
                                .map_err(ExecuteError::Simulation),
                            Intent::Composite(plan) => {
                                opening.prepare_composite(opening.basis(), mode, plan)
                            }
                        });
                    match result {
                        Err(error) => {
                            if let Some(p) = meter.as_deref_mut() {
                                p.rejected_transactions = p.rejected_transactions.saturating_add(1);
                            }
                            Outcome::Rejected(error)
                        }
                        Ok(prepared) => {
                            let receipt =
                                profile::measure(meter, Phase::CommitTransaction, || {
                                    target.apply(prepared)
                                })?;
                            if let Some(p) = meter.as_deref_mut() {
                                p.accepted_transactions = p.accepted_transactions.saturating_add(1);
                            }
                            changed = true;
                            committed.insert(task.id);
                            Outcome::Committed(Box::new(receipt))
                        }
                    }
                }
            };
            completed.push(Trace {
                wave: index,
                id: task.id,
                outcome,
            });
        }
        Ok(())
    }
}

trait Target {
    fn state(&self) -> &Simulation;
    fn apply(&mut self, prepared: Prepared) -> Result<Receipt, Error>;
}
impl Target for Simulation {
    fn state(&self) -> &Simulation {
        self
    }
    fn apply(&mut self, prepared: Prepared) -> Result<Receipt, Error> {
        self.commit(prepared).map_err(Error::Commit)
    }
}
#[cfg(any(windows, target_os = "linux"))]
impl Target for crate::wal::DurableSimulation {
    fn state(&self) -> &Simulation {
        self.simulation()
    }
    fn apply(&mut self, prepared: Prepared) -> Result<Receipt, Error> {
        self.commit(prepared).map_err(Error::Durable)
    }
}

fn plan_waves(tasks: &[Task]) -> Result<Vec<Vec<&Task>>, Error> {
    if tasks.len() > MAX_TASKS {
        return Err(Error::TaskLimit);
    }
    let mut order = BTreeMap::new();
    for task in tasks {
        if task.id.0 == 0
            || task.access.reads.len() + task.access.writes.len() > MAX_ROWS_PER_TASK
            || task.after.len() > MAX_ROWS_PER_TASK
        {
            return Err(Error::InvalidTask(task.id));
        }
        if order.insert(task.id, (task.phase, task.id)).is_some() {
            return Err(Error::DuplicateTask(task.id));
        }
    }
    let mut sorted: Vec<_> = tasks.iter().collect();
    sorted.sort_unstable_by_key(|t| order[&t.id]);
    let mut waves = Vec::new();
    let mut wave: Vec<&Task> = Vec::new();
    let mut reads = BTreeSet::new();
    let mut writes = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for task in sorted {
        let key = order[&task.id];
        for id in &task.after {
            if !matches!(order.get(id), Some(&prior) if prior < key) {
                return Err(Error::InvalidDependency(task.id, *id));
            }
        }
        if wave.len() == MAX_WAVE_TASKS
            || wave
                .first()
                .is_some_and(|first| first.phase != task.phase || first.access.exclusive)
            || (!wave.is_empty() && task.access.exclusive)
            || !reads.is_disjoint(&task.access.writes)
            || !writes.is_disjoint(&task.access.reads)
            || !writes.is_disjoint(&task.access.writes)
            || task.after.iter().any(|id| ids.contains(id))
        {
            waves.push(std::mem::take(&mut wave));
            reads.clear();
            writes.clear();
            ids.clear();
        }
        reads.extend(&task.access.reads);
        writes.extend(&task.access.writes);
        ids.insert(task.id);
        wave.push(task);
    }
    if !wave.is_empty() {
        waves.push(wave);
    }
    Ok(waves)
}

mod scope;
