//! Stable domain identity and ephemeral dense-storage leases.
use crate::time::Instant;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EntityId(u64);
impl EntityId {
    pub fn from_raw(value: u64) -> Option<Self> {
        if value == 0 {
            None
        } else {
            Some(Self(value))
        }
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct WorldKey(u64);
impl WorldKey {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EntityRef {
    pub world: WorldKey,
    pub id: EntityId,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Kind {
    Province,
    Settlement,
    Character,
    Household,
    Cohort,
    Polity,
    Organization,
    Enterprise,
    Army,
    Item,
    Creature,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Handle {
    pub(crate) world: WorldKey,
    pub(crate) instance: u64,
    pub(crate) slot: u32,
    pub(crate) generation: u32,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Retirement {
    pub at: Instant,
    pub reason: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub id: EntityId,
    pub kind: Kind,
    pub name: String,
    pub created_at: Instant,
    pub retirement: Option<Retirement>,
    pub(crate) handle: Option<Handle>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorldError {
    InvalidName,
    InvalidTime,
    InvalidPresence,
    UnknownEntity,
    Retired,
    Occupied,
    ImmutableAnchor,
    EmptyReason,
    InvalidOrigin,
    DuplicateOrigin,
    Exhausted,
    Invariant,
}
#[derive(Clone, Copy, Debug)]
struct Slot {
    generation: u32,
    id: Option<EntityId>,
}
#[derive(Debug)]
pub(crate) struct Registry {
    key: WorldKey,
    instance: u64,
    next: u64,
    records: BTreeMap<EntityId, Record>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    kinds: BTreeMap<Kind, BTreeSet<EntityId>>,
}
impl Registry {
    pub(crate) fn new(key: WorldKey) -> Self {
        Self {
            key,
            instance: crate::runtime_id::next(&NEXT_INSTANCE)
                .expect("runtime instance space exhausted"),
            next: 1,
            records: BTreeMap::new(),
            slots: vec![],
            free: vec![],
            kinds: BTreeMap::new(),
        }
    }
    pub(crate) fn instance(&self) -> u64 {
        self.instance
    }
    pub(crate) fn key(&self) -> WorldKey {
        self.key
    }
    pub(crate) fn get(&self, id: EntityId) -> Option<&Record> {
        self.records.get(&id)
    }
    pub(crate) fn records(&self) -> impl Iterator<Item = &Record> {
        self.records.values()
    }
    pub(crate) fn kind_ids(&self, k: Kind) -> Vec<EntityId> {
        self.kinds
            .get(&k)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }
    pub(crate) fn handle(&self, id: EntityId) -> Result<Handle, WorldError> {
        self.get(id)
            .ok_or(WorldError::UnknownEntity)?
            .handle
            .ok_or(WorldError::Retired)
    }
    pub(crate) fn resolve(&self, h: Handle) -> Option<EntityId> {
        if h.world != self.key || h.instance != self.instance {
            return None;
        }
        let slot = self.slots.get(h.slot as usize)?;
        if slot.generation == h.generation {
            slot.id
        } else {
            None
        }
    }
    pub(crate) fn preflight(&self) -> Result<(), WorldError> {
        self.next.checked_add(1).ok_or(WorldError::Exhausted)?;
        if self.free.is_empty() {
            u32::try_from(self.slots.len()).map_err(|_| WorldError::Exhausted)?;
        }
        Ok(())
    }
    /// Reserve no IDs yet: predict stable IDs and check opening capacity in bulk.
    pub(crate) fn preview_spawn(&self, count: usize) -> Result<Vec<EntityId>, WorldError> {
        let n = u64::try_from(count).map_err(|_| WorldError::Exhausted)?;
        let end = self.next.checked_add(n).ok_or(WorldError::Exhausted)?;
        let added = count.saturating_sub(self.free.len());
        if self.slots.len() as u128 + added as u128 > u32::MAX as u128 + 1 {
            return Err(WorldError::Exhausted);
        }
        Ok((self.next..end).map(EntityId).collect())
    }
    pub(crate) fn spawn(&mut self, kind: Kind, name: String, at: Instant) -> (EntityId, Handle) {
        let id = EntityId(self.next);
        self.next += 1;
        let slot = if let Some(n) = self.free.pop() {
            self.slots[n as usize].id = Some(id);
            n
        } else {
            let n = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 0,
                id: Some(id),
            });
            n
        };
        let h = Handle {
            world: self.key,
            instance: self.instance,
            slot,
            generation: self.slots[slot as usize].generation,
        };
        self.records.insert(
            id,
            Record {
                id,
                kind,
                name,
                created_at: at,
                retirement: None,
                handle: Some(h),
            },
        );
        self.kinds.entry(kind).or_default().insert(id);
        (id, h)
    }
    pub(crate) fn retire(&mut self, id: EntityId, h: Handle, at: Instant, reason: String) {
        let r = self.records.get_mut(&id).expect("preflight record");
        r.handle = None;
        r.retirement = Some(Retirement { at, reason });
        let s = self.kinds.get_mut(&r.kind).expect("kind index");
        s.remove(&id);
        if s.is_empty() {
            self.kinds.remove(&r.kind);
        }
        let slot = &mut self.slots[h.slot as usize];
        slot.id = None;
        if let Some(g) = slot.generation.checked_add(1) {
            slot.generation = g;
            self.free.push(h.slot)
        }
    }
    pub(crate) fn validate(&self) -> Result<(), WorldError> {
        let mut kinds: BTreeMap<Kind, BTreeSet<EntityId>> = BTreeMap::new();
        let free: BTreeSet<_> = self.free.iter().copied().collect();
        if free.len() != self.free.len() {
            return Err(WorldError::Invariant);
        }
        for &n in &free {
            if self.slots.get(n as usize).map(|s| s.id.is_some()) != Some(false) {
                return Err(WorldError::Invariant);
            }
        }
        for (&id, r) in &self.records {
            if r.id != id || id.0 == 0 || id.0 >= self.next {
                return Err(WorldError::Invariant);
            }
            match (r.handle, &r.retirement) {
                (Some(h), None) if self.resolve(h) == Some(id) => {
                    kinds.entry(r.kind).or_default().insert(id);
                }
                (None, Some(end)) if end.at >= r.created_at && !end.reason.trim().is_empty() => {}
                _ => return Err(WorldError::Invariant),
            }
        }
        for (i, s) in self.slots.iter().enumerate() {
            let slot = i as u32;
            match s.id {
                Some(id)
                    if self.records.get(&id).and_then(|r| r.handle)
                        == Some(Handle {
                            world: self.key,
                            instance: self.instance,
                            slot,
                            generation: s.generation,
                        }) => {}
                None if free.contains(&slot) || s.generation == u32::MAX => {}
                _ => return Err(WorldError::Invariant),
            }
        }
        if kinds != self.kinds {
            return Err(WorldError::Invariant);
        }
        Ok(())
    }
}

impl Registry {
    pub(crate) fn next_id(&self) -> u64 {
        self.next
    }
    /// Restore one contiguous persistent identity; allocate a fresh lease only for active rows.
    pub(crate) fn restore_record(
        &mut self,
        id: EntityId,
        kind: Kind,
        name: String,
        created: Instant,
        retirement: Option<Retirement>,
    ) -> Result<(), WorldError> {
        if id.raw() != self.next || name.trim().is_empty() {
            return Err(WorldError::Invariant);
        }
        if let Some(end) = retirement {
            if end.at < created || end.reason.trim().is_empty() {
                return Err(WorldError::Invariant);
            }
            self.next = self.next.checked_add(1).ok_or(WorldError::Exhausted)?;
            self.records.insert(
                id,
                Record {
                    id,
                    kind,
                    name,
                    created_at: created,
                    retirement: Some(end),
                    handle: None,
                },
            );
        } else {
            self.preflight()?;
            let (actual, _) = self.spawn(kind, name, created);
            if actual != id {
                return Err(WorldError::Invariant);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generation_exhaustion_burns_slot() {
        let mut r = Registry::new(WorldKey::new(1));
        let (id, mut h) = r.spawn(Kind::Item, "I".into(), Instant::new(0));
        h.generation = u32::MAX;
        r.slots[h.slot as usize].generation = h.generation;
        r.records.get_mut(&id).unwrap().handle = Some(h);
        r.retire(id, h, Instant::new(1), "burn".into());
        let (_, next) = r.spawn(Kind::Item, "N".into(), Instant::new(1));
        assert_ne!(h.slot, next.slot);
        assert_eq!(r.resolve(h), None);
        r.validate().unwrap();
    }
    #[test]
    fn id_exhaustion_preflight() {
        let mut r = Registry::new(WorldKey::new(1));
        r.next = u64::MAX;
        assert_eq!(r.preflight(), Err(WorldError::Exhausted));
        assert_eq!(r.records().count(), 0);
    }
}
