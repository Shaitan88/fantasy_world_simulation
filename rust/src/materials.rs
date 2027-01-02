//! Material custody and physical transformation, separate from money/property rights.
//! All quantities are integer quanta, all mass/volume in grams/millilitres.
use crate::entity::{EntityId, WorldKey};
use crate::holds::{self, Book, Conditions, Expiry, HoldError, Reservation, ReservationId};
use crate::ledger::TxId;
use crate::property::{self, Asset, AssetId, AssetKind, ItemData, ItemId, PropertyError, Title};
use crate::time::Instant;
use crate::timeline::EventKey;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ResourceId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ContainerId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct LotId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct SourceId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct RecipeId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unit {
    Count,
    Mass,
    Volume,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resource {
    pub id: ResourceId,
    pub key: String,
    pub unit: Unit,
    pub quantum: String,
    pub mass_g: u64,
    pub volume_ml: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Container {
    pub id: ContainerId,
    pub place: EntityId,
    pub controller: EntityId,
    pub max_mass_g: u128,
    pub max_volume_ml: u128,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Load {
    pub mass_g: u128,
    pub volume_ml: u128,
}
impl Load {
    fn add(self, other: Self) -> Result<Self, Error> {
        Ok(Self {
            mass_g: self
                .mass_g
                .checked_add(other.mass_g)
                .ok_or(Error::Overflow)?,
            volume_ml: self
                .volume_ml
                .checked_add(other.volume_ml)
                .ok_or(Error::Overflow)?,
        })
    }
    fn sub(self, other: Self) -> Result<Self, Error> {
        Ok(Self {
            mass_g: self
                .mass_g
                .checked_sub(other.mass_g)
                .ok_or(Error::InsufficientStock)?,
            volume_ml: self
                .volume_ml
                .checked_sub(other.volume_ml)
                .ok_or(Error::InsufficientStock)?,
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Source {
    pub id: SourceId,
    pub resource: ResourceId,
    pub place: EntityId,
    pub controller: EntityId,
    pub initial: u64,
    pub quality: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Quantity {
    pub resource: ResourceId,
    pub units: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Recipe {
    pub id: RecipeId,
    pub key: String,
    pub inputs: Vec<Quantity>,
    pub outputs: Vec<Quantity>,
    pub loss_mass_g: u128,
    pub quality_ceiling: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Extracted { source: SourceId, transaction: TxId },
    Crafted { recipe: RecipeId, transaction: TxId },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lot {
    pub id: LotId,
    pub resource: ResourceId,
    pub container: ContainerId,
    pub units: u64,
    pub quality: u16,
    pub born_at: Instant,
    pub created_at: Instant,
    pub origin: Origin,
    pub parent: Option<LotId>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Draw {
    pub lot: LotId,
    pub units: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Loss {
    Consumed,
    Decay,
    Destroyed,
    Spilled,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BrokenHold {
    pub id: ReservationId,
    pub units: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WarehouseChange {
    Open(Container),
    Controller {
        warehouse: ContainerId,
        next: EntityId,
    },
    Close(ContainerId),
    Nominate {
        warehouse: ContainerId,
        successor: Option<EntityId>,
    },
    Succeed {
        warehouse: ContainerId,
        former: EntityId,
    },
    Relocate {
        warehouse: ContainerId,
        place: EntityId,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Dispatch {
    pub from: LotId,
    pub to: ContainerId,
    pub cargo: LotId,
    pub units: u64,
    pub arrival: Instant,
    pub event: EventKey,
    pub phase: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Transit {
    pub cargo: Lot,
    pub origin: ContainerId,
    pub arrival: Instant,
    pub event: EventKey,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductionOrder {
    pub recipe: RecipeId,
    pub site: ContainerId,
    pub worker: EntityId,
    pub runs: u64,
    pub inputs: Vec<Draw>,
    pub outputs: Vec<LotId>,
    pub finish: Instant,
    pub event: EventKey,
    pub phase: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkInProgress {
    pub id: TxId,
    pub order: ProductionOrder,
    pub started: Instant,
    pub input_mass: u128,
    pub output: Vec<Lot>,
    pub loss_mass: u128,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Operation {
    HoldUntil {
        lot: LotId,
        id: ReservationId,
        units: u64,
        expiry: Expiry,
    },
    ExpireHold {
        id: ReservationId,
    },
    RegisterResource(Resource),
    RegisterSource(Source),
    RegisterRecipe(Box<Recipe>),
    Replenish {
        source: SourceId,
        units: u64,
    },
    DelayTransit {
        cargo: LotId,
        arrival: Instant,
    },
    TransitLoss {
        cargo: LotId,
        units: u64,
        reason: Loss,
    },
    BeginProduction(Box<ProductionOrder>),
    FinishProduction {
        order: TxId,
    },
    Warehouse(WarehouseChange),
    Dispatch(Dispatch),
    Arrive {
        cargo: LotId,
    },
    Extract {
        source: SourceId,
        to: ContainerId,
        new_lot: LotId,
        units: u64,
    },
    Move {
        from: LotId,
        to: ContainerId,
        new_lot: LotId,
        units: u64,
    },
    Consume {
        from: LotId,
        units: u64,
        reason: Loss,
    },
    Hold {
        lot: LotId,
        id: ReservationId,
        units: u64,
    },
    Release {
        id: ReservationId,
        units: u64,
    },
    Claim {
        id: ReservationId,
        units: u64,
    },
    Individualize {
        from: LotId,
        new_lot: LotId,
        item: ItemId,
        label: String,
        owner: EntityId,
        maker: Option<EntityId>,
    },
    MoveItem {
        item: ItemId,
        to: ContainerId,
        new_lot: LotId,
        new_owner: Option<EntityId>,
    },
    DestroyItem {
        item: ItemId,
        reason: Loss,
    },
    ForcedLoss {
        from: LotId,
        units: u64,
        reason: Loss,
        broken: Vec<BrokenHold>,
    },
    Property(property::Action),
    Produce {
        recipe: RecipeId,
        at: ContainerId,
        runs: u64,
        inputs: Vec<Draw>,
        outputs: Vec<LotId>,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transaction {
    pub id: TxId,
    pub actor: EntityId,
    pub memo: String,
    pub operations: Vec<Operation>,
    pub approvers: BTreeSet<EntityId>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalBatch {
    pub revision: u64,
    pub at: Instant,
    pub joint: bool,
    pub contract: bool,
    pub transactions: Vec<Transaction>,
    pub draws: BTreeMap<LotId, u64>,
    pub extraction: BTreeMap<SourceId, u64>,
    pub created: Vec<Lot>,
    pub loss_mass_g: u128,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidId,
    InvalidDefinition,
    WarehouseInUse,
    WorkerBusy,
    UnknownWork,
    SourceCapacity,
    UnknownCargo,
    ArrivalTime,
    DuplicateDefinition,
    UnknownResource,
    UnknownContainer,
    UnknownSource,
    UnknownLot,
    UnknownRecipe,
    InvalidTransaction,
    DuplicateTransaction,
    DuplicateLot,
    EmptyBatch,
    ZeroAmount,
    Unauthorized,
    WrongLocation,
    SameContainer,
    InsufficientStock,
    InsufficientReserve,
    Capacity,
    RecipeMismatch,
    MassMismatch,
    Overflow,
    Past,
    ForeignBasis,
    StaleBasis,
    Invariant,
    Reservation(HoldError),
    Property(PropertyError),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Basis {
    instance: u64,
    revision: u64,
}
impl Basis {
    pub fn revision(self) -> u64 {
        self.revision
    }
}
#[derive(Clone, Debug)]
pub struct View {
    pub world: WorldKey,
    pub at: Instant,
    basis: Basis,
    pub resources: BTreeMap<ResourceId, Resource>,
    pub containers: BTreeMap<ContainerId, (Container, Load)>,
    pub sources: BTreeMap<SourceId, (Source, u64)>,
    pub recipes: BTreeMap<RecipeId, Recipe>,
    pub lots: BTreeMap<LotId, Lot>,
    pub reservations: Vec<Reservation<LotId>>,
    pub assets: Vec<Asset>,
}
impl View {
    pub fn basis(&self) -> Basis {
        self.basis
    }
}
#[derive(Debug)]
pub struct Prepared {
    basis: Basis,
    batch: JournalBatch,
    remaining_lots: BTreeMap<LotId, u64>,
    remaining_sources: BTreeMap<SourceId, u64>,
    loads: BTreeMap<ContainerId, Load>,
    total_loss: u128,
    holds: holds::Delta<LotId>,
    property: property::Changes,
    extra: Option<Box<lifecycle::Delta>>,
}
#[derive(Clone, Copy)]
pub(crate) struct LienClaim {
    pub asset: property::AssetId,
    pub debtor: EntityId,
    pub creditor: EntityId,
}

impl Prepared {
    pub(crate) fn proves_lien(&self, claim: LienClaim) -> bool {
        self.property.get(&claim.asset).is_some_and(|row| {
            row.retired.is_none()
                && row.shares.is_empty()
                && row.title.owner == claim.debtor
                && row.title.lien == Some(claim.creditor)
        })
    }
    pub fn journal(&self) -> &JournalBatch {
        &self.batch
    }
    pub(crate) fn mark_joint(&mut self) {
        self.batch.joint = true;
    }
    pub(crate) fn mark_contract(&mut self) {
        self.batch.contract = true;
    }
}
#[derive(Default)]
struct Stage {
    extra: Option<lifecycle::Delta>,
    property: property::Changes,
    tx_draws: BTreeMap<LotId, u128>,
    draws: BTreeMap<LotId, u64>,
    extraction: BTreeMap<SourceId, u64>,
    created: BTreeMap<LotId, Lot>,
    outgoing: BTreeMap<ContainerId, Load>,
    incoming: BTreeMap<ContainerId, Load>,
    loss: u128,
}
#[derive(Debug)]
pub struct Store {
    world: WorldKey,
    instance: u64,
    revision: u64,
    at: Instant,
    resources: BTreeMap<ResourceId, Resource>,
    containers: BTreeMap<ContainerId, (Container, Load)>,
    opening_containers: BTreeMap<ContainerId, Container>,
    closed_containers: BTreeSet<ContainerId>,
    successors: BTreeMap<ContainerId, EntityId>,
    runtime_resources: BTreeSet<ResourceId>,
    runtime_sources: BTreeSet<SourceId>,
    runtime_recipes: BTreeSet<RecipeId>,
    work: BTreeMap<TxId, WorkInProgress>,
    busy: BTreeSet<EntityId>,
    replenished_mass: u128,
    transit: BTreeMap<LotId, Transit>,
    reserved_arrivals: BTreeMap<ContainerId, Load>,
    sources: BTreeMap<SourceId, (Source, u64)>,
    recipes: BTreeMap<RecipeId, Recipe>,
    lots: BTreeMap<LotId, Lot>,
    used_lots: BTreeSet<LotId>,
    used_tx: BTreeSet<TxId>,
    journal: Vec<JournalBatch>,
    initial_mass: u128,
    lost_mass: u128,
    holds: Book<LotId>,
    property: property::Book,
    #[cfg(any(windows, target_os = "linux"))]
    compact: bool,
}
fn add_amount<K: Ord>(map: &mut BTreeMap<K, u64>, key: K, n: u64) -> Result<(), Error> {
    let x = map.entry(key).or_default();
    *x = x.checked_add(n).ok_or(Error::Overflow)?;
    Ok(())
}
impl Store {
    pub fn new(world: WorldKey) -> Result<Self, Error> {
        let instance = crate::runtime_id::next(&NEXT_INSTANCE).map_err(|_| Error::Overflow)?;
        Ok(Self {
            world,
            instance,
            revision: 0,
            at: Instant::new(0),
            resources: BTreeMap::new(),
            containers: BTreeMap::new(),
            opening_containers: BTreeMap::new(),
            closed_containers: BTreeSet::new(),
            successors: BTreeMap::new(),
            runtime_resources: BTreeSet::new(),
            runtime_sources: BTreeSet::new(),
            runtime_recipes: BTreeSet::new(),
            work: BTreeMap::new(),
            busy: BTreeSet::new(),
            replenished_mass: 0,
            transit: BTreeMap::new(),
            reserved_arrivals: BTreeMap::new(),
            sources: BTreeMap::new(),
            recipes: BTreeMap::new(),
            lots: BTreeMap::new(),
            used_lots: BTreeSet::new(),
            used_tx: BTreeSet::new(),
            journal: vec![],
            initial_mass: 0,
            lost_mass: 0,
            holds: Book::default(),
            property: property::Book::default(),
            #[cfg(any(windows, target_os = "linux"))]
            compact: false,
        })
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn at(&self) -> Instant {
        self.at
    }
    pub fn basis(&self) -> Basis {
        Basis {
            instance: self.instance,
            revision: self.revision,
        }
    }
    pub fn snapshot(&self) -> View {
        View {
            world: self.world,
            at: self.at,
            basis: self.basis(),
            resources: self.resources.clone(),
            containers: self.containers.clone(),
            sources: self.sources.clone(),
            recipes: self.recipes.clone(),
            lots: self.lots.clone(),
            reservations: self.holds.reservations(),
            assets: self.property.assets(),
        }
    }
    pub fn container_definitions(&self) -> impl Iterator<Item = &Container> {
        self.containers.values().map(|(c, _)| c)
    }
    pub fn source_definitions(&self) -> impl Iterator<Item = &Source> {
        self.sources.values().map(|(s, _)| s)
    }
    pub fn assets(&self) -> impl Iterator<Item = &property::Asset> {
        self.property.iter()
    }
    pub fn asset(&self, id: AssetId) -> Option<&Asset> {
        self.property.asset(id)
    }
    pub fn owned(&self, id: EntityId) -> Vec<AssetId> {
        self.property.owned(id)
    }
    pub fn held(&self, id: EntityId) -> Vec<AssetId> {
        self.property.held(id)
    }
    pub fn item_for_lot(&self, id: LotId) -> Option<ItemId> {
        self.property.item_for_lot(id)
    }
    pub fn warehouse_successor(&self, id: ContainerId) -> Option<EntityId> {
        self.successors.get(&id).copied()
    }
    pub fn work(&self, id: TxId) -> Option<&WorkInProgress> {
        self.work.get(&id)
    }
    pub fn jobs(&self) -> impl Iterator<Item = &WorkInProgress> {
        self.work.values()
    }
    pub fn worker_busy(&self, worker: EntityId) -> bool {
        self.busy.contains(&worker)
    }
    pub(crate) fn nominations(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.successors.values().copied()
    }
    pub fn resource_exists(&self, id: ResourceId) -> bool {
        self.resources.contains_key(&id)
    }
    pub fn container_definition(&self, id: ContainerId) -> Option<Container> {
        self.containers.get(&id).map(|(c, _)| *c)
    }
    pub fn world(&self) -> WorldKey {
        self.world
    }
    pub fn reservation(&self, id: ReservationId) -> Option<Reservation<LotId>> {
        self.holds.get(id)
    }
    pub fn reservations(&self) -> impl Iterator<Item = &Reservation<LotId>> {
        self.holds.iter()
    }
    pub(crate) fn used_reservation(&self, id: ReservationId) -> bool {
        self.holds.used(id)
    }
    pub fn available(&self, id: LotId) -> Option<u64> {
        self.lot(id).map(|l| {
            if self.property.item_for_lot(id).is_some() {
                0
            } else {
                l.units - self.holds.total(id)
            }
        })
    }
    pub fn lots(&self) -> impl Iterator<Item = &Lot> {
        self.lots.values()
    }
    pub fn lot(&self, id: LotId) -> Option<&Lot> {
        self.lots.get(&id)
    }
    pub fn transit(&self, id: LotId) -> Option<&Transit> {
        self.transit.get(&id)
    }
    pub fn shipments(&self) -> impl Iterator<Item = &Transit> {
        self.transit.values()
    }
    pub fn load(&self, id: ContainerId) -> Option<Load> {
        self.containers.get(&id).map(|(_, x)| *x)
    }
    /// Capacity already promised to incoming cargo, distinct from physical stock.
    pub fn incoming_load(&self, id: ContainerId) -> Option<Load> {
        self.containers
            .get(&id)
            .map(|_| self.reserved_arrivals.get(&id).copied().unwrap_or_default())
    }
    pub fn reserve(&self, id: SourceId) -> Option<u64> {
        self.sources.get(&id).map(|(_, n)| *n)
    }
    pub fn journal(&self) -> &[JournalBatch] {
        &self.journal
    }
    pub fn has_transaction(&self, id: TxId) -> bool {
        self.used_tx.contains(&id)
    }
    pub fn lost_mass(&self) -> u128 {
        self.lost_mass
    }
    fn next_revision(&self) -> Result<u64, Error> {
        self.revision.checked_add(1).ok_or(Error::Overflow)
    }
    pub(crate) fn check_basis(&self, basis: Basis) -> Result<(), Error> {
        if basis.instance != self.instance {
            return Err(Error::ForeignBasis);
        }
        if basis.revision != self.revision {
            return Err(Error::StaleBasis);
        }
        Ok(())
    }
    fn key(s: &str) -> bool {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    }
    fn physical(&self, id: ResourceId, units: u64) -> Result<Load, Error> {
        let r = self.resources.get(&id).ok_or(Error::UnknownResource)?;
        Ok(Load {
            mass_g: r.mass_g as u128 * units as u128,
            volume_ml: r.volume_ml as u128 * units as u128,
        })
    }
    fn validate_resource(&self, r: &Resource) -> Result<(), Error> {
        if r.id.0 == 0 {
            return Err(Error::InvalidId);
        }
        if !Self::key(&r.key)
            || r.quantum.trim().is_empty()
            || r.quantum.len() > 32
            || r.mass_g == 0
            || r.volume_ml == 0
        {
            return Err(Error::InvalidDefinition);
        }
        if self.resources.contains_key(&r.id) || self.resources.values().any(|x| x.key == r.key) {
            return Err(Error::DuplicateDefinition);
        }
        Ok(())
    }
    pub fn register_resource(&mut self, r: Resource) -> Result<(), Error> {
        self.validate_resource(&r)?;
        let rev = self.next_revision()?;
        self.resources.insert(r.id, r);
        self.revision = rev;
        Ok(())
    }
    pub fn register_container(&mut self, c: Container) -> Result<(), Error> {
        if c.id.0 == 0 {
            return Err(Error::InvalidId);
        }
        if c.max_mass_g == 0 || c.max_volume_ml == 0 {
            return Err(Error::InvalidDefinition);
        }
        if self.containers.contains_key(&c.id) || self.closed_containers.contains(&c.id) {
            return Err(Error::DuplicateDefinition);
        }
        let rev = self.next_revision()?;
        self.opening_containers.insert(c.id, c);
        self.containers.insert(c.id, (c, Load::default()));
        self.revision = rev;
        Ok(())
    }
    fn source_initial_mass(&self, s: Source) -> Result<u128, Error> {
        if s.id.0 == 0 {
            return Err(Error::InvalidId);
        }
        if s.initial == 0 || s.quality > 10000 {
            return Err(Error::InvalidDefinition);
        }
        if self.sources.contains_key(&s.id) {
            return Err(Error::DuplicateDefinition);
        }
        let mass = self.physical(s.resource, s.initial)?.mass_g;
        let initial = self.initial_mass.checked_add(mass).ok_or(Error::Overflow)?;
        initial
            .checked_add(self.replenished_mass)
            .ok_or(Error::Overflow)?;
        Ok(initial)
    }
    pub fn register_source(&mut self, s: Source) -> Result<(), Error> {
        let initial = self.source_initial_mass(s)?;
        let rev = self.next_revision()?;
        self.sources.insert(s.id, (s, s.initial));
        self.initial_mass = initial;
        self.revision = rev;
        Ok(())
    }
    fn recipe_mass(&self, items: &[Quantity]) -> Result<u128, Error> {
        let mut seen = BTreeSet::new();
        let mut mass = 0u128;
        if items.is_empty() {
            return Err(Error::InvalidDefinition);
        }
        for q in items {
            if q.units == 0 || !seen.insert(q.resource) {
                return Err(Error::InvalidDefinition);
            }
            mass = mass
                .checked_add(self.physical(q.resource, q.units)?.mass_g)
                .ok_or(Error::Overflow)?;
        }
        Ok(mass)
    }
    fn validate_recipe(&self, r: &Recipe) -> Result<(), Error> {
        if r.id.0 == 0 {
            return Err(Error::InvalidId);
        }
        if !Self::key(&r.key) || r.quality_ceiling > 10000 {
            return Err(Error::InvalidDefinition);
        }
        if self.recipes.contains_key(&r.id) || self.recipes.values().any(|x| x.key == r.key) {
            return Err(Error::DuplicateDefinition);
        }
        if self.recipe_mass(&r.inputs)?
            != self
                .recipe_mass(&r.outputs)?
                .checked_add(r.loss_mass_g)
                .ok_or(Error::Overflow)?
        {
            return Err(Error::MassMismatch);
        }
        Ok(())
    }
    pub fn register_recipe(&mut self, r: Recipe) -> Result<(), Error> {
        self.validate_recipe(&r)?;
        let rev = self.next_revision()?;
        self.recipes.insert(r.id, r);
        self.revision = rev;
        Ok(())
    }
    fn container(&self, id: ContainerId) -> Result<Container, Error> {
        self.containers
            .get(&id)
            .map(|(c, _)| *c)
            .ok_or(Error::UnknownContainer)
    }
    fn approve(&self, id: ContainerId, tx: &Transaction) -> Result<Container, Error> {
        let c = self.container(id)?;
        if !tx.approvers.contains(&c.controller) {
            return Err(Error::Unauthorized);
        }
        Ok(c)
    }
    fn draw(&self, stage: &mut Stage, id: LotId, n: u64) -> Result<Lot, Error> {
        if self.property.item_for_lot(id).is_some() {
            return Err(Error::Property(PropertyError::PhysicalItem));
        }
        self.draw_raw(stage, id, n)
    }
    fn draw_raw(&self, stage: &mut Stage, id: LotId, n: u64) -> Result<Lot, Error> {
        if n == 0 {
            return Err(Error::ZeroAmount);
        }
        let l = *self.lots.get(&id).ok_or(Error::UnknownLot)?;
        if n > l.units {
            return Err(Error::InsufficientStock);
        }
        add_amount(&mut stage.draws, id, n)?;
        holds::add(&mut stage.tx_draws, id, n as u128).map_err(Error::Reservation)?;
        let p = self.physical(l.resource, n)?;
        let d = stage.outgoing.entry(l.container).or_default();
        *d = d.add(p)?;
        Ok(l)
    }
    fn create(&self, stage: &mut Stage, l: Lot) -> Result<(), Error> {
        if l.id.0 == 0 {
            return Err(Error::InvalidId);
        }
        if l.units == 0 {
            return Err(Error::ZeroAmount);
        }
        if self.used_lots.contains(&l.id) || stage.created.contains_key(&l.id) {
            return Err(Error::DuplicateLot);
        }
        let p = self.physical(l.resource, l.units)?;
        let d = stage.incoming.entry(l.container).or_default();
        *d = d.add(p)?;
        stage.created.insert(l.id, l);
        Ok(())
    }
    fn operation(
        &self,
        stage: &mut Stage,
        tx: &Transaction,
        at: Instant,
        op: &Operation,
    ) -> Result<(), Error> {
        match op {
            Operation::RegisterResource(r) => {
                self.validate_resource(r)?;
                stage.extra = Some(lifecycle::Delta::Resource(r.clone()));
            }
            Operation::RegisterSource(def) => {
                let initial = self.source_initial_mass(*def)?;
                if !tx.approvers.contains(&def.controller) {
                    return Err(Error::Unauthorized);
                }
                stage.extra = Some(lifecycle::Delta::Source(*def, initial));
            }
            Operation::RegisterRecipe(r) => {
                self.validate_recipe(r)?;
                stage.extra = Some(lifecycle::Delta::Recipe(r.clone()));
            }
            Operation::Replenish { source, units } => {
                self.stage_replenish(stage, tx, *source, *units)?
            }
            Operation::DelayTransit { cargo, arrival } => {
                stage.extra = Some(self.prepare_delay(tx, at, *cargo, *arrival)?);
            }
            Operation::TransitLoss {
                cargo,
                units,
                reason,
            } => self.stage_transit_loss(stage, tx, at, *cargo, *units, *reason)?,
            Operation::BeginProduction(order) => self.stage_work(stage, tx, at, order)?,
            Operation::FinishProduction { order } => self.stage_finish(stage, tx, at, *order)?,
            Operation::Warehouse(change) => {
                stage.extra = Some(self.prepare_warehouse(tx, *change)?)
            }
            Operation::Dispatch(dispatch) => self.stage_dispatch(stage, tx, at, *dispatch)?,
            Operation::Arrive { cargo } => self.stage_arrival(stage, tx, at, *cargo)?,
            Operation::Extract {
                source,
                to,
                new_lot,
                units,
            } => {
                if *units == 0 {
                    return Err(Error::ZeroAmount);
                }
                let (s, remaining) = self.sources.get(source).ok_or(Error::UnknownSource)?;
                let c = self.approve(*to, tx)?;
                if !tx.approvers.contains(&s.controller) {
                    return Err(Error::Unauthorized);
                }
                if s.place != c.place {
                    return Err(Error::WrongLocation);
                }
                if units > remaining {
                    return Err(Error::InsufficientReserve);
                }
                add_amount(&mut stage.extraction, *source, *units)?;
                self.create(
                    stage,
                    Lot {
                        id: *new_lot,
                        resource: s.resource,
                        container: *to,
                        units: *units,
                        quality: s.quality,
                        born_at: at,
                        created_at: at,
                        origin: Origin::Extracted {
                            source: *source,
                            transaction: tx.id,
                        },
                        parent: None,
                    },
                )?;
            }
            Operation::Move {
                from,
                to,
                new_lot,
                units,
            } => {
                let l = self.draw(stage, *from, *units)?;
                let a = self.approve(l.container, tx)?;
                let b = self.approve(*to, tx)?;
                if a.id == b.id {
                    return Err(Error::SameContainer);
                }
                if a.place != b.place {
                    return Err(Error::WrongLocation);
                }
                self.create(
                    stage,
                    Lot {
                        id: *new_lot,
                        container: *to,
                        units: *units,
                        created_at: at,
                        parent: Some(l.id),
                        ..l
                    },
                )?;
            }
            Operation::Consume { from, units, .. } => {
                let l = self.draw(stage, *from, *units)?;
                self.approve(l.container, tx)?;
                stage.loss = stage
                    .loss
                    .checked_add(self.physical(l.resource, *units)?.mass_g)
                    .ok_or(Error::Overflow)?;
            }
            Operation::Hold { .. }
            | Operation::Release { .. }
            | Operation::Claim { .. }
            | Operation::HoldUntil { .. }
            | Operation::ExpireHold { .. } => {}
            Operation::ForcedLoss { .. } => unreachable!("handled with reservation staging"),
            Operation::Property(action) => self
                .property
                .legal(&mut stage.property, at, action, &tx.approvers)
                .map_err(Error::Property)?,
            Operation::Individualize {
                from,
                new_lot,
                item,
                label,
                owner,
                maker,
            } => {
                if item.0 == 0 || !property::label_ok(label) {
                    return Err(Error::Property(PropertyError::Invalid));
                }
                let l = self.draw(stage, *from, 1)?;
                let c = self.approve(l.container, tx)?;
                if self
                    .resources
                    .get(&l.resource)
                    .ok_or(Error::Invariant)?
                    .unit
                    != Unit::Count
                {
                    return Err(Error::Property(PropertyError::Invalid));
                }
                property::require(&tx.approvers, *owner).map_err(Error::Property)?;
                self.create(
                    stage,
                    Lot {
                        id: *new_lot,
                        units: 1,
                        created_at: at,
                        parent: Some(l.id),
                        ..l
                    },
                )?;
                self.property
                    .insert(
                        &mut stage.property,
                        Asset {
                            id: AssetId::Item(*item),
                            kind: AssetKind::Item,
                            label: label.clone(),
                            title: Title {
                                owner: *owner,
                                holder: c.controller,
                                user: None,
                                lien: None,
                            },
                            item: Some(ItemData {
                                lot: *new_lot,
                                maker: *maker,
                                condition: 10000,
                            }),
                            created_at: at,
                            retired: None,
                            shares: BTreeMap::new(),
                            heirs: BTreeMap::new(),
                        },
                    )
                    .map_err(Error::Property)?;
            }
            Operation::MoveItem {
                item,
                to,
                new_lot,
                new_owner,
            } => {
                let mut row = self
                    .property
                    .active(AssetId::Item(*item))
                    .map_err(Error::Property)?;
                let mut data = row.item.ok_or(Error::Invariant)?;
                let l = self.draw_raw(stage, data.lot, 1)?;
                let a = self.approve(l.container, tx)?;
                let b = self.approve(*to, tx)?;
                row.require_owners(&tx.approvers).map_err(Error::Property)?;
                if a.id == b.id {
                    return Err(Error::SameContainer);
                }
                if a.place != b.place {
                    return Err(Error::WrongLocation);
                }
                if let Some(owner) = new_owner {
                    property::Book::transfer(&mut row, *owner, &tx.approvers)
                        .map_err(Error::Property)?;
                }
                self.create(
                    stage,
                    Lot {
                        id: *new_lot,
                        container: *to,
                        units: 1,
                        created_at: at,
                        parent: Some(l.id),
                        ..l
                    },
                )?;
                data.lot = *new_lot;
                row.item = Some(data);
                row.title.holder = b.controller;
                property::Book::stage(&mut stage.property, row).map_err(Error::Property)?;
            }
            Operation::DestroyItem { item, reason } => {
                let mut row = self
                    .property
                    .active(AssetId::Item(*item))
                    .map_err(Error::Property)?;
                let data = row.item.ok_or(Error::Invariant)?;
                let l = self.draw_raw(stage, data.lot, 1)?;
                self.approve(l.container, tx)?;
                stage.loss = stage
                    .loss
                    .checked_add(self.physical(l.resource, 1)?.mass_g)
                    .ok_or(Error::Overflow)?;
                // Physical loss does not require the owner's consent or discharge the lien.
                let reason = match reason {
                    Loss::Destroyed => property::EndReason::Destroyed,
                    Loss::Consumed => property::EndReason::Consumed,
                    Loss::Decay => property::EndReason::Decay,
                    Loss::Spilled => property::EndReason::Spilled,
                };
                row.retired = Some(property::Retirement { at, reason });
                property::Book::stage(&mut stage.property, row).map_err(Error::Property)?;
            }
            Operation::Produce {
                recipe,
                at: container,
                runs,
                inputs,
                outputs,
            } => {
                if *runs == 0 {
                    return Err(Error::ZeroAmount);
                }
                self.approve(*container, tx)?;
                let r = self.recipes.get(recipe).ok_or(Error::UnknownRecipe)?;
                if outputs.len() != r.outputs.len() {
                    return Err(Error::RecipeMismatch);
                }
                let mut actual = BTreeMap::new();
                let mut quality = r.quality_ceiling;
                for d in inputs {
                    let l = self.draw(stage, d.lot, d.units)?;
                    if l.container != *container {
                        return Err(Error::WrongLocation);
                    }
                    add_amount(&mut actual, l.resource, d.units)?;
                    quality = quality.min(l.quality);
                }
                let mut expected = BTreeMap::new();
                for q in &r.inputs {
                    expected.insert(
                        q.resource,
                        q.units.checked_mul(*runs).ok_or(Error::Overflow)?,
                    );
                }
                if actual != expected {
                    return Err(Error::RecipeMismatch);
                }
                for (id, q) in outputs.iter().zip(&r.outputs) {
                    let units = q.units.checked_mul(*runs).ok_or(Error::Overflow)?;
                    self.create(
                        stage,
                        Lot {
                            id: *id,
                            resource: q.resource,
                            container: *container,
                            units,
                            quality,
                            born_at: at,
                            created_at: at,
                            origin: Origin::Crafted {
                                recipe: *recipe,
                                transaction: tx.id,
                            },
                            parent: None,
                        },
                    )?;
                }
                stage.loss = stage
                    .loss
                    .checked_add(
                        r.loss_mass_g
                            .checked_mul(*runs as u128)
                            .ok_or(Error::Overflow)?,
                    )
                    .ok_or(Error::Overflow)?;
            }
        }
        Ok(())
    }
    pub fn prepare(
        &self,
        basis: Basis,
        at: Instant,
        transactions: &[Transaction],
    ) -> Result<Prepared, Error> {
        self.prepare_refs(basis, at, transactions)
    }

    pub(crate) fn prepare_refs<'a>(
        &self,
        basis: Basis,
        at: Instant,
        transactions: impl IntoIterator<Item = &'a Transaction>,
    ) -> Result<Prepared, Error> {
        self.check_basis(basis)?;
        if at < self.at {
            return Err(Error::Past);
        }
        let mut txs: Vec<_> = transactions.into_iter().cloned().collect();
        if txs.is_empty() {
            return Err(Error::EmptyBatch);
        }
        txs.sort_by_key(|t| t.id);
        let mut seen = BTreeSet::new();
        let mut stage = Stage::default();
        let mut hs = holds::Stage::default();
        for tx in &txs {
            if tx.id.source == 0 || tx.id.serial == 0 {
                return Err(Error::InvalidId);
            }
            if tx.memo.trim().is_empty() || tx.memo.len() > 256 || tx.operations.is_empty() {
                return Err(Error::InvalidTransaction);
            }
            if self.used_tx.contains(&tx.id) || !seen.insert(tx.id) {
                return Err(Error::DuplicateTransaction);
            }
            stage.tx_draws.clear();
            let mut claims = BTreeMap::new();
            for op in &tx.operations {
                if (op.s5() || op.s6()) && (txs.len() != 1 || tx.operations.len() != 1) {
                    return Err(Error::InvalidTransaction);
                }
                match op {
                    Operation::ForcedLoss {
                        from,
                        units,
                        reason,
                        broken,
                    } => {
                        // A physical event explicitly records which reservations were broken.
                        // The caller supplies the allocation, not an arbitrary engine priority.
                        if *reason == Loss::Consumed {
                            return Err(Error::InvalidTransaction);
                        }
                        let l = self.draw(&mut stage, *from, *units)?;
                        self.approve(l.container, tx)?;
                        let mut total = 0u64;
                        let mut unique = BTreeSet::new();
                        for b in broken {
                            if !unique.insert(b.id) {
                                return Err(Error::InvalidTransaction);
                            }
                            let r = self
                                .holds
                                .get(b.id)
                                .ok_or(Error::Reservation(HoldError::Unknown))?;
                            if r.target != *from {
                                return Err(Error::Reservation(HoldError::UnmatchedClaim));
                            }
                            total = total.checked_add(b.units).ok_or(Error::Overflow)?;
                            self.holds
                                .reduce(&mut hs, b.id, b.units, true, at)
                                .map_err(Error::Reservation)?;
                            holds::add(&mut claims, *from, b.units as u128)
                                .map_err(Error::Reservation)?;
                        }
                        if total > *units {
                            return Err(Error::Reservation(HoldError::UnmatchedClaim));
                        }
                        stage.loss = stage
                            .loss
                            .checked_add(self.physical(l.resource, *units)?.mass_g)
                            .ok_or(Error::Overflow)?;
                    }
                    Operation::Hold { lot, id, units }
                    | Operation::HoldUntil { lot, id, units, .. } => {
                        if self.property.item_for_lot(*lot).is_some() {
                            return Err(Error::Property(PropertyError::PhysicalItem));
                        }
                        let l = self.lot(*lot).ok_or(Error::UnknownLot)?;
                        self.approve(l.container, tx)?;
                        let conditions = match op {
                            Operation::HoldUntil { expiry, .. } => Conditions::Timed(*expiry),
                            _ => Conditions::Untimed,
                        };
                        self.holds
                            .hold(&mut hs, *id, *lot, *units, at, conditions)
                            .map_err(Error::Reservation)?;
                    }
                    Operation::ExpireHold { id } => {
                        if !tx.approvers.is_empty() {
                            return Err(Error::InvalidTransaction);
                        }
                        self.holds
                            .expire(&mut hs, *id, at)
                            .map_err(Error::Reservation)?;
                    }
                    Operation::Release { id, units } | Operation::Claim { id, units } => {
                        let r = self
                            .holds
                            .get(*id)
                            .ok_or(Error::Reservation(HoldError::Unknown))?;
                        let l = self.lot(r.target).ok_or(Error::Invariant)?;
                        self.approve(l.container, tx)?;
                        let claim = matches!(op, Operation::Claim { .. });
                        self.holds
                            .reduce(&mut hs, *id, *units, claim, at)
                            .map_err(Error::Reservation)?;
                        if claim {
                            holds::add(&mut claims, r.target, *units as u128)
                                .map_err(Error::Reservation)?;
                        }
                    }
                    _ => self.operation(&mut stage, tx, at, op)?,
                }
            }
            for (id, n) in claims {
                if n > stage.tx_draws.get(&id).copied().unwrap_or(0) {
                    return Err(Error::Reservation(HoldError::UnmatchedClaim));
                }
            }
        }
        let mut remaining_lots = BTreeMap::new();
        for (&id, &n) in &stage.draws {
            let l = self.lots.get(&id).ok_or(Error::Invariant)?;
            remaining_lots.insert(id, l.units.checked_sub(n).ok_or(Error::InsufficientStock)?);
        }
        let gross = stage
            .draws
            .iter()
            .map(|(&id, &n)| (id, n as u128))
            .collect();
        let holds = self
            .holds
            .finish(hs, &gross, |id| self.lot(id).map(|l| l.units))
            .map_err(Error::Reservation)?;
        let mut remaining_sources = BTreeMap::new();
        for (&id, &n) in &stage.extraction {
            remaining_sources.insert(
                id,
                self.reserve(id)
                    .ok_or(Error::Invariant)?
                    .checked_sub(n)
                    .ok_or(Error::InsufficientReserve)?,
            );
        }
        let mut loads = BTreeMap::new();
        let touched: BTreeSet<_> = stage
            .incoming
            .keys()
            .chain(stage.outgoing.keys())
            .copied()
            .collect();
        for id in touched {
            let (c, old) = self.containers.get(&id).ok_or(Error::Invariant)?;
            let l = old
                .sub(stage.outgoing.get(&id).copied().unwrap_or_default())?
                .add(stage.incoming.get(&id).copied().unwrap_or_default())?;
            let reserved = self.reserved_arrivals.get(&id).copied().unwrap_or_default();
            let reserved = match self.released_capacity(stage.extra.as_ref())? {
                Some((site, released)) if site == id => reserved.sub(released)?,
                _ => reserved,
            };
            Self::check_capacity(*c, l.add(reserved)?)?;
            loads.insert(id, l);
        }
        let total_loss = self
            .lost_mass
            .checked_add(stage.loss)
            .ok_or(Error::Overflow)?;
        let revision = self.next_revision()?;
        Ok(Prepared {
            basis,
            batch: JournalBatch {
                revision,
                at,
                joint: false,
                contract: false,
                transactions: txs,
                draws: stage.draws,
                extraction: stage.extraction,
                created: stage.created.into_values().collect(),
                loss_mass_g: stage.loss,
            },
            remaining_lots,
            remaining_sources,
            loads,
            total_loss,
            holds,
            property: stage.property,
            extra: stage.extra.map(Box::new),
        })
    }
    pub fn commit(&mut self, p: Prepared) -> Result<u64, Error> {
        self.validate_prepared(&p)?;
        Ok(self.apply_prepared(p))
    }
    pub(crate) fn validate_prepared(&self, p: &Prepared) -> Result<(), Error> {
        self.check_basis(p.basis)
    }
    pub(crate) fn apply_prepared(&mut self, p: Prepared) -> u64 {
        self.apply_state(p, true)
    }
    fn apply_state(&mut self, p: Prepared, record: bool) -> u64 {
        self.holds.apply(p.holds);
        self.property.apply(p.property);
        for (id, n) in p.remaining_lots {
            if n == 0 {
                self.lots.remove(&id);
            } else {
                self.lots.get_mut(&id).expect("prepared lot").units = n;
            }
        }
        for (id, n) in p.remaining_sources {
            self.sources.get_mut(&id).expect("prepared source").1 = n;
        }
        for (id, l) in p.loads {
            self.containers.get_mut(&id).expect("prepared container").1 = l;
        }
        let preallocated = self.apply_lifecycle(p.extra.map(|delta| *delta));
        for l in &p.batch.created {
            if !preallocated {
                assert!(self.used_lots.insert(l.id));
            }
            assert!(self.lots.insert(l.id, *l).is_none());
        }
        for t in &p.batch.transactions {
            assert!(self.used_tx.insert(t.id));
        }
        self.lost_mass = p.total_loss;
        self.revision = p.batch.revision;
        self.at = p.batch.at;
        if record {
            self.journal.push(p.batch);
        }
        self.revision
    }
    pub fn execute(
        &mut self,
        basis: Basis,
        at: Instant,
        txs: &[Transaction],
    ) -> Result<u64, Error> {
        let p = self.prepare(basis, at, txs)?;
        self.commit(p)
    }
    /// Replay from immutable definitions, plus an independent mass/load reconciliation.
    pub fn audit(&self) -> Result<(), Error> {
        self.audit_with_liens(BTreeMap::new())
    }
    pub(crate) fn audit_with_liens(
        &self,
        mut claims: BTreeMap<u64, Vec<LienClaim>>,
    ) -> Result<(), Error> {
        #[cfg(any(windows, target_os = "linux"))]
        if self.compact {
            if !claims.is_empty() {
                return Err(Error::Invariant);
            }
            return self.audit_current();
        }
        let mut replay = Self::new(self.world)?;
        for r in self.bootstrap_resources() {
            replay.register_resource(r.clone())?;
        }
        for c in self.opening_containers.values() {
            replay.register_container(*c)?;
        }
        for s in self.bootstrap_sources() {
            replay.register_source(*s)?;
        }
        for r in self.bootstrap_recipes() {
            replay.register_recipe(r.clone())?;
        }
        let mut last_revision = 0;
        for old in &self.journal {
            if old.revision <= last_revision || old.revision > self.revision {
                return Err(Error::Invariant);
            }
            let mut p = replay
                .prepare(replay.basis(), old.at, &old.transactions)
                .map_err(|_| Error::Invariant)?;
            if let Some(expected) = claims.remove(&old.revision) {
                if !expected.into_iter().all(|claim| p.proves_lien(claim)) {
                    return Err(Error::Invariant);
                }
            }
            let new_revision = p.batch.revision;
            p.batch.revision = old.revision;
            p.batch.joint = old.joint;
            p.batch.contract = old.contract;
            if &p.batch != old {
                return Err(Error::Invariant);
            }
            p.batch.revision = new_revision;
            replay.validate_prepared(&p)?;
            replay.apply_state(p, false);
            last_revision = old.revision;
        }
        if !claims.is_empty()
            || replay.lots != self.lots
            || replay.resources != self.resources
            || replay.recipes != self.recipes
            || replay.runtime_sources != self.runtime_sources
            || replay.runtime_resources != self.runtime_resources
            || replay.runtime_recipes != self.runtime_recipes
            || replay.work != self.work
            || replay.busy != self.busy
            || replay.successors != self.successors
            || replay.replenished_mass != self.replenished_mass
            || replay.sources != self.sources
            || replay.containers != self.containers
            || replay.closed_containers != self.closed_containers
            || replay.transit != self.transit
            || replay.reserved_arrivals != self.reserved_arrivals
            || replay.used_lots != self.used_lots
            || replay.used_tx != self.used_tx
            || replay.lost_mass != self.lost_mass
            || replay.holds != self.holds
            || replay.property != self.property
            || replay.initial_mass != self.initial_mass
            || replay.revision != self.revision
            || replay.at != self.at
        {
            return Err(Error::Invariant);
        }
        self.audit_current()
    }

    fn audit_current(&self) -> Result<(), Error> {
        if self.holds.iter().any(|r| r.conditions.escrow().is_some()) {
            return Err(Error::Invariant);
        }
        self.holds
            .audit(|id| self.lot(id).map(|l| l.units))
            .map_err(Error::Reservation)?;
        self.property.audit().map_err(Error::Property)?;
        for row in self.property.iter() {
            if let Some(data) = row.item {
                if row.retired.is_some() {
                    if self.lot(data.lot).is_some() {
                        return Err(Error::Invariant);
                    }
                } else {
                    let l = self.lot(data.lot).ok_or(Error::Invariant)?;
                    if l.units != 1
                        || self
                            .resources
                            .get(&l.resource)
                            .ok_or(Error::Invariant)?
                            .unit
                            != Unit::Count
                        || self.container(l.container)?.controller != row.title.holder
                        || self.holds.total(l.id) != 0
                    {
                        return Err(Error::Invariant);
                    }
                }
            }
        }
        let mut mass = self.lost_mass;
        let mut loads: BTreeMap<ContainerId, Load> = BTreeMap::new();
        for (s, n) in self.sources.values() {
            mass = mass
                .checked_add(self.physical(s.resource, *n)?.mass_g)
                .ok_or(Error::Overflow)?;
        }
        self.audit_transit()?;
        for l in self.lots.values() {
            if !self.containers.contains_key(&l.container) {
                return Err(Error::Invariant);
            }
            let p = self.physical(l.resource, l.units)?;
            mass = mass.checked_add(p.mass_g).ok_or(Error::Overflow)?;
            let load = loads.entry(l.container).or_default();
            *load = load.add(p)?;
        }
        self.audit_work()?;
        let incoming = self.arrival_loads()?;
        for t in self.transit.values() {
            mass = mass
                .checked_add(self.physical(t.cargo.resource, t.cargo.units)?.mass_g)
                .ok_or(Error::Overflow)?;
        }
        for job in self.work.values() {
            mass = mass.checked_add(job.input_mass).ok_or(Error::Overflow)?;
        }
        if mass
            != self
                .initial_mass
                .checked_add(self.replenished_mass)
                .ok_or(Error::Overflow)?
            || incoming != self.reserved_arrivals
        {
            return Err(Error::Invariant);
        }
        for (&id, (c, l)) in &self.containers {
            if loads.get(&id).copied().unwrap_or_default() != *l {
                return Err(Error::Invariant);
            }
            Self::check_capacity(*c, l.add(incoming.get(&id).copied().unwrap_or_default())?)?;
        }
        Ok(())
    }
}

impl Store {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn hot(&self) -> crate::checkpoint::hot::Store {
        crate::checkpoint::hot::Store {
            revision: self.revision,
            at: self.at,
            resources: self.resources.values().cloned().collect(),
            containers: self.containers.values().copied().collect(),
            closed_containers: self.closed_containers.clone(),
            transit: self.transit.clone(),
            work: self.work.clone(),
            replenished_mass: self.replenished_mass,
            successors: self.successors.clone(),
            sources: self.sources.values().copied().collect(),
            recipes: self.recipes.values().cloned().collect(),
            lots: self.lots.values().copied().collect(),
            used_lots: self.used_lots.clone(),
            used_tx: self.used_tx.clone(),
            lost_mass: self.lost_mass,
            holds: self.holds.hot(),
            assets: self.property.iter().cloned().collect(),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn from_hot(
        key: WorldKey,
        state: crate::checkpoint::hot::Store,
    ) -> Result<Self, Error> {
        let mut out = Self::new(key)?;
        for def in state.resources {
            out.register_resource(def)?;
        }
        for (def, load) in state.containers {
            out.register_container(def)?;
            out.containers.get_mut(&def.id).ok_or(Error::Invariant)?.1 = load;
        }
        for (def, units) in state.sources {
            if units > def.initial {
                return Err(Error::Invariant);
            }
            out.register_source(def)?;
            out.sources.get_mut(&def.id).ok_or(Error::Invariant)?.1 = units;
        }
        for recipe in state.recipes {
            out.register_recipe(recipe)?;
        }
        if out.revision > state.revision
            || state.used_lots.contains(&LotId(0))
            || state
                .used_tx
                .iter()
                .any(|id| id.source == 0 || id.serial == 0)
        {
            return Err(Error::Invariant);
        }
        for lot in state.lots {
            let origin = match lot.origin {
                Origin::Extracted {
                    source,
                    transaction,
                } => {
                    if !out.sources.contains_key(&source) {
                        return Err(Error::Invariant);
                    }
                    transaction
                }
                Origin::Crafted {
                    recipe,
                    transaction,
                } => {
                    if !out.recipes.contains_key(&recipe) {
                        return Err(Error::Invariant);
                    }
                    transaction
                }
            };
            if lot.units == 0
                || lot.quality > 10000
                || lot.born_at > lot.created_at
                || lot.created_at > state.at
                || !out.containers.contains_key(&lot.container)
                || !state.used_lots.contains(&lot.id)
                || !state.used_tx.contains(&origin)
                || lot
                    .parent
                    .is_some_and(|p| p == lot.id || !state.used_lots.contains(&p))
                || out.lots.insert(lot.id, lot).is_some()
            {
                return Err(Error::Invariant);
            }
        }
        out.revision = state.revision;
        out.at = state.at;
        out.used_lots = state.used_lots;
        out.used_tx = state.used_tx;
        out.lost_mass = state.lost_mass;
        out.holds = Book::from_hot(state.holds, state.at).map_err(Error::Reservation)?;
        out.property = property::Book::from_hot(state.assets, state.at).map_err(Error::Property)?;
        out.opening_containers.clear();
        out.closed_containers = state.closed_containers;
        out.transit = state.transit;
        out.work = state.work;
        out.busy = out.work.values().map(|job| job.order.worker).collect();
        out.replenished_mass = state.replenished_mass;
        out.successors = state.successors;
        out.reserved_arrivals = out.arrival_loads()?;
        out.compact = true;
        out.audit_current()?;
        Ok(out)
    }
    pub(crate) fn checkpoint(&self) -> crate::checkpoint::GoodsState {
        crate::checkpoint::GoodsState {
            revision: self.revision,
            resources: self.bootstrap_resources().cloned().collect(),
            containers: self.opening_containers.values().copied().collect(),
            sources: self.bootstrap_sources().copied().collect(),
            recipes: self.bootstrap_recipes().cloned().collect(),
            journal: self.journal.clone(),
        }
    }
    pub(crate) fn restore(
        key: WorldKey,
        state: crate::checkpoint::GoodsState,
    ) -> Result<Self, Error> {
        let mut out = Self::new(key)?;
        for x in state.resources {
            out.register_resource(x)?;
        }
        for x in state.containers {
            out.register_container(x)?;
        }
        for x in state.sources {
            out.register_source(x)?;
        }
        for x in state.recipes {
            out.register_recipe(x)?;
        }
        let mut last = 0;
        for batch in &state.journal {
            if batch.revision <= last
                || batch.revision > state.revision
                || batch.joint && batch.contract
            {
                return Err(Error::Invariant);
            }
            let mut p = out.prepare(out.basis(), batch.at, &batch.transactions)?;
            let revision = p.batch.revision;
            p.batch.revision = batch.revision;
            p.batch.joint = batch.joint;
            p.batch.contract = batch.contract;
            if &p.batch != batch {
                return Err(Error::Invariant);
            }
            p.batch.revision = revision;
            out.apply_state(p, false);
            last = batch.revision;
        }
        if out.revision != state.revision {
            return Err(Error::Invariant);
        }
        out.journal = state.journal;
        out.audit()?;
        Ok(out)
    }
}

mod lifecycle;

mod production;

impl Store {
    fn bootstrap_resources(&self) -> impl Iterator<Item = &Resource> {
        self.resources
            .values()
            .filter(|r| !self.runtime_resources.contains(&r.id))
    }
    fn bootstrap_sources(&self) -> impl Iterator<Item = &Source> {
        self.source_definitions()
            .filter(|s| !self.runtime_sources.contains(&s.id))
    }
    fn bootstrap_recipes(&self) -> impl Iterator<Item = &Recipe> {
        self.recipes
            .values()
            .filter(|r| !self.runtime_recipes.contains(&r.id))
    }
}

impl Operation {
    pub(crate) fn s6(&self) -> bool {
        matches!(self, Self::HoldUntil { .. } | Self::ExpireHold { .. })
    }
}
