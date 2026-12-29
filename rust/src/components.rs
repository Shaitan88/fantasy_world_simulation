//! Versioned component identities, immutable projections, and scoped mutation intents.
use crate::entity::{EntityId, Kind, WorldError};
use crate::origin::LegacyOrigin;
use crate::time::Instant;
use crate::world::Presence;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[repr(u16)]
pub enum ComponentId {
    Presence = 1,
    LegacyOrigin = 2,
    Vitality = 3,
    Durability = 4,
    Classification = 5,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lifecycle {
    MandatoryActive,
    Historical,
    OptionalActive,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Descriptor {
    pub id: ComponentId,
    pub key: &'static str,
    pub schema: u16,
    pub lifecycle: Lifecycle,
    pub kinds: &'static [Kind],
}
const ALL: &[Kind] = &[
    Kind::Province,
    Kind::Settlement,
    Kind::Character,
    Kind::Household,
    Kind::Cohort,
    Kind::Polity,
    Kind::Organization,
    Kind::Enterprise,
    Kind::Army,
    Kind::Item,
    Kind::Creature,
];
pub const CATALOG: [Descriptor; 5] = [
    Descriptor {
        id: ComponentId::Presence,
        key: "core.presence",
        schema: 1,
        lifecycle: Lifecycle::MandatoryActive,
        kinds: ALL,
    },
    Descriptor {
        id: ComponentId::LegacyOrigin,
        key: "core.legacy_origin",
        schema: 1,
        lifecycle: Lifecycle::Historical,
        kinds: ALL,
    },
    Descriptor {
        id: ComponentId::Vitality,
        key: "core.vitality",
        schema: 1,
        lifecycle: Lifecycle::OptionalActive,
        kinds: &[Kind::Character, Kind::Creature],
    },
    Descriptor {
        id: ComponentId::Durability,
        key: "core.durability",
        schema: 1,
        lifecycle: Lifecycle::OptionalActive,
        kinds: &[Kind::Item],
    },
    Descriptor {
        id: ComponentId::Classification,
        key: "core.classification",
        schema: 1,
        lifecycle: Lifecycle::OptionalActive,
        kinds: &[Kind::Character, Kind::Creature, Kind::Item],
    },
];
impl ComponentId {
    pub fn descriptor(self) -> &'static Descriptor {
        &CATALOG[self as usize - 1]
    }
    pub fn from_code(code: u16) -> Option<Self> {
        CATALOG.iter().find(|d| d.id as u16 == code).map(|d| d.id)
    }
    pub fn writable(self) -> bool {
        self.descriptor().lifecycle == Lifecycle::OptionalActive
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Vitality {
    pub current: u64,
    pub maximum: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Durability {
    pub basis_points: u16,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Classification {
    pub definition: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    Presence(Presence),
    LegacyOrigin(LegacyOrigin),
    Vitality(Vitality),
    Durability(Durability),
    Classification(Classification),
}
impl Value {
    pub fn id(&self) -> ComponentId {
        match self {
            Self::Presence(_) => ComponentId::Presence,
            Self::LegacyOrigin(_) => ComponentId::LegacyOrigin,
            Self::Vitality(_) => ComponentId::Vitality,
            Self::Durability(_) => ComponentId::Durability,
            Self::Classification(_) => ComponentId::Classification,
        }
    }
    pub(crate) fn valid(&self, kind: Kind) -> bool {
        if !self.id().descriptor().kinds.contains(&kind) {
            return false;
        }
        match self {
            Self::Vitality(v) => v.maximum > 0 && v.current <= v.maximum,
            Self::Durability(v) => v.basis_points <= 10000,
            Self::Classification(v) => {
                let valid = |s: &str| {
                    !s.is_empty()
                        && s.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                        })
                };
                v.definition.len() <= 128
                    && v.definition
                        .split_once(':')
                        .is_some_and(|(a, b)| valid(a) && valid(b))
            }
            _ => true,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentError {
    AccessDenied,
    StaleSnapshot,
    ForeignSnapshot,
    OutsideScope,
    DuplicateMutation,
    ConflictingPlans,
    InvalidComponent,
    MissingComponent,
    World(WorldError),
}
impl From<WorldError> for ComponentError {
    fn from(e: WorldError) -> Self {
        Self::World(e)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessPlan {
    pub(crate) reads: BTreeSet<ComponentId>,
    pub(crate) writes: BTreeSet<ComponentId>,
}
impl AccessPlan {
    pub fn new(reads: &[ComponentId], writes: &[ComponentId]) -> Result<Self, ComponentError> {
        if writes.iter().any(|c| !c.writable()) {
            return Err(ComponentError::AccessDenied);
        }
        Ok(Self {
            reads: reads.iter().copied().collect(),
            writes: writes.iter().copied().collect(),
        })
    }
    pub fn conflicts(&self, other: &Self) -> bool {
        !self.writes.is_disjoint(&other.writes)
            || !self.writes.is_disjoint(&other.reads)
            || !other.writes.is_disjoint(&self.reads)
    }
}
/// Candidate domain, NOT the set of rows that happened to match a query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Scope {
    All,
    Entities(BTreeSet<EntityId>),
}
impl Scope {
    pub fn entities(ids: impl IntoIterator<Item = EntityId>) -> Self {
        Self::Entities(ids.into_iter().collect())
    }
    pub fn overlaps(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::All, Self::All) => true,
            (Self::All, Self::Entities(ids)) | (Self::Entities(ids), Self::All) => !ids.is_empty(),
            (Self::Entities(a), Self::Entities(b)) => !a.is_disjoint(b),
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub id: EntityId,
    pub kind: Kind,
    pub(crate) values: BTreeMap<ComponentId, Value>,
}
impl Row {
    pub fn projected_count(&self) -> usize {
        self.values.len()
    }
}
/// Detached projection, sorted by stable ID. A write permission never implies a read permission.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub(crate) instance: u64,
    pub(crate) revision: u64,
    pub(crate) plan: AccessPlan,
    pub(crate) scope: Scope,
    pub(crate) at: Instant,
    pub(crate) rows: Vec<Row>,
}
impl Snapshot {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn at(&self) -> Instant {
        self.at
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn vitality(&self, entity: EntityId) -> Result<Option<&Vitality>, ComponentError> {
        match self.get(entity, ComponentId::Vitality)? {
            None => Ok(None),
            Some(Value::Vitality(v)) => Ok(Some(v)),
            _ => unreachable!("typed projection"),
        }
    }
    pub fn durability(&self, entity: EntityId) -> Result<Option<&Durability>, ComponentError> {
        match self.get(entity, ComponentId::Durability)? {
            None => Ok(None),
            Some(Value::Durability(v)) => Ok(Some(v)),
            _ => unreachable!("typed projection"),
        }
    }
    pub fn classification(
        &self,
        entity: EntityId,
    ) -> Result<Option<&Classification>, ComponentError> {
        match self.get(entity, ComponentId::Classification)? {
            None => Ok(None),
            Some(Value::Classification(v)) => Ok(Some(v)),
            _ => unreachable!("typed projection"),
        }
    }
    pub fn get(
        &self,
        entity: EntityId,
        component: ComponentId,
    ) -> Result<Option<&Value>, ComponentError> {
        if !self.plan.reads.contains(&component) {
            return Err(ComponentError::AccessDenied);
        }
        let i = self
            .rows
            .binary_search_by_key(&entity, |r| r.id)
            .map_err(|_| ComponentError::OutsideScope)?;
        Ok(self.rows[i].values.get(&component))
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Set(Value),
    Remove(ComponentId),
}
impl Change {
    pub fn id(&self) -> ComponentId {
        match self {
            Self::Set(v) => v.id(),
            Self::Remove(id) => *id,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mutation {
    pub entity: EntityId,
    pub change: Change,
}
