//! Authoritative entity registry, structural edits and settlement population.
use crate::components::{
    AccessPlan, Change, Classification, ComponentError, ComponentId, Durability, Mutation, Row,
    Scope, Snapshot, Value, Vitality,
};
use crate::entity::{EntityId, EntityRef, Handle, Kind, Record, Registry, WorldError, WorldKey};
use crate::origin::{LegacyOrigin, Origins};
use crate::population::{self, CohortKey, Population};
use crate::storage::Column;
use crate::time::Instant;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Presence {
    Anchor,
    At(EntityId),
    Unknown,
    NonSpatial,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Structural {
    Demography(population::Change),
    Spawn {
        key: u64,
        kind: Kind,
        name: String,
        presence: Presence,
    },
    Relocate {
        entity: EntityId,
        presence: Presence,
    },
    Retire {
        entity: EntityId,
        reason: String,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StructuralError {
    Population(population::Error),
    World(WorldError),
    Component(ComponentError),
    Conflict,
    InvalidKey,
}
impl From<population::Error> for StructuralError {
    fn from(x: population::Error) -> Self {
        Self::Population(x)
    }
}
impl From<WorldError> for StructuralError {
    fn from(x: WorldError) -> Self {
        Self::World(x)
    }
}
impl From<ComponentError> for StructuralError {
    fn from(x: ComponentError) -> Self {
        Self::Component(x)
    }
}
#[derive(Debug)]
pub(crate) struct PreparedWorld {
    population: Option<Box<Population>>,
    instance: u64,
    opening: u64,
    revision: u64,
    at: Instant,
    components: Vec<(Handle, Mutation)>,
    moves: Vec<(EntityId, Handle, Presence, Presence)>,
    retires: Vec<(EntityId, Handle, Presence, String)>,
    spawns: Vec<(u64, Kind, String, Presence, EntityId)>,
}
impl PreparedWorld {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
    pub(crate) fn created(&self) -> Vec<(u64, EntityId)> {
        self.spawns
            .iter()
            .map(|(k, _, _, _, id)| (*k, *id))
            .collect()
    }
}

#[derive(Debug)]
pub struct World {
    population: Population,
    registry: Registry,
    presence: Column<Presence>,
    places: BTreeMap<EntityId, BTreeSet<EntityId>>,
    revision: u64,
    now: Instant,
    origins: Origins,
    vitality: Column<Vitality>,
    durability: Column<Durability>,
    classification: Column<Classification>,
}
impl World {
    pub fn new(key: WorldKey) -> Self {
        Self {
            registry: Registry::new(key),
            population: Population::default(),
            presence: Column::new(),
            places: BTreeMap::new(),
            revision: 0,
            now: Instant::new(0),
            origins: Origins::default(),
            vitality: Column::new(),
            durability: Column::new(),
            classification: Column::new(),
        }
    }
    pub fn population(&self) -> &Population {
        &self.population
    }

    /// Bootstrap census. After construction, population changes use structural plans.
    pub fn seed_population(&mut self, rows: &[(CohortKey, u64)]) -> Result<(), StructuralError> {
        if self.now != Instant::new(0) || !self.population.is_empty() || rows.is_empty() {
            return Err(population::Error::Invalid.into());
        }
        for &(key, _) in rows {
            self.live_settlement(key.place)?;
        }
        let population = Population::seed(rows)?;
        let revision = self.next_revision()?;
        self.population = population;
        self.revision = revision;
        Ok(())
    }

    fn live_settlement(&self, id: EntityId) -> Result<(), WorldError> {
        self.handle(id)?;
        if self.record(id).map(|row| row.kind) != Some(Kind::Settlement) {
            return Err(WorldError::Invariant);
        }
        Ok(())
    }

    fn moved_population(
        &self,
        id: EntityId,
        presence: Presence,
    ) -> Result<Option<Population>, WorldError> {
        if self.population.member(id).is_none() {
            return Ok(None);
        }
        let Presence::At(place) = presence else {
            return Err(WorldError::Invariant);
        };
        self.live_settlement(place)?;
        let mut population = self.population.clone();
        population
            .move_named(id, place)
            .map_err(|_| WorldError::Invariant)?;
        Ok(Some(population))
    }

    pub fn key(&self) -> WorldKey {
        self.registry.key()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn now(&self) -> Instant {
        self.now
    }
    /// Exclusive owner operation; no event dispatch. Full agenda/world commit comes next.
    pub fn advance_time(&mut self, at: Instant) -> Result<(), WorldError> {
        if at < self.now {
            return Err(WorldError::InvalidTime);
        }
        if at != self.now {
            self.revision = self.next_revision()?;
            self.now = at;
        }
        Ok(())
    }
    pub fn reference(&self, id: EntityId) -> Option<EntityRef> {
        self.record(id).map(|_| EntityRef {
            world: self.registry.key(),
            id,
        })
    }
    pub fn resolve_ref(&self, r: EntityRef) -> Option<&Record> {
        if r.world != self.registry.key() {
            None
        } else {
            self.record(r.id)
        }
    }
    pub fn record(&self, id: EntityId) -> Option<&Record> {
        self.registry.get(id)
    }
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.registry.records()
    }
    pub fn handle(&self, id: EntityId) -> Result<Handle, WorldError> {
        self.registry.handle(id)
    }
    pub fn resolve(&self, h: Handle) -> Option<EntityId> {
        self.registry.resolve(h)
    }
    pub fn presence(&self, id: EntityId) -> Result<Presence, WorldError> {
        self.presence
            .get(self.handle(id)?)
            .copied()
            .ok_or(WorldError::Invariant)
    }
    pub fn of_kind(&self, k: Kind) -> Vec<EntityId> {
        self.registry.kind_ids(k)
    }
    pub fn residents(&self, place: EntityId) -> Result<Vec<EntityId>, WorldError> {
        self.active_place(place)?;
        Ok(self
            .places
            .get(&place)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default())
    }
    pub fn within_province(&self, province: EntityId) -> Result<Vec<EntityId>, WorldError> {
        if self.active_place(province)? != Kind::Province {
            return Err(WorldError::InvalidPresence);
        }
        let direct = self.residents(province)?;
        let mut result = BTreeSet::new();
        for id in direct {
            result.insert(id);
            if self.record(id).ok_or(WorldError::Invariant)?.kind == Kind::Settlement {
                result.extend(self.residents(id)?);
            }
        }
        Ok(result.into_iter().collect())
    }
    fn active_place(&self, id: EntityId) -> Result<Kind, WorldError> {
        self.handle(id)?;
        match self.record(id).ok_or(WorldError::UnknownEntity)?.kind {
            k @ (Kind::Province | Kind::Settlement) => Ok(k),
            _ => Err(WorldError::InvalidPresence),
        }
    }
    fn check_presence(
        &self,
        kind: Kind,
        id: Option<EntityId>,
        p: Presence,
    ) -> Result<(), WorldError> {
        match (kind, p) {
            (Kind::Province, Presence::Anchor) => Ok(()),
            (Kind::Province, _) => Err(WorldError::InvalidPresence),
            (Kind::Settlement, Presence::At(target)) if Some(target) != id => {
                if self.active_place(target)? == Kind::Province {
                    Ok(())
                } else {
                    Err(WorldError::InvalidPresence)
                }
            }
            (Kind::Settlement, _) => Err(WorldError::InvalidPresence),
            (_, Presence::At(target)) if Some(target) != id => {
                self.active_place(target)?;
                Ok(())
            }
            (_, Presence::Unknown) => Ok(()),
            (Kind::Polity | Kind::Organization, Presence::NonSpatial) => Ok(()),
            _ => Err(WorldError::InvalidPresence),
        }
    }
    fn add_index(&mut self, id: EntityId, p: Presence) {
        if let Presence::At(place) = p {
            self.places.entry(place).or_default().insert(id);
        }
    }
    fn remove_index(&mut self, id: EntityId, p: Presence) {
        if let Presence::At(place) = p {
            let set = self.places.get_mut(&place).expect("index exists");
            assert!(set.remove(&id));
            if set.is_empty() {
                self.places.remove(&place);
            }
        }
    }
    fn next_revision(&self) -> Result<u64, WorldError> {
        self.revision.checked_add(1).ok_or(WorldError::Exhausted)
    }
    pub fn spawn(
        &mut self,
        kind: Kind,
        name: impl Into<String>,
        p: Presence,
        at: Instant,
    ) -> Result<EntityId, WorldError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(WorldError::InvalidName);
        }
        if at < self.now {
            return Err(WorldError::InvalidTime);
        }
        self.check_presence(kind, None, p)?;
        self.registry.preflight()?;
        let rev = self.next_revision()?;
        let (id, h) = self.registry.spawn(kind, name, at);
        self.presence.insert_new(h, p);
        self.add_index(id, p);
        self.revision = rev;
        self.now = at;
        Ok(id)
    }
    pub fn relocate(&mut self, id: EntityId, p: Presence) -> Result<(), WorldError> {
        let h = self.handle(id)?;
        let kind = self.record(id).ok_or(WorldError::UnknownEntity)?.kind;
        let old = self.presence(id)?;
        if old == p {
            return Ok(());
        }
        if matches!(kind, Kind::Province | Kind::Settlement) {
            return Err(WorldError::ImmutableAnchor);
        }
        self.check_presence(kind, Some(id), p)?;
        let population = self.moved_population(id, p)?;
        let rev = self.next_revision()?;
        self.remove_index(id, old);
        self.presence.replace(h, p).expect("validated component");
        self.add_index(id, p);
        if let Some(population) = population {
            self.population = population;
        }
        self.revision = rev;
        Ok(())
    }
    pub fn retire(
        &mut self,
        id: EntityId,
        at: Instant,
        reason: impl Into<String>,
    ) -> Result<(), WorldError> {
        let h = self.handle(id)?;
        let p = self.presence(id)?;
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(WorldError::EmptyReason);
        }
        if at < self.now {
            return Err(WorldError::InvalidTime);
        }
        if self.population.count_at(id) != 0 || self.places.get(&id).is_some_and(|s| !s.is_empty())
        {
            return Err(WorldError::Occupied);
        }
        let rev = self.next_revision()?;
        if self.population.member(id).is_some() {
            let mut population = self.population.clone();
            population
                .retire_named(id)
                .map_err(|_| WorldError::Invariant)?;
            self.population = population;
        }
        self.remove_index(id, p);
        self.presence.remove(h).expect("validated component");
        self.vitality.remove(h);
        self.durability.remove(h);
        self.classification.remove(h);
        self.registry.retire(id, h, at, reason);
        self.revision = rev;
        self.now = at;
        Ok(())
    }
    pub fn bind_origin(&mut self, id: EntityId, origin: LegacyOrigin) -> Result<(), WorldError> {
        self.handle(id)?;
        let kind = self.record(id).ok_or(WorldError::UnknownEntity)?.kind;
        self.origins.preflight(id, kind, &origin)?;
        let rev = self.next_revision()?;
        self.origins.bind(id, origin);
        self.revision = rev;
        Ok(())
    }
    pub fn origin(&self, id: EntityId) -> Option<&LegacyOrigin> {
        self.origins.get(id)
    }
    pub fn find_origin(&self, origin: &LegacyOrigin) -> Option<EntityId> {
        self.origins.lookup(origin)
    }
    pub fn validate(&self) -> Result<(), WorldError> {
        self.registry.validate()?;
        self.presence.validate()?;
        self.origins.validate()?;
        self.vitality.validate()?;
        self.durability.validate()?;
        self.classification.validate()?;
        for (h, v) in self.vitality.iter() {
            self.validate_optional(h, Value::Vitality(*v))?;
        }
        for (h, v) in self.durability.iter() {
            self.validate_optional(h, Value::Durability(*v))?;
        }
        for (h, v) in self.classification.iter() {
            self.validate_optional(h, Value::Classification(v.clone()))?;
        }
        for (id, o) in self.origins.iter() {
            if self.record(id).map(|r| r.kind) != Some(o.kind) {
                return Err(WorldError::Invariant);
            }
        }
        let mut rebuilt: BTreeMap<EntityId, BTreeSet<EntityId>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for (h, &p) in self.presence.iter() {
            let id = self.resolve(h).ok_or(WorldError::Invariant)?;
            let r = self.record(id).ok_or(WorldError::Invariant)?;
            if !seen.insert(id) {
                return Err(WorldError::Invariant);
            }
            self.check_presence(r.kind, Some(id), p)?;
            if let Presence::At(target) = p {
                rebuilt.entry(target).or_default().insert(id);
            }
        }
        for r in self.records() {
            if r.created_at > self.now
                || r.retirement.as_ref().is_some_and(|x| x.at > self.now)
                || seen.contains(&r.id) != r.retirement.is_none()
            {
                return Err(WorldError::Invariant);
            }
        }
        self.population.audit().map_err(|_| WorldError::Invariant)?;
        for (key, row) in self.population.cohorts() {
            if self.record(key.place).map(|r| r.kind) != Some(Kind::Settlement) {
                return Err(WorldError::Invariant);
            }
            if row.count() != 0 {
                self.live_settlement(key.place)?;
            }
        }
        for (person, cohort) in self.population.named() {
            if self.record(person).map(|r| r.kind) != Some(Kind::Character)
                || self.presence(person)? != Presence::At(cohort.place)
            {
                return Err(WorldError::Invariant);
            }
        }
        if rebuilt != self.places {
            return Err(WorldError::Invariant);
        }
        Ok(())
    }
}

impl World {
    fn validate_optional(&self, h: Handle, v: Value) -> Result<(), WorldError> {
        let id = self.resolve(h).ok_or(WorldError::Invariant)?;
        if !v.valid(self.record(id).ok_or(WorldError::Invariant)?.kind) {
            return Err(WorldError::Invariant);
        }
        Ok(())
    }
    fn value(&self, id: EntityId, c: ComponentId) -> Option<Value> {
        let h = self.handle(id).ok()?;
        match c {
            ComponentId::Presence => self.presence.get(h).copied().map(Value::Presence),
            ComponentId::LegacyOrigin => self.origins.get(id).cloned().map(Value::LegacyOrigin),
            ComponentId::Vitality => self.vitality.get(h).copied().map(Value::Vitality),
            ComponentId::Durability => self.durability.get(h).copied().map(Value::Durability),
            ComponentId::Classification => self
                .classification
                .get(h)
                .cloned()
                .map(Value::Classification),
        }
    }
    fn count_component(&self, c: ComponentId) -> usize {
        match c {
            ComponentId::Presence => self.presence.len(),
            ComponentId::LegacyOrigin => self.origins.len(),
            ComponentId::Vitality => self.vitality.len(),
            ComponentId::Durability => self.durability.len(),
            ComponentId::Classification => self.classification.len(),
        }
    }
    fn candidates(&self, c: ComponentId) -> Vec<EntityId> {
        match c {
            ComponentId::Presence => self
                .presence
                .iter()
                .filter_map(|(h, _)| self.resolve(h))
                .collect(),
            ComponentId::LegacyOrigin => self
                .origins
                .iter()
                .map(|(id, _)| id)
                .filter(|&id| self.handle(id).is_ok())
                .collect(),
            ComponentId::Vitality => self
                .vitality
                .iter()
                .filter_map(|(h, _)| self.resolve(h))
                .collect(),
            ComponentId::Durability => self
                .durability
                .iter()
                .filter_map(|(h, _)| self.resolve(h))
                .collect(),
            ComponentId::Classification => self
                .classification
                .iter()
                .filter_map(|(h, _)| self.resolve(h))
                .collect(),
        }
    }
    /// Required components must be explicitly readable. Only active matching entities enter the scope.
    pub fn snapshot(
        &self,
        plan: &AccessPlan,
        kind: Option<Kind>,
        required: &[ComponentId],
    ) -> Result<Snapshot, ComponentError> {
        self.snapshot_scoped(plan, &Scope::All, kind, required)
    }
    pub(crate) fn validate_scope(&self, scope: &Scope) -> Result<(), ComponentError> {
        if let Scope::Entities(ids) = scope {
            for &id in ids {
                self.handle(id)?;
            }
        }
        Ok(())
    }
    pub fn snapshot_scoped(
        &self,
        plan: &AccessPlan,
        scope: &Scope,
        kind: Option<Kind>,
        required: &[ComponentId],
    ) -> Result<Snapshot, ComponentError> {
        if required.iter().any(|c| !plan.reads.contains(c)) {
            return Err(ComponentError::AccessDenied);
        }
        self.validate_scope(scope)?;
        let mut ids = match scope {
            Scope::All => {
                let driver = required
                    .iter()
                    .copied()
                    .min_by_key(|&c| self.count_component(c))
                    .unwrap_or(ComponentId::Presence);
                self.candidates(driver)
            }
            Scope::Entities(ids) => ids.iter().copied().collect(),
        };
        ids.sort_unstable();
        let mut rows = Vec::new();
        for id in ids {
            let k = self.record(id).ok_or(WorldError::Invariant)?.kind;
            if kind.is_some_and(|target| target != k) {
                continue;
            }
            let values: BTreeMap<_, _> = plan
                .reads
                .iter()
                .filter_map(|&c| self.value(id, c).map(|v| (c, v)))
                .collect();
            if required.iter().all(|c| values.contains_key(c)) {
                rows.push(Row {
                    id,
                    kind: k,
                    values,
                });
            }
        }
        Ok(Snapshot {
            instance: self.registry.instance(),
            revision: self.revision,
            plan: plan.clone(),
            scope: scope.clone(),
            at: self.now,
            rows,
        })
    }
    /// Validates complete batch before changing any column. Allocation failure/panic is not rollback.
    pub fn commit_components(
        &mut self,
        s: &Snapshot,
        mutations: &[Mutation],
    ) -> Result<usize, ComponentError> {
        self.commit_wave(&[(s, mutations)])
    }
    /// Sibling projections must all belong to this world/revision. Reject domain conflicts
    /// before flattening requests; all expected validation errors leave every column intact.
    pub fn commit_wave(
        &mut self,
        batches: &[(&Snapshot, &[Mutation])],
    ) -> Result<usize, ComponentError> {
        let effective = self.prepare_wave(batches)?;
        if effective.is_empty() {
            return Ok(0);
        }
        let rev = self.next_revision()?;
        let count = effective.len();
        self.apply_components(effective);
        self.revision = rev;
        Ok(count)
    }
    fn prepare_wave(
        &self,
        batches: &[(&Snapshot, &[Mutation])],
    ) -> Result<Vec<(Handle, Mutation)>, ComponentError> {
        for (i, (s, _)) in batches.iter().enumerate() {
            if s.instance != self.registry.instance() {
                return Err(ComponentError::ForeignSnapshot);
            }
            if s.revision != self.revision {
                return Err(ComponentError::StaleSnapshot);
            }
            for (other, _) in &batches[..i] {
                if s.scope.overlaps(&other.scope) && s.plan.conflicts(&other.plan) {
                    return Err(ComponentError::ConflictingPlans);
                }
            }
        }
        let mut ordered: Vec<_> = batches
            .iter()
            .flat_map(|(s, ms)| ms.iter().map(move |m| (*s, m)))
            .collect();
        ordered.sort_by_key(|(_, m)| (m.entity, m.change.id()));
        let mut seen = BTreeSet::new();
        let mut effective = Vec::new();
        for (s, m) in ordered {
            let c = m.change.id();
            if !s.plan.writes.contains(&c) || !c.writable() {
                return Err(ComponentError::AccessDenied);
            }
            if s.rows.binary_search_by_key(&m.entity, |r| r.id).is_err() {
                return Err(ComponentError::OutsideScope);
            }
            if !seen.insert((m.entity, c)) {
                return Err(ComponentError::DuplicateMutation);
            }
            let kind = self.record(m.entity).ok_or(WorldError::Invariant)?.kind;
            let h = self.handle(m.entity)?;
            let previous = self.value(m.entity, c);
            match &m.change {
                Change::Set(v) => {
                    if !v.valid(kind) {
                        return Err(ComponentError::InvalidComponent);
                    }
                    if previous.as_ref() != Some(v) {
                        effective.push((h, (*m).clone()));
                    }
                }
                Change::Remove(_) => {
                    if previous.is_none() {
                        return Err(ComponentError::MissingComponent);
                    }
                    effective.push((h, (*m).clone()));
                }
            }
        }
        Ok(effective)
    }
    fn apply_components(&mut self, effective: Vec<(Handle, Mutation)>) {
        fn upsert<T>(col: &mut Column<T>, h: Handle, v: T) {
            if col.get(h).is_some() {
                col.replace(h, v);
            } else {
                col.insert_new(h, v);
            }
        }
        for (h, m) in effective {
            match &m.change {
                Change::Set(Value::Vitality(v)) => upsert(&mut self.vitality, h, *v),
                Change::Set(Value::Durability(v)) => upsert(&mut self.durability, h, *v),
                Change::Set(Value::Classification(v)) => {
                    upsert(&mut self.classification, h, v.clone())
                }
                Change::Remove(ComponentId::Vitality) => {
                    self.vitality.remove(h);
                }
                Change::Remove(ComponentId::Durability) => {
                    self.durability.remove(h);
                }
                Change::Remove(ComponentId::Classification) => {
                    self.classification.remove(h);
                }
                _ => unreachable!("protected component preflight"),
            }
        }
    }
    /// Structural edits address opening entities only. Existing anchors with
    /// opening residents cannot retire, even if those residents also move.
    pub(crate) fn prepare_event(
        &self,
        at: Instant,
        batches: &[(&Snapshot, &[Mutation])],
        structural: &[Structural],
    ) -> Result<PreparedWorld, StructuralError> {
        if at < self.now {
            return Err(WorldError::InvalidTime.into());
        }
        let components = self.prepare_wave(batches)?;
        let mut touched = BTreeSet::new();
        let mut retiring = BTreeSet::new();
        let mut keys = BTreeSet::new();
        for op in structural {
            match op {
                Structural::Demography(_) => {}
                Structural::Retire { entity, .. } => {
                    if !touched.insert(*entity) {
                        return Err(StructuralError::Conflict);
                    }
                    retiring.insert(*entity);
                }
                Structural::Relocate { entity, .. } => {
                    if !touched.insert(*entity) {
                        return Err(StructuralError::Conflict);
                    }
                }
                Structural::Spawn { key, .. } => {
                    if *key == 0 || !keys.insert(*key) {
                        return Err(StructuralError::InvalidKey);
                    }
                }
            }
        }
        // Reject even no-op component edits on an entity retired by the batch.
        if batches
            .iter()
            .any(|(_, ms)| ms.iter().any(|m| retiring.contains(&m.entity)))
        {
            return Err(StructuralError::Conflict);
        }
        let mut moves = vec![];
        let mut retires = vec![];
        let mut spawns = vec![];
        for op in structural {
            match op {
                Structural::Demography(_) => {}
                Structural::Relocate { entity, presence } => {
                    let h = self.handle(*entity)?;
                    let kind = self.record(*entity).ok_or(WorldError::UnknownEntity)?.kind;
                    let old = self.presence(*entity)?;
                    if old == *presence {
                        continue;
                    }
                    if matches!(kind, Kind::Province | Kind::Settlement) {
                        return Err(WorldError::ImmutableAnchor.into());
                    }
                    self.check_presence(kind, Some(*entity), *presence)?;
                    if matches!(presence,Presence::At(id) if retiring.contains(id)) {
                        return Err(StructuralError::Conflict);
                    }
                    moves.push((*entity, h, old, *presence));
                }
                Structural::Retire { entity, reason } => {
                    let h = self.handle(*entity)?;
                    let old = self.presence(*entity)?;
                    if reason.trim().is_empty() {
                        return Err(WorldError::EmptyReason.into());
                    }
                    if self.population.count_at(*entity) != 0
                        || self.places.get(entity).is_some_and(|s| !s.is_empty())
                    {
                        return Err(WorldError::Occupied.into());
                    }
                    retires.push((*entity, h, old, reason.clone()));
                }
                Structural::Spawn {
                    key,
                    kind,
                    name,
                    presence,
                } => {
                    if name.trim().is_empty() {
                        return Err(WorldError::InvalidName.into());
                    }
                    self.check_presence(*kind, None, *presence)?;
                    if matches!(presence,Presence::At(id) if retiring.contains(id)) {
                        return Err(StructuralError::Conflict);
                    }
                    spawns.push((*key, *kind, name.clone(), *presence));
                }
            }
        }
        let changes_pop = structural
            .iter()
            .any(|op| matches!(op, Structural::Demography(_)))
            || touched
                .iter()
                .any(|&id| self.population.member(id).is_some());
        let population = if changes_pop {
            let mut population = self.population.clone();
            for op in structural {
                let Structural::Demography(change) = *op else {
                    continue;
                };
                use population::Change::*;
                let (place, destination) = match change {
                    Birth { cohort, .. } | Death { cohort, .. } => (cohort.place, None),
                    Name { person, cohort } => {
                        if touched.contains(&person)
                            || self.record(person).map(|record| record.kind)
                                != Some(Kind::Character)
                            || self.presence(person)? != Presence::At(cohort.place)
                        {
                            return Err(StructuralError::Conflict);
                        }
                        (cohort.place, None)
                    }
                    Migrate { from, to, .. } => (from.place, Some(to.place)),
                };
                for place in std::iter::once(place).chain(destination) {
                    self.live_settlement(place)?;
                    if retiring.contains(&place) {
                        return Err(StructuralError::Conflict);
                    }
                }
                population.apply(change)?;
            }
            for &(id, _, _, new) in &moves {
                if population.member(id).is_some() {
                    let Presence::At(place) = new else {
                        return Err(StructuralError::Conflict);
                    };
                    self.live_settlement(place)?;
                    population.move_named(id, place)?;
                }
            }
            for &(id, _, _, _) in &retires {
                if population.member(id).is_some() {
                    population.retire_named(id)?;
                }
            }
            Some(Box::new(population))
        } else {
            None
        };
        moves.sort_by_key(|x| x.0);
        retires.sort_by_key(|x| x.0);
        spawns.sort_by_key(|x| x.0);
        let ids = self.registry.preview_spawn(spawns.len())?;
        let spawns: Vec<_> = spawns
            .into_iter()
            .zip(ids)
            .map(|((k, kind, name, p), id)| (k, kind, name, p, id))
            .collect();
        let revision = if at != self.now
            || !components.is_empty()
            || !moves.is_empty()
            || !retires.is_empty()
            || !spawns.is_empty()
            || population.is_some()
        {
            self.next_revision()?
        } else {
            self.revision
        };
        Ok(PreparedWorld {
            population,
            instance: self.registry.instance(),
            opening: self.revision,
            revision,
            at,
            components,
            moves,
            retires,
            spawns,
        })
    }
    pub(crate) fn validate_event(&self, p: &PreparedWorld) -> Result<(), StructuralError> {
        if p.instance != self.registry.instance() {
            return Err(ComponentError::ForeignSnapshot.into());
        }
        if p.opening != self.revision {
            return Err(ComponentError::StaleSnapshot.into());
        }
        Ok(())
    }
    pub(crate) fn apply_event(&mut self, p: PreparedWorld) {
        self.apply_components(p.components);
        for (id, h, old, new) in p.moves {
            self.remove_index(id, old);
            self.presence.replace(h, new).expect("prepared presence");
            self.add_index(id, new);
        }
        // Allocate first, matching opening capacity; retirements are not needed to fund allocation.
        for (_, kind, name, presence, expected) in p.spawns {
            let (id, h) = self.registry.spawn(kind, name, p.at);
            assert_eq!(id, expected);
            self.presence.insert_new(h, presence);
            self.add_index(id, presence);
        }
        for (id, h, old, reason) in p.retires {
            self.remove_index(id, old);
            self.presence.remove(h).expect("prepared presence");
            self.vitality.remove(h);
            self.durability.remove(h);
            self.classification.remove(h);
            self.registry.retire(id, h, p.at, reason);
        }
        if let Some(population) = p.population {
            self.population = *population;
        }
        self.revision = p.revision;
        self.now = p.at;
    }
}

impl World {
    pub(crate) fn checkpoint(&self) -> crate::checkpoint::WorldState {
        use crate::checkpoint::{EntityRow, WorldState};
        let rows = self
            .records()
            .map(|r| {
                let h = r.handle;
                EntityRow {
                    id: r.id,
                    kind: r.kind,
                    name: r.name.clone(),
                    created: r.created_at,
                    retirement: r.retirement.clone(),
                    presence: h.and_then(|h| self.presence.get(h).copied()),
                    origin: self.origin(r.id).cloned(),
                    vitality: h.and_then(|h| self.vitality.get(h).copied()),
                    durability: h.and_then(|h| self.durability.get(h).copied()),
                    classification: h.and_then(|h| self.classification.get(h).cloned()),
                }
            })
            .collect();
        WorldState {
            population: self.population.clone(),
            revision: self.revision,
            at: self.now,
            next: self.registry.next_id(),
            rows,
        }
    }
    pub(crate) fn restore(
        key: WorldKey,
        state: crate::checkpoint::WorldState,
    ) -> Result<Self, WorldError> {
        let mut world = Self::new(key);
        world.population = state.population;
        let mut previous = Instant::new(0);
        for r in &state.rows {
            if r.created < previous
                || r.created > state.at
                || r.retirement.as_ref().is_some_and(|x| x.at > state.at)
            {
                return Err(WorldError::Invariant);
            }
            world.registry.restore_record(
                r.id,
                r.kind,
                r.name.clone(),
                r.created,
                r.retirement.clone(),
            )?;
            previous = r.created;
        }
        if world.registry.next_id() != state.next || (state.revision == 0 && !state.rows.is_empty())
        {
            return Err(WorldError::Invariant);
        }
        for r in state.rows {
            if let Some(o) = r.origin {
                world.origins.preflight(r.id, r.kind, &o)?;
                world.origins.bind(r.id, o);
            }
            if r.retirement.is_some() {
                if r.presence.is_some()
                    || r.vitality.is_some()
                    || r.durability.is_some()
                    || r.classification.is_some()
                {
                    return Err(WorldError::Invariant);
                }
                continue;
            }
            let h = world.handle(r.id)?;
            let p = r.presence.ok_or(WorldError::Invariant)?;
            world.check_presence(r.kind, Some(r.id), p)?;
            world.presence.insert_new(h, p);
            world.add_index(r.id, p);
            if let Some(v) = r.vitality {
                if !Value::Vitality(v).valid(r.kind) {
                    return Err(WorldError::Invariant);
                }
                world.vitality.insert_new(h, v);
            }
            if let Some(v) = r.durability {
                if !Value::Durability(v).valid(r.kind) {
                    return Err(WorldError::Invariant);
                }
                world.durability.insert_new(h, v);
            }
            if let Some(v) = r.classification {
                if !Value::Classification(v.clone()).valid(r.kind) {
                    return Err(WorldError::Invariant);
                }
                world.classification.insert_new(h, v);
            }
        }
        world.now = state.at;
        world.revision = state.revision;
        world.validate()?;
        Ok(world)
    }
}
