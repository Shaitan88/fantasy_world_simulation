//! Structural validation for composable transaction intent. Owner preparation remains in Simulation.
use crate::contracts::{self, AgreementId, ObligationId};
use crate::entity::{EntityId, WorldKey};
use crate::ledger::{AccountId, TxId};
use crate::materials::{self, LotId};
use crate::property::ItemId;
use crate::simulation::{
    self, Basis, ComponentBatch, EconomicAction, Economy, IndependentEconomy, Mode, Plan, Prepared,
    QueueIntent, Receipt, SecuredLoan, WatchLink,
};
use crate::time::Instant;
use crate::timeline::{Edit, EventKey};
use crate::world::Structural;
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;

pub const MAX_OPERATIONS: usize = 1024;
pub const MAX_DEPENDENCIES: usize = 4096;
pub const MAX_LOCAL_PORTS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanId {
    pub world: WorldKey,
    pub transaction: TxId,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct OpId(pub u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Local<T> {
    pub plan: PlanId,
    pub producer: OpId,
    pub slot: u16,
    kind: PhantomData<T>,
}

impl<T> Local<T> {
    pub fn new(plan: PlanId, producer: OpId, slot: u16) -> Self {
        Self {
            plan,
            producer,
            slot,
            kind: PhantomData,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reference<T> {
    Existing(T),
    Local(Local<T>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalInput {
    Entity(Local<EntityId>),
    Account(Local<AccountId>),
    Lot(Local<LotId>),
    Item(Local<ItemId>),
    Agreement(Local<AgreementId>),
    Obligation(Local<ObligationId>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Entity,
    Account,
    Lot,
    Item,
    Agreement,
    Obligation,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum WriteKey {
    Entity(EntityId),
    Spawn(u64),
    Event(EventKey),
}

impl LocalInput {
    fn address(self) -> (PlanId, OpId, u16, Kind) {
        fn typed<T>(local: Local<T>, kind: Kind) -> (PlanId, OpId, u16, Kind) {
            (local.plan, local.producer, local.slot, kind)
        }
        match self {
            Self::Entity(local) => typed(local, Kind::Entity),
            Self::Account(local) => typed(local, Kind::Account),
            Self::Lot(local) => typed(local, Kind::Lot),
            Self::Item(local) => typed(local, Kind::Item),
            Self::Agreement(local) => typed(local, Kind::Agreement),
            Self::Obligation(local) => typed(local, Kind::Obligation),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchAt {
    Deadline,
    Inspect(Instant),
}
impl WatchAt {
    fn intent(self, key: EventKey, obligation: ObligationId, phase: u16) -> QueueIntent {
        match self {
            Self::Deadline => QueueIntent::Deadline {
                key,
                obligation,
                phase,
            },
            Self::Inspect(at) => QueueIntent::Inspect {
                key,
                obligation,
                at,
                phase,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    Structural(Structural),
    Components(ComponentBatch),
    Queue(Edit),
    Watch {
        key: EventKey,
        obligation: Reference<ObligationId>,
        phase: u16,
        when: WatchAt,
    },
    Economy(Economy),
    SecuredLoan(SecuredLoan),
}

impl Action {
    fn write_key(&self) -> Option<WriteKey> {
        match self {
            Self::Structural(Structural::Spawn { key, .. }) => Some(WriteKey::Spawn(*key)),
            Self::Structural(
                Structural::Relocate { entity, .. } | Structural::Retire { entity, .. },
            ) => Some(WriteKey::Entity(*entity)),
            Self::Queue(Edit::Schedule(event)) => Some(WriteKey::Event(event.key)),
            Self::Queue(Edit::Cancel(key) | Edit::Reschedule { key, .. })
            | Self::Watch { key, .. } => Some(WriteKey::Event(*key)),
            _ => None,
        }
    }

    /// Output slots are dense and zero-based, in the order declared by the action payload.
    fn declare_outputs(
        &self,
        mut declare: impl FnMut(Kind) -> Result<(), PlanError>,
    ) -> Result<(), PlanError> {
        match self {
            Self::Structural(Structural::Spawn { .. }) => declare(Kind::Entity)?,
            Self::Economy(Economy::Direct {
                goods: Some(goods), ..
            }) => {
                use materials::Operation::*;
                for operation in &goods.operations {
                    match operation {
                        Extract { .. } | Move { .. } | MoveItem { .. } => declare(Kind::Lot)?,
                        Individualize { .. } => {
                            declare(Kind::Lot)?;
                            declare(Kind::Item)?;
                        }
                        Produce { outputs, .. } => {
                            for _ in outputs {
                                declare(Kind::Lot)?;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Self::Economy(Economy::Contract(command))
            | Self::SecuredLoan(SecuredLoan { loan: command, .. }) => match &command.action {
                contracts::Action::Open { promises, .. } => {
                    declare(Kind::Agreement)?;
                    for _ in promises {
                        declare(Kind::Obligation)?;
                    }
                }
                contracts::Action::OpenLoan { .. } => {
                    declare(Kind::Agreement)?;
                    declare(Kind::Obligation)?;
                }
                contracts::Action::Deliver { .. } => declare(Kind::Lot)?,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    fn from_queue(intent: QueueIntent) -> Self {
        match intent {
            QueueIntent::Raw(edit) => Self::Queue(edit),
            QueueIntent::Deadline {
                key,
                obligation,
                phase,
            } => Self::Watch {
                key,
                obligation: Reference::Existing(obligation),
                phase,
                when: WatchAt::Deadline,
            },
            QueueIntent::Inspect {
                key,
                obligation,
                at,
                phase,
            } => Self::Watch {
                key,
                obligation: Reference::Existing(obligation),
                phase,
                when: WatchAt::Inspect(at),
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct Operation {
    pub id: OpId,
    pub dependencies: Vec<OpId>,
    /// Additional typed operands for owner staging. The legacy adapter cannot consume them.
    pub inputs: Vec<LocalInput>,
    pub action: Action,
}

impl Operation {
    pub fn new(id: OpId, action: Action) -> Self {
        Self {
            id,
            dependencies: Vec::new(),
            inputs: Vec::new(),
            action,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CompositePlan {
    pub id: PlanId,
    pub actor: EntityId,
    pub memo: String,
    pub operations: Vec<Operation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanError {
    InvalidHeader,
    OperationLimit,
    DependencyLimit,
    LocalPortLimit,
    InvalidOperation,
    DuplicateOperation(OpId),
    DuplicateDependency(OpId, OpId),
    UnknownDependency(OpId, OpId),
    Cycle,
    ForeignLocal(OpId),
    UnknownOutput(OpId, u16),
    OutputKind(OpId, u16),
    UnorderedLocal(OpId, OpId),
    UnorderedWrite(OpId, OpId),
    UnsupportedLegacy,
    UnsupportedStaging,
}

#[derive(Debug)]
pub struct ValidatedPlan(CompositePlan);

enum LoweredEconomy {
    Standard(Economy),
    Secured(SecuredLoan),
}

impl ValidatedPlan {
    pub fn operations(&self) -> &[Operation] {
        &self.0.operations
    }

    /// The legacy coordinator has its own fixed owner order. Do not silently drop dependencies
    /// or operands that need staged resolution.
    pub fn into_legacy(self) -> Result<Plan, PlanError> {
        self.lower(false).map(|(plan, _)| plan)
    }

    fn lower(self, composite: bool) -> Result<(Plan, Vec<WatchLink>), PlanError> {
        let CompositePlan {
            id,
            actor,
            memo,
            operations,
        } = self.0;
        let mut plan = Plan::new(id.transaction, actor, memo);
        let mut economy: Vec<(OpId, LoweredEconomy)> = Vec::new();
        let mut producers: BTreeMap<OpId, usize> = BTreeMap::new();
        let mut links = Vec::new();
        for operation in operations {
            if let Action::Watch {
                key,
                obligation: Reference::Local(local),
                phase,
                when,
            } = operation.action
            {
                if !composite
                    || !operation.inputs.is_empty()
                    || operation.dependencies != [local.producer]
                {
                    return Err(PlanError::UnsupportedLegacy);
                }
                let Some(&index) = producers.get(&local.producer) else {
                    return Err(PlanError::UnknownOutput(local.producer, local.slot));
                };
                let command = match &economy[index].1 {
                    LoweredEconomy::Standard(Economy::Contract(command)) => command,
                    LoweredEconomy::Secured(bundle) => &bundle.loan,
                    _ => return Err(PlanError::OutputKind(local.producer, local.slot)),
                };
                let output = contracts::created_promise(&command.action, local.slot)
                    .ok_or(PlanError::UnknownOutput(local.producer, local.slot))?;
                plan.queue.push(when.intent(key, output.id, phase));
                links.push(WatchLink {
                    producer: local.producer,
                    watcher: operation.id,
                    slot: local.slot,
                    key,
                });
                continue;
            }
            if let Action::SecuredLoan(bundle) = operation.action {
                if !composite
                    || !operation.inputs.is_empty()
                    || operation.dependencies != [bundle.lien]
                {
                    return Err(PlanError::UnsupportedStaging);
                }
                producers.insert(operation.id, economy.len());
                economy.push((operation.id, LoweredEconomy::Secured(bundle)));
                continue;
            }
            if !operation.dependencies.is_empty() || !operation.inputs.is_empty() {
                return Err(PlanError::UnsupportedLegacy);
            }
            match operation.action {
                Action::Structural(action) => plan.structural.push(action),
                Action::Components(batch) => plan.components.push(batch),
                Action::Queue(edit) => plan.queue.push(QueueIntent::Raw(edit)),
                Action::Watch {
                    key,
                    obligation: Reference::Existing(obligation),
                    phase,
                    when,
                } => {
                    plan.queue.push(when.intent(key, obligation, phase));
                }
                Action::Economy(action) if !matches!(action, Economy::Independent(_)) => {
                    if composite && matches!(action, Economy::Contract(_)) {
                        producers.insert(operation.id, economy.len());
                    }
                    economy.push((operation.id, LoweredEconomy::Standard(action)));
                }
                _ => return Err(PlanError::UnsupportedLegacy),
            }
        }
        match economy.len() {
            0 => {}
            1 => match economy.pop().unwrap().1 {
                LoweredEconomy::Standard(action) => plan.economy = action,
                LoweredEconomy::Secured(_) => return Err(PlanError::UnsupportedStaging),
            },
            _ if composite => {
                economy.sort_unstable_by_key(|(id, _)| *id);
                let actions = economy
                    .into_iter()
                    .map(|(id, action)| {
                        let action = match action {
                            LoweredEconomy::Secured(bundle) => {
                                return Ok((id, EconomicAction::SecuredLoan(bundle)))
                            }
                            LoweredEconomy::Standard(action) => action,
                        };
                        let action = match action {
                            Economy::Direct {
                                money: Some(tx),
                                goods: None,
                            } => EconomicAction::Money(tx),
                            Economy::Direct {
                                money: None,
                                goods: Some(tx),
                            } => EconomicAction::Goods(tx),
                            Economy::Direct {
                                money: Some(money),
                                goods: Some(goods),
                            } => EconomicAction::Exchange { money, goods },
                            Economy::Contract(tx) => EconomicAction::Contract(tx),
                            Economy::None => return Err(PlanError::UnsupportedLegacy),
                            _ => return Err(PlanError::UnsupportedStaging),
                        };
                        Ok((id, action))
                    })
                    .collect::<Result<_, _>>()?;
                plan.economy = Economy::Independent(IndependentEconomy(actions));
            }
            _ => return Err(PlanError::UnsupportedLegacy),
        }
        links.sort_unstable_by_key(|link| link.watcher);
        Ok((plan, links))
    }
}

impl CompositePlan {
    pub fn from_legacy(world: WorldKey, plan: Plan) -> Result<Self, PlanError> {
        let Plan {
            id,
            actor,
            memo,
            structural,
            components,
            queue,
            economy,
        } = plan;
        if matches!(economy, Economy::Independent(_)) {
            return Err(PlanError::UnsupportedLegacy);
        }
        let actions = structural
            .into_iter()
            .map(Action::Structural)
            .chain(components.into_iter().map(Action::Components))
            .chain(queue.into_iter().map(Action::from_queue))
            .chain((economy != Economy::None).then_some(Action::Economy(economy)));
        let mut operations = Vec::new();
        for action in actions {
            if operations.len() == MAX_OPERATIONS {
                return Err(PlanError::OperationLimit);
            }
            operations.push(Operation::new(OpId((operations.len() + 1) as u32), action));
        }
        Ok(Self {
            id: PlanId {
                world,
                transaction: id,
            },
            actor,
            memo,
            operations,
        })
    }

    pub fn validate(mut self) -> Result<ValidatedPlan, PlanError> {
        if self.id.transaction.source == 0
            || self.id.transaction.serial == 0
            || self.memo.trim().is_empty()
            || self.memo.len() > 256
        {
            return Err(PlanError::InvalidHeader);
        }
        if self.operations.len() > MAX_OPERATIONS {
            return Err(PlanError::OperationLimit);
        }
        self.operations
            .sort_unstable_by_key(|operation| operation.id);
        let mut index = BTreeMap::new();
        let mut remaining_edges = MAX_DEPENDENCIES;
        let mut remaining_ports = MAX_LOCAL_PORTS;
        let mut outputs = Vec::with_capacity(self.operations.len());
        for (i, operation) in self.operations.iter_mut().enumerate() {
            if operation.id.0 == 0 {
                return Err(PlanError::InvalidOperation);
            }
            if index.insert(operation.id, i).is_some() {
                return Err(PlanError::DuplicateOperation(operation.id));
            }
            remaining_edges = remaining_edges
                .checked_sub(operation.dependencies.len())
                .ok_or(PlanError::DependencyLimit)?;
            remaining_ports = remaining_ports
                .checked_sub(operation.inputs.len())
                .ok_or(PlanError::LocalPortLimit)?;
            if matches!(
                operation.action,
                Action::Watch {
                    obligation: Reference::Local(_),
                    ..
                }
            ) {
                remaining_ports = remaining_ports
                    .checked_sub(1)
                    .ok_or(PlanError::LocalPortLimit)?;
            }
            operation.dependencies.sort_unstable();
            if let Some(pair) = operation
                .dependencies
                .windows(2)
                .find(|pair| pair[0] == pair[1])
            {
                return Err(PlanError::DuplicateDependency(operation.id, pair[0]));
            }
            let mut kinds = Vec::new();
            operation.action.declare_outputs(|kind| {
                remaining_ports = remaining_ports
                    .checked_sub(1)
                    .ok_or(PlanError::LocalPortLimit)?;
                kinds.push(kind);
                Ok(())
            })?;
            outputs.push(kinds);
        }

        let count = self.operations.len();
        let mut parents = vec![Vec::new(); count];
        let mut children = vec![Vec::new(); count];
        let mut indegree = vec![0; count];
        for (i, operation) in self.operations.iter().enumerate() {
            for dependency in &operation.dependencies {
                let &parent = index
                    .get(dependency)
                    .ok_or(PlanError::UnknownDependency(operation.id, *dependency))?;
                parents[i].push(parent);
                children[parent].push(i);
                indegree[i] += 1;
            }
        }
        // Indices already follow OpId, so pop_first selects the smallest ready operation.
        let mut ready: BTreeSet<_> = (0..count).filter(|&i| indegree[i] == 0).collect();
        let mut order = Vec::with_capacity(count);
        while let Some(i) = ready.pop_first() {
            order.push(i);
            for &child in &children[i] {
                indegree[child] -= 1;
                if indegree[child] == 0 {
                    ready.insert(child);
                }
            }
        }
        if order.len() != count {
            return Err(PlanError::Cycle);
        }

        // At most 1024 operations. A dense bit set bounds transitive checks even on wide DAGs.
        let mut ancestors = vec![[0u64; MAX_OPERATIONS / 64]; count];
        let mut last_writer = BTreeMap::new();
        for &i in &order {
            for &parent in &parents[i] {
                let inherited = ancestors[parent];
                for (word, bits) in ancestors[i].iter_mut().zip(inherited) {
                    *word |= bits;
                }
                ancestors[i][parent / 64] |= 1 << (parent % 64);
            }
            let operation = &self.operations[i];
            let is_ancestor = |parent: usize| ancestors[i][parent / 64] & (1 << (parent % 64)) != 0;
            if let Some(key) = operation.action.write_key() {
                if let Some(previous) = last_writer.insert(key, i) {
                    if !is_ancestor(previous) {
                        return Err(PlanError::UnorderedWrite(
                            operation.id,
                            self.operations[previous].id,
                        ));
                    }
                }
            }
            let watch = match operation.action {
                Action::Watch {
                    obligation: Reference::Local(local),
                    ..
                } => Some(LocalInput::Obligation(local)),
                _ => None,
            };
            for input in operation.inputs.iter().copied().chain(watch) {
                let (scope, producer, slot, kind) = input.address();
                if scope != self.id {
                    return Err(PlanError::ForeignLocal(operation.id));
                }
                let parent = index
                    .get(&producer)
                    .copied()
                    .ok_or(PlanError::UnknownOutput(producer, slot))?;
                let output = outputs[parent]
                    .get(usize::from(slot))
                    .ok_or(PlanError::UnknownOutput(producer, slot))?;
                if *output != kind {
                    return Err(PlanError::OutputKind(producer, slot));
                }
                if !is_ancestor(parent) {
                    return Err(PlanError::UnorderedLocal(operation.id, producer));
                }
            }
        }
        let mut positions = vec![0; count];
        for (position, i) in order.into_iter().enumerate() {
            positions[i] = position;
        }
        self.operations
            .sort_unstable_by_key(|operation| positions[index[&operation.id]]);
        Ok(ValidatedPlan(self))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecuteError {
    Plan(PlanError),
    Simulation(simulation::Error),
}

impl simulation::Simulation {
    /// Validates and stages a legacy-representable or independent mixed plan.
    pub fn prepare_composite(
        &self,
        basis: Basis,
        mode: Mode,
        plan: CompositePlan,
    ) -> Result<Prepared, ExecuteError> {
        if plan.id.world != self.key() {
            return Err(ExecuteError::Simulation(simulation::Error::WorldMismatch));
        }
        let (plan, links) = plan
            .validate()
            .and_then(|validated| validated.lower(true))
            .map_err(ExecuteError::Plan)?;
        self.prepare_linked(basis, mode, plan, links)
            .map_err(ExecuteError::Simulation)
    }

    pub fn execute_composite(
        &mut self,
        basis: Basis,
        mode: Mode,
        plan: CompositePlan,
    ) -> Result<Receipt, ExecuteError> {
        let prepared = self.prepare_composite(basis, mode, plan)?;
        self.commit(prepared).map_err(ExecuteError::Simulation)
    }
}
