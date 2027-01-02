//! Deterministic agenda. No gameplay callbacks or mutation of World inside this module.
use crate::entity::EntityId;
use crate::time::{Instant, Span};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct EventKey {
    pub source: u64,
    pub serial: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum EventKind {
    Signal = 1,
    JourneyArrival = 2,
    BattleRound = 3,
    EconomicCycle = 4,
    ClimateCycle = 5,
    ContractDeadline = 6,
    ContractInspect = 7,
    CargoArrival = 8,
    ProductionComplete = 9,
    ReserveExpiry = 10,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Repeat {
    pub every: Span,
    pub remaining: Option<u64>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventSpec {
    pub key: EventKey,
    pub at: Instant,
    pub phase: u16,
    pub kind: EventKind,
    pub subject: Option<EntityId>,
    pub repeat: Option<Repeat>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Event {
    pub spec: EventSpec,
    pub occurrence: u64,
}
type Order = (Instant, u16, EventKey);
impl Event {
    fn order(self) -> Order {
        (self.spec.at, self.spec.phase, self.spec.key)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edit {
    Schedule(EventSpec),
    Cancel(EventKey),
    Reschedule {
        key: EventKey,
        at: Instant,
        phase: u16,
    },
}
impl Edit {
    fn key(self) -> EventKey {
        match self {
            Self::Schedule(s) => s.key,
            Self::Cancel(k) => k,
            Self::Reschedule { key, .. } => key,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueError {
    InvalidKey,
    InvalidRepeat,
    Past,
    CausalOrder,
    DuplicateKey,
    DuplicateEdit,
    MissingEvent,
    CurrentEvent,
    ForeignTicket,
    StaleTicket,
    DueEvents,
    InstantLimit,
    Overflow,
    Invariant,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    instance: u64,
    revision: u64,
    event: Event,
}
impl Ticket {
    pub fn event(&self) -> Event {
        self.event
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    Continue,
    Stop,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Progress {
    pub processed: usize,
    pub reached_target: bool,
}
#[derive(Debug)]
pub(crate) struct PreparedAgenda {
    instance: u64,
    opening: u64,
    revision: u64,
    at: Instant,
    edits: Vec<Edit>,
    finish: Option<(Event, Option<Event>, u64)>,
}
#[cfg(any(windows, target_os = "linux"))]
impl PreparedAgenda {
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}
#[derive(Debug)]
pub struct Agenda {
    now: Instant,
    revision: u64,
    instance: u64,
    frontier: Option<Order>,
    count_at_instant: u64,
    max_at_instant: u64,
    ordered: BTreeMap<Order, Event>,
    pending: BTreeMap<EventKey, Event>,
    used: BTreeSet<EventKey>,
}
impl Agenda {
    pub fn new(max_at_instant: u64) -> Result<Self, QueueError> {
        if max_at_instant == 0 {
            return Err(QueueError::InstantLimit);
        }
        let instance = crate::runtime_id::next(&NEXT_INSTANCE).map_err(|_| QueueError::Overflow)?;
        Ok(Self {
            now: Instant::new(0),
            revision: 0,
            instance,
            frontier: None,
            count_at_instant: 0,
            max_at_instant,
            ordered: BTreeMap::new(),
            pending: BTreeMap::new(),
            used: BTreeSet::new(),
        })
    }
    pub fn now(&self) -> Instant {
        self.now
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub fn used_count(&self) -> usize {
        self.used.len()
    }
    pub fn pending(&self) -> impl Iterator<Item = &Event> {
        self.ordered.values()
    }
    pub fn get(&self, key: EventKey) -> Option<&Event> {
        self.pending.get(&key)
    }
    fn next_revision(&self) -> Result<u64, QueueError> {
        self.revision.checked_add(1).ok_or(QueueError::Overflow)
    }
    fn validate_spec(s: EventSpec) -> Result<(), QueueError> {
        if s.key.source == 0 || s.key.serial == 0 {
            return Err(QueueError::InvalidKey);
        }
        if s.repeat
            .is_some_and(|r| r.every.seconds() == 0 || r.remaining == Some(0))
        {
            return Err(QueueError::InvalidRepeat);
        }
        Ok(())
    }
    fn check_new(e: Event, now: Instant, frontier: Option<Order>) -> Result<(), QueueError> {
        Self::validate_spec(e.spec)?;
        if e.spec.at < now {
            return Err(QueueError::Past);
        }
        // Newly inserted work at same instant must be in a later phase.
        if frontier.is_some_and(|(t, p, _)| e.spec.at == t && e.spec.phase <= p) {
            return Err(QueueError::CausalOrder);
        }
        Ok(())
    }
    fn insert(&mut self, e: Event) {
        assert!(self.ordered.insert(e.order(), e).is_none());
        assert!(self.pending.insert(e.spec.key, e).is_none());
    }
    fn remove(&mut self, key: EventKey) -> Event {
        let e = self.pending.remove(&key).expect("preflight key");
        assert_eq!(self.ordered.remove(&e.order()), Some(e));
        e
    }
    /// Changes are independent by unique event key; no partial apply for expected errors.
    fn preflight(
        &self,
        edits: &[Edit],
        now: Instant,
        frontier: Option<Order>,
        current: Option<EventKey>,
    ) -> Result<Vec<Edit>, QueueError> {
        let mut sorted = edits.to_vec();
        sorted.sort_by_key(|e| e.key());
        let mut seen = BTreeSet::new();
        for &edit in &sorted {
            let k = edit.key();
            if !seen.insert(k) {
                return Err(QueueError::DuplicateEdit);
            }
            if Some(k) == current {
                return Err(QueueError::CurrentEvent);
            }
            match edit {
                Edit::Schedule(s) => {
                    if self.used.contains(&k) {
                        return Err(QueueError::DuplicateKey);
                    }
                    Self::check_new(
                        Event {
                            spec: s,
                            occurrence: 0,
                        },
                        now,
                        frontier,
                    )?;
                }
                Edit::Cancel(_) => {
                    if !self.pending.contains_key(&k) {
                        return Err(QueueError::MissingEvent);
                    }
                }
                Edit::Reschedule { at, phase, .. } => {
                    let mut e = *self.pending.get(&k).ok_or(QueueError::MissingEvent)?;
                    if e.spec.at == at && e.spec.phase == phase {
                        continue;
                    }
                    e.spec.at = at;
                    e.spec.phase = phase;
                    Self::check_new(e, now, frontier)?;
                }
            }
        }
        Ok(sorted)
    }
    fn apply(&mut self, sorted: Vec<Edit>) -> usize {
        let mut count = 0;
        for edit in sorted {
            match edit {
                Edit::Schedule(s) => {
                    assert!(self.used.insert(s.key));
                    self.insert(Event {
                        spec: s,
                        occurrence: 0,
                    });
                }
                Edit::Cancel(k) => {
                    self.remove(k);
                }
                Edit::Reschedule { key, at, phase } => {
                    let old = self.pending[&key];
                    if old.spec.at == at && old.spec.phase == phase {
                        continue;
                    }
                    let mut e = self.remove(key);
                    e.spec.at = at;
                    e.spec.phase = phase;
                    self.insert(e);
                }
            }
            count += 1;
        }
        count
    }
    pub fn edit(&mut self, edits: &[Edit]) -> Result<usize, QueueError> {
        let sorted = self.preflight(edits, self.now, self.frontier, None)?;
        if sorted.iter().all(|edit| match *edit {
            Edit::Reschedule { key, at, phase } => {
                let e = self.pending[&key];
                e.spec.at == at && e.spec.phase == phase
            }
            _ => false,
        }) {
            return Ok(0);
        }
        let revision = self.next_revision()?;
        let changed = self.apply(sorted);
        self.revision = revision;
        Ok(changed)
    }
    /// Does not remove work. A handler can fail or retry without losing the event.
    pub fn peek_due(&self, until: Instant) -> Result<Option<Ticket>, QueueError> {
        if until < self.now {
            return Err(QueueError::Past);
        }
        Ok(self.ordered.first_key_value().and_then(|(_, e)| {
            if e.spec.at <= until {
                Some(Ticket {
                    instance: self.instance,
                    revision: self.revision,
                    event: *e,
                })
            } else {
                None
            }
        }))
    }
    fn recurrence(e: Event, disposition: Disposition) -> Result<Option<Event>, QueueError> {
        if disposition == Disposition::Stop {
            return Ok(None);
        }
        let Some(r) = e.spec.repeat else {
            return Ok(None);
        };
        let mut next = e;
        next.occurrence = e.occurrence.checked_add(1).ok_or(QueueError::Overflow)?;
        next.spec.at = e.spec.at.checked_add(r.every).ok_or(QueueError::Overflow)?;
        next.spec.repeat = match r.remaining {
            Some(1) => None,
            Some(n) => Some(Repeat {
                remaining: Some(n - 1),
                ..r
            }),
            None => Some(r),
        };
        Ok(Some(next))
    }
    /// One event + its queue edits commit together. Not yet a cross-domain World transaction.
    pub fn finish(
        &mut self,
        ticket: &Ticket,
        disposition: Disposition,
        edits: &[Edit],
    ) -> Result<(), QueueError> {
        let p = self.prepare_finish(ticket, disposition, edits)?;
        self.apply_prepared(p);
        Ok(())
    }
    pub(crate) fn prepare_finish(
        &self,
        ticket: &Ticket,
        disposition: Disposition,
        edits: &[Edit],
    ) -> Result<PreparedAgenda, QueueError> {
        if ticket.instance != self.instance {
            return Err(QueueError::ForeignTicket);
        }
        if ticket.revision != self.revision
            || self.ordered.first_key_value().map(|(_, e)| *e) != Some(ticket.event)
        {
            return Err(QueueError::StaleTicket);
        }
        let e = ticket.event;
        let order = e.order();
        let same = self.frontier.is_some_and(|(t, _, _)| t == e.spec.at);
        let count = if same {
            self.count_at_instant
                .checked_add(1)
                .ok_or(QueueError::InstantLimit)?
        } else {
            1
        };
        if count > self.max_at_instant {
            return Err(QueueError::InstantLimit);
        }
        let repeat = Self::recurrence(e, disposition)?;
        let sorted = self.preflight(edits, e.spec.at, Some(order), Some(e.spec.key))?;
        let revision = self.next_revision()?;
        Ok(PreparedAgenda {
            instance: self.instance,
            opening: self.revision,
            revision,
            at: e.spec.at,
            edits: sorted,
            finish: Some((e, repeat, count)),
        })
    }
    pub(crate) fn prepare_idle(
        &self,
        until: Instant,
        edits: &[Edit],
    ) -> Result<PreparedAgenda, QueueError> {
        if until < self.now {
            return Err(QueueError::Past);
        }
        if self
            .ordered
            .first_key_value()
            .is_some_and(|(_, e)| e.spec.at <= until)
        {
            return Err(QueueError::DueEvents);
        }
        let sorted = self.preflight(edits, until, self.frontier, None)?;
        let changed = sorted.iter().any(|edit| match *edit {
            Edit::Reschedule { key, at, phase } => {
                let e = self.pending[&key];
                e.spec.at != at || e.spec.phase != phase
            }
            _ => true,
        });
        let revision = if until != self.now || changed {
            self.next_revision()?
        } else {
            self.revision
        };
        Ok(PreparedAgenda {
            instance: self.instance,
            opening: self.revision,
            revision,
            at: until,
            edits: sorted,
            finish: None,
        })
    }
    pub(crate) fn validate_prepared(&self, p: &PreparedAgenda) -> Result<(), QueueError> {
        if p.instance != self.instance {
            return Err(QueueError::ForeignTicket);
        }
        if p.opening != self.revision {
            return Err(QueueError::StaleTicket);
        }
        Ok(())
    }
    pub(crate) fn apply_prepared(&mut self, p: PreparedAgenda) {
        if let Some((e, repeat, count)) = p.finish {
            self.remove(e.spec.key);
            self.apply(p.edits);
            if let Some(next) = repeat {
                self.insert(next);
            }
            self.frontier = Some(e.order());
            self.count_at_instant = count;
        } else {
            self.apply(p.edits);
        }
        self.now = p.at;
        self.revision = p.revision;
    }
    /// Only jumps over intervals with no due events, never discards pending work.
    pub fn advance_idle(&mut self, until: Instant) -> Result<(), QueueError> {
        if until < self.now {
            return Err(QueueError::Past);
        }
        if self
            .ordered
            .first_key_value()
            .is_some_and(|(_, e)| e.spec.at <= until)
        {
            return Err(QueueError::DueEvents);
        }
        if until != self.now {
            self.revision = self.next_revision()?;
            self.now = until;
        }
        Ok(())
    }
    /// Bounded driver. Handler must produce queue intents only (no external side effects).
    /// Earlier successful events remain committed if a later handler returns an error.
    pub fn run_until<F>(
        &mut self,
        until: Instant,
        budget: usize,
        mut handler: F,
    ) -> Result<Progress, QueueError>
    where
        F: FnMut(Event) -> Result<(Disposition, Vec<Edit>), QueueError>,
    {
        let mut processed = 0;
        loop {
            let Some(ticket) = self.peek_due(until)? else {
                self.advance_idle(until)?;
                return Ok(Progress {
                    processed,
                    reached_target: true,
                });
            };
            if processed == budget {
                return Ok(Progress {
                    processed,
                    reached_target: false,
                });
            }
            let (disposition, edits) = handler(ticket.event())?;
            self.finish(&ticket, disposition, &edits)?;
            processed += 1;
        }
    }
    pub fn validate(&self) -> Result<(), QueueError> {
        if self.ordered.len() != self.pending.len() || self.count_at_instant > self.max_at_instant {
            return Err(QueueError::Invariant);
        }
        if self.frontier.is_none() != (self.count_at_instant == 0)
            || self
                .frontier
                .is_some_and(|(t, _, k)| t > self.now || !self.used.contains(&k))
        {
            return Err(QueueError::Invariant);
        }
        for (&key, &e) in &self.pending {
            if key != e.spec.key
                || !self.used.contains(&key)
                || self.ordered.get(&e.order()) != Some(&e)
                || e.spec.at < self.now
                || self.frontier.is_some_and(|f| e.order() <= f)
                || Self::validate_spec(e.spec).is_err()
            {
                return Err(QueueError::Invariant);
            }
        }
        Ok(())
    }
}

impl Agenda {
    pub(crate) fn checkpoint(&self) -> crate::checkpoint::AgendaState {
        crate::checkpoint::AgendaState {
            revision: self.revision,
            at: self.now,
            frontier: self.frontier,
            count: self.count_at_instant,
            limit: self.max_at_instant,
            pending: self.pending().copied().collect(),
            used: self.used.clone(),
        }
    }
    pub(crate) fn restore(state: crate::checkpoint::AgendaState) -> Result<Self, QueueError> {
        let mut a = Self::new(state.limit)?;
        a.now = state.at;
        a.revision = state.revision;
        a.frontier = state.frontier;
        a.count_at_instant = state.count;
        a.used = state.used;
        if a.used.iter().any(|k| k.source == 0 || k.serial == 0) {
            return Err(QueueError::InvalidKey);
        }
        let mut last = None;
        for e in state.pending {
            if last.is_some_and(|o| o >= e.order())
                || a.pending.contains_key(&e.spec.key)
                || !a.used.contains(&e.spec.key)
            {
                return Err(QueueError::Invariant);
            }
            last = Some(e.order());
            a.insert(e);
        }
        a.validate()?;
        Ok(a)
    }
}
