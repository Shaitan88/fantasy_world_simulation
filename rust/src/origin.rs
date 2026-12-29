//! Optional cold provenance; survives retirement. No actual legacy importer.
use crate::entity::{EntityId, Kind, WorldError};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct LegacyOrigin {
    pub source: String,
    pub schema: u32,
    pub kind: Kind,
    pub legacy_id: u64,
}
#[derive(Debug, Default)]
pub(crate) struct Origins {
    by_entity: BTreeMap<EntityId, LegacyOrigin>,
    by_origin: BTreeMap<LegacyOrigin, EntityId>,
}
impl Origins {
    pub(crate) fn len(&self) -> usize {
        self.by_entity.len()
    }
    pub(crate) fn get(&self, id: EntityId) -> Option<&LegacyOrigin> {
        self.by_entity.get(&id)
    }
    pub(crate) fn lookup(&self, origin: &LegacyOrigin) -> Option<EntityId> {
        self.by_origin.get(origin).copied()
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = (EntityId, &LegacyOrigin)> {
        self.by_entity.iter().map(|(&id, k)| (id, k))
    }
    pub(crate) fn preflight(
        &self,
        id: EntityId,
        kind: Kind,
        o: &LegacyOrigin,
    ) -> Result<(), WorldError> {
        if o.source.trim().is_empty() || o.schema == 0 || o.kind != kind {
            return Err(WorldError::InvalidOrigin);
        }
        if self.by_entity.contains_key(&id) || self.by_origin.contains_key(o) {
            return Err(WorldError::DuplicateOrigin);
        }
        Ok(())
    }
    pub(crate) fn bind(&mut self, id: EntityId, o: LegacyOrigin) {
        self.by_origin.insert(o.clone(), id);
        self.by_entity.insert(id, o);
    }
    pub(crate) fn validate(&self) -> Result<(), WorldError> {
        if self.by_entity.len() != self.by_origin.len() {
            return Err(WorldError::Invariant);
        }
        for (&id, o) in &self.by_entity {
            if o.source.trim().is_empty() || o.schema == 0 || self.lookup(o) != Some(id) {
                return Err(WorldError::Invariant);
            }
        }
        Ok(())
    }
}
