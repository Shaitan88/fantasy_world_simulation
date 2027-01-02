//! Shared reservation accounting. IDs are scoped to world and domain; no reuse.
//! A hold is an encumbrance, not a second balance. Releases never fund the same batch.
use crate::{
    contracts::ObligationId, entity::EntityId, ledger::AccountId, time::Instant, timeline::EventKey,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ReservationId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Expiry {
    pub at: Instant,
    pub event: EventKey,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Escrow {
    pub obligation: ObligationId,
    pub beneficiary: AccountId,
    pub agent: EntityId,
    pub successor: Option<EntityId>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Conditions {
    #[default]
    Untimed,
    Timed(Expiry),
    Escrow(Expiry, Escrow),
}

impl Conditions {
    pub fn expiry(self) -> Option<Expiry> {
        match self {
            Self::Untimed => None,
            Self::Timed(e) | Self::Escrow(e, _) => Some(e),
        }
    }
    pub fn escrow(self) -> Option<Escrow> {
        match self {
            Self::Escrow(_, escrow) => Some(escrow),
            _ => None,
        }
    }
    fn valid(self, at: Instant) -> bool {
        self.expiry().map_or(true, |expiry| {
            expiry.at > at && expiry.event.source != 0 && expiry.event.serial != 0
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reservation<K> {
    pub id: ReservationId,
    pub target: K,
    pub units: u64,
    pub created_at: Instant,
    pub conditions: Conditions,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HoldError {
    Invalid,
    Expired,
    Restricted,
    Duplicate,
    Unknown,
    Overdraw,
    UnmatchedClaim,
    InsufficientAvailable,
    Overflow,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Book<K: Ord> {
    active: BTreeMap<ReservationId, Reservation<K>>,
    used: BTreeSet<ReservationId>,
    totals: BTreeMap<K, u64>,
}
impl<K: Ord> Default for Book<K> {
    fn default() -> Self {
        Self {
            active: BTreeMap::new(),
            used: BTreeSet::new(),
            totals: BTreeMap::new(),
        }
    }
}
#[derive(Debug)]
pub(crate) struct Stage<K> {
    new: BTreeMap<ReservationId, Reservation<K>>,
    reductions: BTreeMap<ReservationId, u64>,
    added: BTreeMap<K, u128>,
    removed: BTreeMap<K, u128>,
    claimed: BTreeMap<K, u128>,
}
impl<K> Default for Stage<K> {
    fn default() -> Self {
        Self {
            new: BTreeMap::new(),
            reductions: BTreeMap::new(),
            added: BTreeMap::new(),
            removed: BTreeMap::new(),
            claimed: BTreeMap::new(),
        }
    }
}
#[derive(Debug)]
pub(crate) struct Delta<K> {
    new: BTreeMap<ReservationId, Reservation<K>>,
    reductions: BTreeMap<ReservationId, u64>,
    totals: BTreeMap<K, u64>,
}
pub(crate) fn add<K: Ord>(map: &mut BTreeMap<K, u128>, key: K, n: u128) -> Result<(), HoldError> {
    let x = map.entry(key).or_default();
    *x = x.checked_add(n).ok_or(HoldError::Overflow)?;
    Ok(())
}
impl<K: Ord + Copy> Book<K> {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn hot(&self) -> crate::checkpoint::hot::Holds<K> {
        crate::checkpoint::hot::Holds {
            active: self.reservations(),
            used: self.used.clone(),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn from_hot(
        state: crate::checkpoint::hot::Holds<K>,
        now: Instant,
    ) -> Result<Self, HoldError> {
        let mut book = Self {
            used: state.used,
            ..Self::default()
        };
        if book.used.contains(&ReservationId(0)) {
            return Err(HoldError::Invalid);
        }
        for r in state.active {
            if r.units == 0
                || r.created_at > now
                || !r.conditions.valid(r.created_at)
                || !book.used.contains(&r.id)
                || book.active.insert(r.id, r).is_some()
            {
                return Err(HoldError::Invalid);
            }
            let total = book.totals.entry(r.target).or_default();
            *total = total.checked_add(r.units).ok_or(HoldError::Overflow)?;
        }
        Ok(book)
    }
    pub fn get(&self, id: ReservationId) -> Option<Reservation<K>> {
        self.active.get(&id).copied()
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Reservation<K>> {
        self.active.values()
    }
    pub(crate) fn used(&self, id: ReservationId) -> bool {
        self.used.contains(&id)
    }
    pub fn total(&self, k: K) -> u64 {
        self.totals.get(&k).copied().unwrap_or(0)
    }
    pub fn reservations(&self) -> Vec<Reservation<K>> {
        self.active.values().copied().collect()
    }
    pub fn hold(
        &self,
        s: &mut Stage<K>,
        id: ReservationId,
        target: K,
        units: u64,
        at: Instant,
        conditions: Conditions,
    ) -> Result<(), HoldError> {
        if id.0 == 0 || units == 0 || !conditions.valid(at) {
            return Err(HoldError::Invalid);
        }
        if self.used.contains(&id) || s.new.contains_key(&id) {
            return Err(HoldError::Duplicate);
        }
        add(&mut s.added, target, units as u128)?;
        s.new.insert(
            id,
            Reservation {
                id,
                target,
                units,
                created_at: at,
                conditions,
            },
        );
        Ok(())
    }
    pub fn reduce(
        &self,
        s: &mut Stage<K>,
        id: ReservationId,
        units: u64,
        claim: bool,
        at: Instant,
    ) -> Result<K, HoldError> {
        let r = self.available_hold(id, at)?;
        if r.conditions.escrow().is_some() {
            return Err(HoldError::Restricted);
        }
        Self::reduce_record(s, r, units, claim)?;
        Ok(r.target)
    }

    pub(crate) fn available_hold(
        &self,
        id: ReservationId,
        at: Instant,
    ) -> Result<Reservation<K>, HoldError> {
        let r = self.get(id).ok_or(HoldError::Unknown)?;
        if r.conditions.expiry().is_some_and(|expiry| at >= expiry.at) {
            return Err(HoldError::Expired);
        }
        Ok(r)
    }

    pub(crate) fn capture(
        &self,
        s: &mut Stage<K>,
        id: ReservationId,
        units: u64,
        at: Instant,
    ) -> Result<K, HoldError> {
        let r = self.available_hold(id, at)?;
        if r.conditions.escrow().is_none() {
            return Err(HoldError::Restricted);
        }
        Self::reduce_record(s, r, units, true)?;
        Ok(r.target)
    }

    pub(crate) fn expire(
        &self,
        s: &mut Stage<K>,
        id: ReservationId,
        at: Instant,
    ) -> Result<(), HoldError> {
        let r = self.get(id).ok_or(HoldError::Unknown)?;
        if !r.conditions.expiry().is_some_and(|expiry| expiry.at == at) {
            return Err(HoldError::Invalid);
        }
        Self::reduce_record(s, r, r.units, false)
    }

    fn reduce_record(
        s: &mut Stage<K>,
        r: Reservation<K>,
        units: u64,
        claim: bool,
    ) -> Result<(), HoldError> {
        if units == 0 {
            return Err(HoldError::Invalid);
        }
        let n = s.reductions.entry(r.id).or_default();
        *n = n.checked_add(units).ok_or(HoldError::Overflow)?;
        if *n > r.units {
            return Err(HoldError::Overdraw);
        }
        add(&mut s.removed, r.target, units as u128)?;
        if claim {
            add(&mut s.claimed, r.target, units as u128)?;
        }
        Ok(())
    }
    /// gross is all physical outgoing quantity. Per-transaction claim matching is
    /// verified by the owner before this batch-level check.
    pub fn finish(
        &self,
        s: Stage<K>,
        gross: &BTreeMap<K, u128>,
        opening: impl Fn(K) -> Option<u64>,
    ) -> Result<Delta<K>, HoldError> {
        let keys: BTreeSet<_> = s
            .added
            .keys()
            .chain(s.removed.keys())
            .chain(gross.keys())
            .copied()
            .collect();
        let mut totals = BTreeMap::new();
        for k in keys {
            let old = self.total(k) as u128;
            let available = (opening(k).ok_or(HoldError::Unknown)? as u128)
                .checked_sub(old)
                .ok_or(HoldError::Overdraw)?;
            let spend = gross
                .get(&k)
                .copied()
                .unwrap_or(0)
                .checked_sub(s.claimed.get(&k).copied().unwrap_or(0))
                .ok_or(HoldError::UnmatchedClaim)?;
            let new = s.added.get(&k).copied().unwrap_or(0);
            if spend.checked_add(new).ok_or(HoldError::Overflow)? > available {
                return Err(HoldError::InsufficientAvailable);
            }
            let remaining = old
                .checked_sub(s.removed.get(&k).copied().unwrap_or(0))
                .ok_or(HoldError::Overdraw)?;
            totals.insert(
                k,
                u64::try_from(remaining.checked_add(new).ok_or(HoldError::Overflow)?)
                    .map_err(|_| HoldError::Overflow)?,
            );
        }
        Ok(Delta {
            new: s.new,
            reductions: s.reductions,
            totals,
        })
    }
    pub fn apply(&mut self, d: Delta<K>) {
        for (id, n) in d.reductions {
            let r = self.active.get_mut(&id).expect("prepared reservation");
            r.units -= n;
            if r.units == 0 {
                self.active.remove(&id);
            }
        }
        for (id, r) in d.new {
            assert!(self.used.insert(id));
            assert!(self.active.insert(id, r).is_none());
        }
        for (k, n) in d.totals {
            if n == 0 {
                self.totals.remove(&k);
            } else {
                self.totals.insert(k, n);
            }
        }
    }
    pub fn audit(&self, opening: impl Fn(K) -> Option<u64>) -> Result<(), HoldError> {
        let mut totals = BTreeMap::new();
        for (&id, r) in &self.active {
            if id != r.id || r.units == 0 || !self.used.contains(&id) {
                return Err(HoldError::Invalid);
            }
            let n = totals.entry(r.target).or_insert(0u64);
            *n = n.checked_add(r.units).ok_or(HoldError::Overflow)?;
        }
        if totals != self.totals {
            return Err(HoldError::Invalid);
        }
        for (k, n) in totals {
            if opening(k).ok_or(HoldError::Unknown)? < n {
                return Err(HoldError::Overdraw);
            }
        }
        Ok(())
    }
}
