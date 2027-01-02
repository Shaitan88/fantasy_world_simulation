//! Single owning coordinator for the five existing owners. No mutable owner escapes.
//! Atomic for expected validation failures, not allocation failure/crash/panic.
//! One event or idle command per commit; workers produce detached plans.
use crate::components::{Mutation, Snapshot};
use crate::composite::OpId;
use crate::entity::{EntityId, Kind, WorldError, WorldKey};
use crate::profile::{self, Phase, Profiler};
use crate::time::{Instant, Span};
use crate::timeline::{
    Agenda, Disposition, Edit, Event, EventKey, EventKind, EventSpec, PreparedAgenda, QueueError,
    Ticket,
};
use crate::world::{PreparedWorld, Structural, StructuralError, World};
use crate::{contracts as c, exchange, ledger as l, materials as m, property as p};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
use std::time::Instant as WallClock;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DueProgress {
    pub processed: usize,
    pub no_due_work: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Basis {
    instance: u64,
    revision: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revisions {
    pub world: u64,
    pub agenda: u64,
    pub money: u64,
    pub goods: u64,
    pub contracts: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    WorldMismatch,
    ClockMismatch,
    ForeignBasis,
    StaleBasis,
    Invalid,
    Duplicate,
    Reference,
    ProtectedPlace,
    WatchMismatch,
    IntentMismatch,
    IndependentConflict,
    Overflow,
    Invariant,
    World(WorldError),
    Structural(StructuralError),
    Queue(QueueError),
    Money(l::LedgerError),
    Goods(m::Error),
    Contract(c::Error),
    Exchange(exchange::Error),
}
impl From<WorldError> for Error {
    fn from(x: WorldError) -> Self {
        Self::World(x)
    }
}
impl From<StructuralError> for Error {
    fn from(x: StructuralError) -> Self {
        Self::Structural(x)
    }
}
impl From<QueueError> for Error {
    fn from(x: QueueError) -> Self {
        Self::Queue(x)
    }
}
impl From<l::LedgerError> for Error {
    fn from(x: l::LedgerError) -> Self {
        Self::Money(x)
    }
}
impl From<m::Error> for Error {
    fn from(x: m::Error) -> Self {
        Self::Goods(x)
    }
}
impl From<c::Error> for Error {
    fn from(x: c::Error) -> Self {
        Self::Contract(x)
    }
}
impl From<exchange::Error> for Error {
    fn from(x: exchange::Error) -> Self {
        Self::Exchange(x)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Event {
        ticket: Ticket,
        disposition: Disposition,
    },
    Idle {
        at: Instant,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cause {
    Event {
        event: Event,
        disposition: Disposition,
    },
    Idle,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReserveTarget {
    Money(crate::holds::ReservationId),
    Goods(crate::holds::ReservationId),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Watch {
    Reserve {
        target: ReserveTarget,
        due: Instant,
    },
    Production {
        order: l::TxId,
        finish: Instant,
    },
    Cargo {
        lot: m::LotId,
        arrival: Instant,
    },
    Deadline {
        obligation: c::ObligationId,
        due: Instant,
    },
    Inspect {
        obligation: c::ObligationId,
    },
}
impl Watch {
    fn protected(self) -> bool {
        matches!(
            self,
            Self::Cargo { .. } | Self::Production { .. } | Self::Reserve { .. }
        )
    }
    fn kind(self) -> EventKind {
        match self {
            Self::Reserve { .. } => EventKind::ReserveExpiry,
            Self::Cargo { .. } => EventKind::CargoArrival,
            Self::Production { .. } => EventKind::ProductionComplete,
            Self::Deadline { .. } => EventKind::ContractDeadline,
            Self::Inspect { .. } => EventKind::ContractInspect,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueIntent {
    Raw(Edit),
    Deadline {
        key: EventKey,
        obligation: c::ObligationId,
        phase: u16,
    },
    Inspect {
        key: EventKey,
        obligation: c::ObligationId,
        at: Instant,
        phase: u16,
    },
}
#[derive(Clone, Debug)]
pub struct ComponentBatch {
    pub snapshot: Snapshot,
    pub mutations: Vec<Mutation>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Economy {
    None,
    Direct {
        money: Option<l::Authorized>,
        goods: Option<m::Transaction>,
    },
    Contract(c::Command),
    Independent(IndependentEconomy),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndependentEconomy(pub(crate) Vec<(crate::composite::OpId, EconomicAction)>);

struct IndependentParts<'a> {
    money: Vec<&'a l::Authorized>,
    goods: Vec<&'a m::Transaction>,
    contracts: Vec<ContractPart<'a>>,
    joint: bool,
}
enum ContractPart<'a> {
    Plain(&'a c::Command),
    Secured(&'a SecuredLoan),
}
impl<'a> ContractPart<'a> {
    fn primary(&self) -> &'a c::Command {
        match self {
            Self::Plain(tx) => tx,
            Self::Secured(bundle) => &bundle.loan,
        }
    }
}

struct EconomicAccess {
    money_writer: bool,
    goods_writer: bool,
    money_reader: bool,
    goods_reader: bool,
}

impl EconomicAccess {
    fn new(parts: &IndependentParts<'_>) -> Self {
        Self {
            money_writer: !parts.money.is_empty(),
            goods_writer: !parts.goods.is_empty(),
            money_reader: false,
            goods_reader: false,
        }
    }

    fn claim(&mut self, action: &c::Action, security: Option<c::Security>) -> Result<(), Error> {
        let money_write = matches!(
            action,
            c::Action::OpenLoan { .. } | c::Action::Pay { .. } | c::Action::PayEscrow { .. }
        );
        let goods_write = matches!(action, c::Action::Deliver { .. });
        let money_read = matches!(security, Some(c::Security::MoneyHold(_)));
        let goods_read = matches!(
            security,
            Some(c::Security::GoodsHold(_) | c::Security::Lien(_))
        );
        if (money_write && (self.money_writer || self.money_reader))
            || (goods_write && (self.goods_writer || self.goods_reader))
            || (money_read && self.money_writer)
            || (goods_read && self.goods_writer)
        {
            return Err(Error::IndependentConflict);
        }
        self.money_writer |= money_write;
        self.goods_writer |= goods_write;
        self.money_reader |= money_read;
        self.goods_reader |= goods_read;
        Ok(())
    }
}

/// Reconstruct opening pledge keys for conflict checks on a restored history.
/// The contract owner's replay separately proves the rest of the agreement state.
#[derive(Default)]
struct PledgeHistory {
    by_obligation: BTreeMap<c::ObligationId, c::Security>,
    keys: BTreeSet<c::Security>,
}

impl PledgeHistory {
    fn record(&mut self, action: &c::Action) {
        match *action {
            c::Action::Attach { obligation, key } => {
                self.by_obligation.insert(obligation, key);
                self.keys.insert(key);
            }
            c::Action::Detach { obligation } => {
                if let Some(key) = self.by_obligation.remove(&obligation) {
                    self.keys.remove(&key);
                }
            }
            _ => {}
        }
    }
}

impl IndependentEconomy {
    pub(crate) fn has_secured_loan(&self) -> bool {
        self.0
            .iter()
            .any(|(_, action)| matches!(action, EconomicAction::SecuredLoan(_)))
    }
    pub fn operations(&self) -> &[(crate::composite::OpId, EconomicAction)] {
        &self.0
    }

    fn split(
        &self,
        parent: l::TxId,
        actor: EntityId,
        mut known: impl FnMut(l::TxId) -> bool,
    ) -> Result<IndependentParts<'_>, Error> {
        if !(2..=crate::composite::MAX_OPERATIONS).contains(&self.0.len()) {
            return Err(Error::Invalid);
        }
        let mut parts = IndependentParts {
            money: vec![],
            goods: vec![],
            contracts: vec![],
            joint: false,
        };
        let mut unpaired = false;
        let mut ids = BTreeSet::new();
        let mut writes = c::IndependentWrites::default();
        let mut previous = crate::composite::OpId(0);
        for (op, action) in &self.0 {
            let (id, author) = action.identity();
            if *op <= previous || id.source == 0 || id.serial == 0 || author != actor {
                return Err(Error::IntentMismatch);
            }
            if id == parent || !ids.insert(id) || known(id) {
                return Err(Error::Duplicate);
            }
            previous = *op;
            match action {
                EconomicAction::Money(tx) => {
                    unpaired = true;
                    parts.money.push(tx);
                }
                EconomicAction::Goods(tx) => {
                    unpaired = true;
                    parts.goods.push(tx);
                }
                EconomicAction::Exchange { money, goods } => {
                    if goods.id != id || goods.actor != author {
                        return Err(Error::IntentMismatch);
                    }
                    parts.joint = true;
                    parts.money.push(money);
                    parts.goods.push(goods);
                }
                EconomicAction::Contract(tx) => {
                    if !writes.claim(&tx.action) {
                        return Err(Error::IndependentConflict);
                    }
                    parts.contracts.push(ContractPart::Plain(tx));
                }
                EconomicAction::SecuredLoan(bundle) => {
                    let claim = bundle.claim()?;
                    let pledge = bundle.pledge_id;
                    if pledge.source == 0
                        || pledge.serial == 0
                        || pledge == parent
                        || !ids.insert(pledge)
                        || known(pledge)
                    {
                        return Err(Error::Duplicate);
                    }
                    let index = self
                        .0
                        .binary_search_by_key(&bundle.lien, |(op, _)| *op)
                        .map_err(|_| Error::IndependentConflict)?;
                    let EconomicAction::Goods(goods) = &self.0[index].1 else {
                        return Err(Error::IndependentConflict);
                    };
                    if !goods.operations.iter().any(|op| {
                        matches!(op,
                            m::Operation::Property(p::Action::PlaceLien { asset, creditor })
                                if *asset == claim.asset && *creditor == claim.creditor
                        )
                    }) || !writes.claim(&bundle.loan.action)
                        || !writes.claim_security(c::Security::Lien(claim.asset))
                    {
                        return Err(Error::IndependentConflict);
                    }
                    parts.contracts.push(ContractPart::Secured(bundle));
                }
            }
        }
        if parts.joint && unpaired {
            return Err(Error::IndependentConflict);
        }
        // Existing owner batches have canonical transaction-ID ordering.
        parts.money.sort_unstable_by_key(|tx| tx.tx.id);
        parts.goods.sort_unstable_by_key(|tx| tx.id);
        Ok(parts)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EconomicAction {
    Money(l::Authorized),
    Goods(m::Transaction),
    Contract(c::Command),
    SecuredLoan(SecuredLoan),
    Exchange {
        money: l::Authorized,
        goods: m::Transaction,
    },
}

impl EconomicAction {
    pub(crate) fn identity(&self) -> (l::TxId, EntityId) {
        match self {
            Self::Money(tx) | Self::Exchange { money: tx, .. } => (tx.tx.id, tx.tx.actor),
            Self::Goods(tx) => (tx.id, tx.actor),
            Self::Contract(tx) => (tx.id, tx.actor),
            Self::SecuredLoan(bundle) => (bundle.loan.id, bundle.loan.actor),
        }
    }
}
/// One loan plus its attachment, linked to a separate material operation that
/// places the lien. The two contract records have distinct stable transaction IDs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SecuredLoan {
    pub loan: c::Command,
    pub lien: OpId,
    pub asset: p::AssetId,
    pub pledge_id: l::TxId,
}
impl SecuredLoan {
    fn claim(&self) -> Result<m::LienClaim, Error> {
        let c::Action::OpenLoan { promise, .. } = self.loan.action else {
            return Err(Error::IntentMismatch);
        };
        Ok(m::LienClaim {
            asset: self.asset,
            debtor: promise.debtor,
            creditor: promise.creditor,
        })
    }
    fn attachment(&self) -> Result<c::Command, Error> {
        let c::Action::OpenLoan { promise, .. } = self.loan.action else {
            return Err(Error::IntentMismatch);
        };
        Ok(c::Command {
            id: self.pledge_id,
            actor: self.loan.actor,
            memo: self.loan.memo.clone(),
            approvers: self.loan.approvers.clone(),
            action: c::Action::Attach {
                obligation: promise.id,
                key: c::Security::Lien(self.asset),
            },
        })
    }
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub id: l::TxId,
    pub actor: EntityId,
    pub memo: String,
    pub structural: Vec<Structural>,
    pub components: Vec<ComponentBatch>,
    pub queue: Vec<QueueIntent>,
    pub economy: Economy,
}
impl Plan {
    pub fn new(id: l::TxId, actor: EntityId, memo: impl Into<String>) -> Self {
        Self {
            id,
            actor,
            memo: memo.into(),
            structural: vec![],
            components: vec![],
            queue: vec![],
            economy: Economy::None,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub revision: u64,
    pub at: Instant,
    pub id: l::TxId,
    pub cause: Cause,
    pub before: Revisions,
    pub after: Revisions,
    pub created: Vec<(u64, EntityId)>,
    pub watch: Option<Watch>,
    pub automatic_action: bool,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub receipt: Receipt,
    pub actor: EntityId,
    pub memo: String,
    pub structural: Vec<Structural>,
    pub mutations: Vec<Mutation>,
    pub queue: Vec<Edit>,
    pub added_watches: Vec<(EventKey, Watch)>,
    pub removed_watches: Vec<EventKey>,
    pub economy: Economy,
    /// Ordered by watcher OpId. The matched queue edit and Watch are the resolved effects.
    pub watch_links: Vec<WatchLink>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WatchLink {
    pub producer: OpId,
    pub watcher: OpId,
    pub slot: u16,
    pub key: EventKey,
}

fn linked_outputs(
    economy: &Economy,
    links: &[WatchLink],
) -> Result<BTreeMap<EventKey, c::Promise>, Error> {
    let mut outputs = BTreeMap::new();
    let Some(first) = links.first() else {
        return Ok(outputs);
    };
    if links.len() > crate::composite::MAX_OPERATIONS {
        return Err(Error::WatchMismatch);
    }
    let mut previous = OpId(0);
    for link in links {
        if link.watcher <= previous || link.producer.0 == 0 || link.producer == link.watcher {
            return Err(Error::WatchMismatch);
        }
        previous = link.watcher;
        let command = match economy {
            Economy::Contract(command) if link.producer == first.producer => command,
            Economy::Independent(batch) => {
                let ops = batch.operations();
                if ops
                    .binary_search_by_key(&link.watcher, |(id, _)| *id)
                    .is_ok()
                {
                    return Err(Error::WatchMismatch);
                }
                let index = ops
                    .binary_search_by_key(&link.producer, |(id, _)| *id)
                    .map_err(|_| Error::WatchMismatch)?;
                match &ops[index].1 {
                    EconomicAction::Contract(command) => command,
                    EconomicAction::SecuredLoan(bundle) => &bundle.loan,
                    _ => return Err(Error::WatchMismatch),
                }
            }
            _ => return Err(Error::WatchMismatch),
        };
        let promise = c::created_promise(&command.action, link.slot).ok_or(Error::WatchMismatch)?;
        if outputs.insert(link.key, promise).is_some() {
            return Err(Error::WatchMismatch);
        }
    }
    Ok(outputs)
}
#[derive(Debug)]
enum EconomicPrepared {
    None,
    Direct {
        money: Option<l::Prepared>,
        goods: Option<m::Prepared>,
    },
    Contract(c::Prepared),
    Independent(Box<IndependentPrepared>),
}
#[derive(Debug)]
struct IndependentPrepared {
    money: Option<l::Prepared>,
    goods: Option<m::Prepared>,
    contracts: Vec<c::Prepared>,
}
#[derive(Debug)]
pub struct Prepared {
    basis: Basis,
    world: PreparedWorld,
    agenda: PreparedAgenda,
    economy: EconomicPrepared,
    entry: Entry,
}
#[cfg(any(windows, target_os = "linux"))]
pub(crate) struct WalRecord {
    pub entry: Entry,
    pub money: Option<l::JournalBatch>,
    pub goods: Option<m::JournalBatch>,
    pub contracts: Vec<c::Entry>,
}

#[cfg(any(windows, target_os = "linux"))]
impl Prepared {
    pub(crate) fn wal_record(&self) -> WalRecord {
        let mut entry = self.entry.clone();
        let (mut money, mut goods, contracts) = match &self.economy {
            EconomicPrepared::None => (None, None, &[][..]),
            EconomicPrepared::Direct { money, goods } => (
                money.as_ref().map(l::Prepared::journal),
                goods.as_ref().map(m::Prepared::journal),
                &[][..],
            ),
            EconomicPrepared::Contract(q) => (None, None, std::slice::from_ref(q)),
            EconomicPrepared::Independent(q) => (
                q.money.as_ref().map(l::Prepared::journal),
                q.goods.as_ref().map(m::Prepared::journal),
                q.contracts.as_slice(),
            ),
        };
        let mut book = Vec::with_capacity(contracts.len());
        for prepared in contracts {
            let (contract, payment, delivery) = prepared.wal_evidence();
            money = payment.or(money);
            goods = delivery.or(goods);
            book.push(contract.clone());
        }
        let before = entry.receipt.before;
        entry.receipt.after = Revisions {
            world: self.world.revision(),
            agenda: self.agenda.revision(),
            money: money.map_or(before.money, |batch| batch.revision),
            goods: goods.map_or(before.goods, |batch| batch.revision),
            contracts: book.last().map_or(before.contracts, |row| row.revision),
        };
        WalRecord {
            entry,
            money: money.cloned(),
            goods: goods.cloned(),
            contracts: book,
        }
    }
}
#[derive(Debug)]
pub struct Simulation {
    instance: u64,
    revision: u64,
    world: World,
    agenda: Agenda,
    money: l::Ledger,
    goods: m::Store,
    contracts: c::Book,
    watches: BTreeMap<EventKey, Watch>,
    used: BTreeSet<l::TxId>,
    journal: Vec<Entry>,
    journal_base: Option<u64>,
    baseline: Revisions,
    baseline_at: Instant,
}
fn typed(k: EventKind) -> bool {
    matches!(
        k,
        EventKind::ContractDeadline
            | EventKind::ContractInspect
            | EventKind::CargoArrival
            | EventKind::ProductionComplete
            | EventKind::ReserveExpiry
    )
}
impl Simulation {
    /// Bootstrap with complete definitions; owner APIs are no longer mutable after transfer.
    /// No pre-existing typed watches: restoring those is a save-schema responsibility.
    pub fn new(
        world: World,
        agenda: Agenda,
        money: l::Ledger,
        goods: m::Store,
        contracts: c::Book,
    ) -> Result<Self, Error> {
        if world.key() != money.world()
            || world.key() != goods.world()
            || world.key() != contracts.world()
        {
            return Err(Error::WorldMismatch);
        }
        let now = world.now();
        if now != agenda.now() || money.at() > now || goods.at() > now || contracts.at() > now {
            return Err(Error::ClockMismatch);
        }
        if agenda.pending().any(|e| typed(e.spec.kind)) {
            return Err(Error::WatchMismatch);
        }
        let instance = crate::runtime_id::next(&NEXT).map_err(|_| Error::Overflow)?;
        let baseline = Revisions {
            world: world.revision(),
            agenda: agenda.revision(),
            money: money.revision(),
            goods: goods.revision(),
            contracts: contracts.revision(),
        };
        let s = Self {
            instance,
            revision: 0,
            world,
            agenda,
            money,
            goods,
            contracts,
            watches: BTreeMap::new(),
            used: BTreeSet::new(),
            journal: vec![],
            journal_base: None,
            baseline,
            baseline_at: now,
        };
        s.audit()?;
        Ok(s)
    }
    pub fn basis(&self) -> Basis {
        Basis {
            instance: self.instance,
            revision: self.revision,
        }
    }
    pub fn key(&self) -> WorldKey {
        self.world.key()
    }
    pub fn revision_number(&self) -> u64 {
        self.revision
    }
    pub fn now(&self) -> Instant {
        self.world.now()
    }
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn agenda(&self) -> &Agenda {
        &self.agenda
    }
    pub fn money(&self) -> &l::Ledger {
        &self.money
    }
    pub fn goods(&self) -> &m::Store {
        &self.goods
    }
    pub fn contracts(&self) -> &c::Book {
        &self.contracts
    }
    pub fn watch(&self, key: EventKey) -> Option<Watch> {
        self.watches.get(&key).copied()
    }
    pub fn journal(&self) -> &[Entry] {
        &self.journal
    }
    pub fn journal_base_revision(&self) -> Option<u64> {
        self.journal_base
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn entry_at_revision(&self, revision: u64) -> Option<&Entry> {
        let index = revision
            .checked_sub(self.journal_base.unwrap_or(0))?
            .checked_sub(1)?;
        self.journal.get(usize::try_from(index).ok()?)
    }
    pub fn revisions(&self) -> Revisions {
        Revisions {
            world: self.world.revision(),
            agenda: self.agenda.revision(),
            money: self.money.revision(),
            goods: self.goods.revision(),
            contracts: self.contracts.revision(),
        }
    }
    fn check(&self, b: Basis) -> Result<(), Error> {
        if b.instance != self.instance {
            return Err(Error::ForeignBasis);
        }
        if b.revision != self.revision {
            return Err(Error::StaleBasis);
        }
        Ok(())
    }
    fn known(&self, id: EntityId) -> Result<(), Error> {
        if self.world.record(id).is_none() {
            Err(Error::Reference)
        } else {
            Ok(())
        }
    }
    fn active(&self, id: EntityId) -> Result<(), Error> {
        self.world
            .handle(id)
            .map(|_| ())
            .map_err(|_| Error::Reference)
    }
    fn retired_by(&self, id: EntityId, at: Instant) -> Result<(), Error> {
        if self
            .world
            .record(id)
            .and_then(|row| row.retirement.as_ref())
            .is_some_and(|end| end.at <= at)
        {
            Ok(())
        } else {
            Err(Error::Reference)
        }
    }
    fn check_location(&self, place: EntityId) -> Result<(), Error> {
        self.active(place)?;
        if matches!(
            self.world.record(place).map(|r| r.kind),
            Some(Kind::Province | Kind::Settlement)
        ) {
            Ok(())
        } else {
            Err(Error::Reference)
        }
    }
    fn approvals(&self, people: &BTreeSet<EntityId>) -> Result<(), Error> {
        for &id in people {
            self.active(id)?;
        }
        Ok(())
    }
    fn check_money(&self, tx: &l::Authorized, plan: &Plan) -> Result<(), Error> {
        if tx.tx.id != plan.id || tx.tx.actor != plan.actor {
            return Err(Error::IntentMismatch);
        }
        self.check_money_references(tx)
    }
    fn check_money_references(&self, tx: &l::Authorized) -> Result<(), Error> {
        self.approvals(&tx.approvers)?;
        for leg in &tx.tx.legs {
            if let l::Leg::Currency(c) = leg {
                self.active(c.issuer)?;
            }
            if let l::Leg::FundEscrow { account, terms, .. } = leg {
                self.check_escrow_parties(*account, *terms, true)?;
            }
            if let l::Leg::Account(change) = leg {
                match change {
                    l::AccountChange::Open(a) => {
                        self.active(a.owner)?;
                        self.active(a.controller)?;
                    }
                    l::AccountChange::Controller { next, .. } => self.active(*next)?,
                    l::AccountChange::Nominate { successor, .. } => {
                        if let Some(next) = successor {
                            self.active(*next)?;
                        }
                    }
                    l::AccountChange::Succeed { account, former } => {
                        self.retired_by(*former, self.now())?;
                        self.active(self.money.successor(*account).ok_or(Error::Reference)?)?;
                    }
                    l::AccountChange::Close(id) => {
                        if let Some(a) = self.money.account_definition(*id) {
                            if !self.money.account_definitions().any(|other| {
                                other.id != *id
                                    && other.owner == a.owner
                                    && other.currency == a.currency
                            }) && self.contracts.open_money_obligation(a.owner, a.currency)
                            {
                                return Err(l::LedgerError::AccountInUse.into());
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn check_goods(&self, tx: &m::Transaction, plan: &Plan) -> Result<(), Error> {
        if tx.id != plan.id || tx.actor != plan.actor {
            return Err(Error::IntentMismatch);
        }
        self.check_goods_references(tx)
    }
    fn check_goods_references(&self, tx: &m::Transaction) -> Result<(), Error> {
        self.approvals(&tx.approvers)?;
        for op in &tx.operations {
            match op {
                m::Operation::Warehouse(m::WarehouseChange::Relocate { place, .. }) => {
                    self.check_location(*place)?
                }
                m::Operation::Warehouse(m::WarehouseChange::Open(def)) => {
                    self.active(def.controller)?;
                    self.check_location(def.place)?;
                }
                m::Operation::Warehouse(m::WarehouseChange::Controller { next, .. }) => {
                    self.active(*next)?
                }
                m::Operation::Warehouse(m::WarehouseChange::Nominate {
                    successor: Some(next),
                    ..
                }) => self.active(*next)?,
                m::Operation::Warehouse(m::WarehouseChange::Succeed { warehouse, former }) => {
                    self.retired_by(*former, self.now())?;
                    self.active(
                        self.goods
                            .warehouse_successor(*warehouse)
                            .ok_or(Error::Reference)?,
                    )?;
                }
                m::Operation::RegisterResource(_) | m::Operation::RegisterRecipe(_) => {
                    if !tx.approvers.contains(&tx.actor) {
                        return Err(m::Error::Unauthorized.into());
                    }
                }
                m::Operation::RegisterSource(def) => {
                    self.active(def.controller)?;
                    self.check_location(def.place)?;
                }
                m::Operation::BeginProduction(o) => {
                    let site = self
                        .goods
                        .container_definition(o.site)
                        .ok_or(m::Error::UnknownContainer)?;
                    if self.world.record(o.worker).map(|r| r.kind) != Some(Kind::Character)
                        || self.world.presence(o.worker).ok()
                            != Some(crate::world::Presence::At(site.place))
                    {
                        return Err(Error::Reference);
                    }
                }
                m::Operation::Property(p::Action::InheritShare { former, .. }) => {
                    self.retired_by(*former, self.now())?;
                }
                m::Operation::Property(p::Action::Register { entity, .. }) => {
                    self.active(*entity)?
                }
                m::Operation::Individualize {
                    maker: Some(id), ..
                } => self.known(*id)?,
                _ => {}
            }
        }
        Ok(())
    }
    fn check_escrow_parties(
        &self,
        account: l::AccountId,
        terms: crate::holds::Escrow,
        funding: bool,
    ) -> Result<(), Error> {
        let row = self
            .contracts
            .obligation(terms.obligation)
            .ok_or(c::Error::Unknown)?;
        let from = self
            .money
            .account_definition(account)
            .ok_or(c::Error::PartyMismatch)?;
        let to = self
            .money
            .account_definition(terms.beneficiary)
            .ok_or(c::Error::PartyMismatch)?;
        if from.owner != row.promise.debtor || to.owner != row.promise.creditor {
            return Err(c::Error::PartyMismatch.into());
        }
        if row.promise.terms != c::Terms::Money(from.currency) || from.currency != to.currency {
            return Err(c::Error::WrongTerms.into());
        }
        if funding && row.remaining() == 0 {
            return Err(c::Error::Closed.into());
        }
        Ok(())
    }

    fn check_contract_references(&self, tx: &c::Command) -> Result<(), Error> {
        self.approvals(&tx.approvers)?;
        if let c::Action::InheritParty { former, .. } = tx.action {
            self.retired_by(former, self.now())?;
        }
        if let c::Action::PayEscrow { hold, .. } = tx.action {
            let r = self
                .money
                .reservation(hold)
                .ok_or(l::LedgerError::Reservation(
                    crate::holds::HoldError::Unknown,
                ))?;
            let terms = r.conditions.escrow().ok_or(c::Error::SecurityMismatch)?;
            let authorized = if self.world.handle(terms.agent).is_ok() {
                terms.agent
            } else {
                self.retired_by(terms.agent, self.now())?;
                terms.successor.ok_or(c::Error::Unauthorized)?
            };
            if tx.actor != authorized {
                return Err(c::Error::Unauthorized.into());
            }
        }
        Ok(())
    }
    fn check_contract(&self, tx: &c::Command, plan: &Plan) -> Result<(), Error> {
        if tx.id != plan.id || tx.actor != plan.actor {
            return Err(Error::IntentMismatch);
        }
        self.check_contract_references(tx)
    }
    pub(crate) fn used_transaction(&self, id: l::TxId) -> bool {
        self.used.contains(&id)
            || self.money.has_transaction(id)
            || self.goods.has_transaction(id)
            || self.contracts.has_transaction(id)
    }
    fn prepare_contract(&self, at: Instant, tx: c::Command) -> Result<c::Prepared, Error> {
        Ok(c::prepare_with_bases(
            &self.contracts,
            &self.money,
            &self.goods,
            c::PrepareBases {
                book: self.contracts.basis(),
                money: self.money.basis(),
                goods: self.goods.basis(),
            },
            at,
            tx,
        )?)
    }

    fn prepare_independent(
        &self,
        at: Instant,
        plan: &Plan,
        economy: &IndependentEconomy,
    ) -> Result<IndependentPrepared, Error> {
        let parts = economy.split(plan.id, plan.actor, |id| self.used_transaction(id))?;
        let mut access = EconomicAccess::new(&parts);
        for tx in &parts.money {
            if tx
                .tx
                .legs
                .iter()
                .any(|leg| leg.administrative() || leg.s6())
            {
                return Err(Error::IndependentConflict);
            }
            self.check_money_references(tx)?;
        }
        for tx in &parts.goods {
            if tx.operations.iter().any(|op| {
                op.s5()
                    || op.s6()
                    || matches!(op, m::Operation::Property(action) if action.rights_v8())
            }) {
                return Err(Error::IndependentConflict);
            }
            self.check_goods_references(tx)?;
        }
        let mut money = if parts.money.is_empty() {
            None
        } else {
            Some(
                self.money
                    .prepare_refs(self.money.basis(), at, parts.money)?,
            )
        };
        let mut goods = if parts.goods.is_empty() {
            None
        } else {
            Some(
                self.goods
                    .prepare_refs(self.goods.basis(), at, parts.goods)?,
            )
        };
        if parts.joint {
            money
                .as_mut()
                .expect("paired intents include money")
                .mark_joint();
            goods
                .as_mut()
                .expect("paired intents include goods")
                .mark_joint();
        }
        let mut contracts = Vec::with_capacity(parts.contracts.len());
        for part in parts.contracts {
            let tx = part.primary();
            if tx.action.rights_v8() {
                return Err(Error::IndependentConflict);
            }
            self.check_contract_references(tx)?;
            let security = c::observed_security(&tx.action, |id| {
                self.contracts.obligation(id)?.security.map(|p| p.key)
            });
            access.claim(&tx.action, security)?;
            let mut delta = self.prepare_contract(at, tx.clone())?;
            delta.offset_book_revision(contracts.len() as u64)?;
            if let ContractPart::Secured(bundle) = part {
                let attachment = delta.stage_loan_lien(
                    &self.contracts,
                    bundle.attachment()?,
                    goods.as_ref().ok_or(Error::Invariant)?,
                )?;
                contracts.push(delta);
                contracts.push(attachment);
            } else {
                contracts.push(delta);
            }
        }
        Ok(IndependentPrepared {
            money,
            goods,
            contracts,
        })
    }
    fn due_for(&self, id: c::ObligationId, economy: &Economy) -> Option<Instant> {
        if let Economy::Contract(tx) = economy {
            match &tx.action {
                c::Action::Open { promises, .. } => {
                    if let Some(p) = promises.iter().find(|p| p.id == id) {
                        return Some(p.due);
                    }
                }
                c::Action::OpenLoan { promise, .. } if promise.id == id => {
                    return Some(promise.due)
                }
                c::Action::Reschedule { obligation, due } if *obligation == id => {
                    return Some(*due)
                }
                _ => {}
            }
        }
        self.contracts.obligation(id).map(|r| r.due)
    }
    fn auto_action(&self, w: Watch, at: Instant) -> Result<Option<c::Action>, Error> {
        match w {
            Watch::Reserve { .. } => Ok(None),
            Watch::Cargo { .. } | Watch::Production { .. } => Err(Error::WatchMismatch),
            Watch::Deadline { obligation, due } => {
                let row = self
                    .contracts
                    .obligation(obligation)
                    .ok_or(Error::WatchMismatch)?;
                if row.remaining() > 0 && row.due == due && at > due && !row.late_recorded {
                    Ok(Some(c::Action::ObserveDeadline { obligation }))
                } else {
                    Ok(None)
                }
            }
            Watch::Inspect { obligation } => {
                let row = self
                    .contracts
                    .obligation(obligation)
                    .ok_or(Error::WatchMismatch)?;
                if let Some(s) = row.security {
                    let n = c::security_amount(&self.money, &self.goods, row, s.key);
                    if n != s.observed
                        || (row.remaining() > 0 && at > row.due && !row.late_recorded)
                    {
                        return Ok(Some(c::Action::Inspect { obligation }));
                    }
                }
                Ok(None)
            }
        }
    }
    pub fn prepare(&self, basis: Basis, mode: Mode, plan: Plan) -> Result<Prepared, Error> {
        self.prepare_inner(basis, mode, plan, Vec::new(), None)
    }
    pub(crate) fn prepare_linked(
        &self,
        basis: Basis,
        mode: Mode,
        plan: Plan,
        links: Vec<WatchLink>,
    ) -> Result<Prepared, Error> {
        self.prepare_inner(basis, mode, plan, links, None)
    }
    fn prepare_inner(
        &self,
        basis: Basis,
        mode: Mode,
        mut plan: Plan,
        watch_links: Vec<WatchLink>,
        mut meter: Option<&mut Profiler>,
    ) -> Result<Prepared, Error> {
        self.check(basis)?;
        if plan.id.source == 0
            || plan.id.serial == 0
            || plan.memo.trim().is_empty()
            || plan.memo.len() > 256
        {
            return Err(Error::Invalid);
        }
        if self.used_transaction(plan.id) {
            return Err(Error::Duplicate);
        }
        self.active(plan.actor)?;
        let (at, cause, watch) = match mode {
            Mode::Idle { at } => (at, Cause::Idle, None),
            Mode::Event {
                ticket,
                disposition,
            } => {
                let e = ticket.event();
                let watch = self.watch(e.spec.key);
                if typed(e.spec.kind) != watch.is_some()
                    || watch.is_some_and(|w| w.kind() != e.spec.kind)
                {
                    return Err(Error::WatchMismatch);
                }
                (
                    e.spec.at,
                    Cause::Event {
                        event: e,
                        disposition,
                    },
                    watch,
                )
            }
        };
        if at < self.now()
            || at < self.money.at()
            || at < self.goods.at()
            || at < self.contracts.at()
        {
            return Err(Error::ClockMismatch);
        }
        if let Economy::Direct { money, goods } = &plan.economy {
            let admin = money
                .as_ref()
                .is_some_and(|tx| tx.tx.legs.iter().any(l::Leg::administrative));
            let lifecycle = goods
                .as_ref()
                .is_some_and(|tx| tx.operations.iter().any(m::Operation::s5));
            if (admin && goods.is_some())
                || (lifecycle && money.is_some())
                || ((admin || lifecycle) && !plan.structural.is_empty())
            {
                return Err(Error::IndependentConflict);
            }
            if money.as_ref().is_some_and(|tx| {
                tx.tx.legs.iter().any(|leg| {
                    matches!(
                        leg,
                        l::Leg::Expire { .. } | l::Leg::EscrowPay { .. } | l::Leg::Enforced { .. }
                    )
                })
            }) {
                return Err(Error::WatchMismatch);
            }
            if goods.as_ref().is_some_and(|tx| {
                tx.operations.iter().any(|op| {
                    matches!(
                        op,
                        m::Operation::Arrive { .. }
                            | m::Operation::FinishProduction { .. }
                            | m::Operation::ExpireHold { .. }
                    )
                })
            }) {
                return Err(Error::WatchMismatch);
            }
        }
        let revision = self.revision.checked_add(1).ok_or(Error::Overflow)?;
        let mut automatic_action = false;
        if let Some(w) = watch {
            if plan.economy != Economy::None {
                return Err(Error::WatchMismatch);
            }
            if let Watch::Reserve { target, due } = w {
                if at != due
                    || !matches!(
                        cause,
                        Cause::Event {
                            disposition: Disposition::Stop,
                            ..
                        }
                    )
                {
                    return Err(Error::WatchMismatch);
                }
                if let Some(conditions) = self.reservation_conditions(target) {
                    if !conditions.expiry().is_some_and(|e| e.at == due && matches!(cause, Cause::Event { event, .. } if event.spec.key == e.event)) {
                        return Err(Error::WatchMismatch);
                    }
                    let (money, goods) = match target {
                        ReserveTarget::Money(id) => (
                            Some(l::Authorized {
                                tx: l::Transaction {
                                    id: plan.id,
                                    reason: l::Reason::Other,
                                    memo: plan.memo.clone(),
                                    actor: plan.actor,
                                    legs: vec![l::Leg::Expire { id }],
                                },
                                approvers: BTreeSet::new(),
                            }),
                            None,
                        ),
                        ReserveTarget::Goods(id) => (
                            None,
                            Some(m::Transaction {
                                id: plan.id,
                                actor: plan.actor,
                                memo: plan.memo.clone(),
                                approvers: BTreeSet::new(),
                                operations: vec![m::Operation::ExpireHold { id }],
                            }),
                        ),
                    };
                    plan.economy = Economy::Direct { money, goods };
                    automatic_action = true;
                } else if !self.used_reservation(target) {
                    return Err(Error::WatchMismatch);
                }
            } else if let Some(action) = self.automatic_goods(w, cause, at)? {
                plan.economy = Economy::Direct {
                    money: None,
                    goods: Some(m::Transaction {
                        id: plan.id,
                        actor: plan.actor,
                        memo: plan.memo.clone(),
                        approvers: BTreeSet::new(),
                        operations: vec![action],
                    }),
                };
                automatic_action = true;
            } else if let Some(action) = self.auto_action(w, at)? {
                plan.economy = Economy::Contract(c::Command {
                    id: plan.id,
                    actor: plan.actor,
                    memo: plan.memo.clone(),
                    approvers: BTreeSet::new(),
                    action,
                });
                automatic_action = true;
            }
        }
        if plan.structural.iter().any(|op| match op {
            Structural::Retire { entity, .. } | Structural::Relocate { entity, .. } => {
                self.goods.worker_busy(*entity)
            }
            Structural::Spawn { .. } | Structural::Demography(_) => false,
        }) {
            return Err(m::Error::WorkerBusy.into());
        }
        let retiring: BTreeSet<_> = plan
            .structural
            .iter()
            .filter_map(|s| {
                if let Structural::Retire { entity, .. } = s {
                    Some(*entity)
                } else {
                    None
                }
            })
            .collect();
        if !retiring.is_empty()
            && (self
                .goods
                .container_definitions()
                .any(|c| retiring.contains(&c.place))
                || self
                    .goods
                    .source_definitions()
                    .any(|s| retiring.contains(&s.place)))
        {
            return Err(Error::ProtectedPlace);
        }
        let mut queue = vec![];
        let mut added = vec![];
        let mut removed = vec![];
        for (spec, watch) in plan.economy.scheduled() {
            queue.push(Edit::Schedule(spec));
            added.push((spec.key, watch));
        }
        if let Some((lot, arrival)) = plan.economy.cargo_delay() {
            let cargo = self.goods.transit(lot).ok_or(m::Error::UnknownCargo)?;
            let previous = self.agenda.get(cargo.event).ok_or(Error::WatchMismatch)?;
            if self.watch(cargo.event)
                != Some(Watch::Cargo {
                    lot,
                    arrival: cargo.arrival,
                })
            {
                return Err(Error::WatchMismatch);
            }
            queue.push(Edit::Reschedule {
                key: cargo.event,
                at: arrival,
                phase: previous.spec.phase,
            });
            removed.push(cargo.event);
            added.push((cargo.event, Watch::Cargo { lot, arrival }));
        }
        let mut linked = linked_outputs(&plan.economy, &watch_links)?;
        let mut watch_due = |key, obligation| {
            if let Some(promise) = linked.remove(&key) {
                return (promise.id == obligation)
                    .then_some(promise.due)
                    .ok_or(Error::WatchMismatch);
            }
            // Mixed plans may read a staged obligation only through an explicit local edge.
            if matches!(plan.economy, Economy::Independent(_)) {
                return Err(Error::WatchMismatch);
            }
            self.due_for(obligation, &plan.economy)
                .ok_or(Error::WatchMismatch)
        };
        if let Cause::Event { event, .. } = cause {
            if watch.is_some() {
                removed.push(event.spec.key);
            }
        }
        for q in &plan.queue {
            match *q {
                QueueIntent::Raw(edit) => {
                    match edit {
                        Edit::Schedule(spec) => {
                            if typed(spec.kind) {
                                return Err(Error::WatchMismatch);
                            }
                            if let Some(id) = spec.subject {
                                self.active(id)?;
                                if retiring.contains(&id) {
                                    return Err(Error::Reference);
                                }
                            }
                        }
                        Edit::Cancel(key) => {
                            if self.watch(key).is_some_and(Watch::protected)
                                || plan.economy.scheduled().any(|(spec, _)| spec.key == key)
                            {
                                return Err(Error::WatchMismatch);
                            }
                            if self.watches.contains_key(&key) {
                                removed.push(key)
                            }
                        }
                        Edit::Reschedule { key, .. } => {
                            if self.watches.contains_key(&key) {
                                return Err(Error::WatchMismatch);
                            }
                        }
                    }
                    queue.push(edit);
                }
                QueueIntent::Deadline {
                    key,
                    obligation,
                    phase,
                } => {
                    let due = watch_due(key, obligation)?;
                    let when = due.checked_add(Span::new(1)).ok_or(Error::Overflow)?;
                    let w = Watch::Deadline { obligation, due };
                    queue.push(Edit::Schedule(EventSpec {
                        key,
                        at: when,
                        phase,
                        kind: w.kind(),
                        subject: None,
                        repeat: None,
                    }));
                    added.push((key, w));
                }
                QueueIntent::Inspect {
                    key,
                    obligation,
                    at,
                    phase,
                } => {
                    watch_due(key, obligation)?;
                    let w = Watch::Inspect { obligation };
                    queue.push(Edit::Schedule(EventSpec {
                        key,
                        at,
                        phase,
                        kind: w.kind(),
                        subject: None,
                        repeat: None,
                    }));
                    added.push((key, w));
                }
            }
        }
        if !linked.is_empty() {
            return Err(Error::WatchMismatch);
        }
        let prepare_agenda = || match mode {
            Mode::Idle { at } => self.agenda.prepare_idle(at, &queue),
            Mode::Event {
                ticket,
                disposition,
            } => self.agenda.prepare_finish(&ticket, disposition, &queue),
        };
        let agenda = if matches!(&plan.economy, Economy::Independent(batch) if batch.has_secured_loan())
        {
            None
        } else {
            Some(profile::measure(
                &mut meter,
                Phase::PrepareAgenda,
                prepare_agenda,
            )?)
        };
        let batches: Vec<_> = plan
            .components
            .iter()
            .map(|b| (&b.snapshot, b.mutations.as_slice()))
            .collect();
        let world = profile::measure(&mut meter, Phase::PrepareWorld, || {
            self.world.prepare_event(at, &batches, &plan.structural)
        })?;
        let created = world.created();
        let economy = profile::measure(
            &mut meter,
            Phase::PrepareEconomy,
            || -> Result<EconomicPrepared, Error> {
                Ok(match &plan.economy {
                    Economy::None => EconomicPrepared::None,
                    Economy::Direct { money, goods } => {
                        if money.is_none() && goods.is_none() {
                            return Err(Error::Invalid);
                        }
                        let mut a = if let Some(tx) = money {
                            self.check_money(tx, &plan)?;
                            Some(self.money.prepare(
                                self.money.basis(),
                                at,
                                std::slice::from_ref(tx),
                            )?)
                        } else {
                            None
                        };
                        let mut b = if let Some(tx) = goods {
                            self.check_goods(tx, &plan)?;
                            Some(self.goods.prepare(
                                self.goods.basis(),
                                at,
                                std::slice::from_ref(tx),
                            )?)
                        } else {
                            None
                        };
                        if let (Some(a), Some(b)) = (&mut a, &mut b) {
                            a.mark_joint();
                            b.mark_joint();
                        }
                        EconomicPrepared::Direct { money: a, goods: b }
                    }
                    Economy::Contract(tx) => {
                        self.check_contract(tx, &plan)?;
                        EconomicPrepared::Contract(self.prepare_contract(at, tx.clone())?)
                    }
                    Economy::Independent(x) => EconomicPrepared::Independent(Box::new(
                        self.prepare_independent(at, &plan, x)?,
                    )),
                })
            },
        )?;
        // A secured package validates the agenda after all owner deltas are ready.
        let agenda = match agenda {
            Some(agenda) => agenda,
            None => profile::measure(&mut meter, Phase::PrepareAgenda, prepare_agenda)?,
        };
        // Full before record is materialized now. after is set from actual owner revisions at commit.
        let before = self.revisions();
        let receipt = Receipt {
            revision,
            at,
            id: plan.id,
            cause,
            before,
            after: before,
            created,
            watch,
            automatic_action,
        };
        let mutations = plan
            .components
            .into_iter()
            .flat_map(|b| b.mutations)
            .collect();
        Ok(Prepared {
            basis,
            world,
            agenda,
            economy,
            entry: Entry {
                receipt,
                actor: plan.actor,
                memo: plan.memo,
                structural: plan.structural,
                mutations,
                queue,
                added_watches: added,
                removed_watches: removed,
                economy: plan.economy,
                watch_links,
            },
        })
    }
    pub fn commit(&mut self, p: Prepared) -> Result<Receipt, Error> {
        self.validate_commit(&p)?;
        Ok(self.apply_commit(p))
    }

    pub(crate) fn validate_commit(&self, p: &Prepared) -> Result<(), Error> {
        self.check(p.basis)?;
        self.world.validate_event(&p.world)?;
        self.agenda.validate_prepared(&p.agenda)?;
        match &p.economy {
            EconomicPrepared::None => {}
            EconomicPrepared::Direct { money, goods } => {
                if let Some(q) = money {
                    self.money.validate_prepared(q)?
                }
                if let Some(q) = goods {
                    self.goods.validate_prepared(q)?
                }
            }
            EconomicPrepared::Contract(q) => {
                c::validate_prepared(&self.contracts, &self.money, &self.goods, q)?
            }
            EconomicPrepared::Independent(q) => {
                if let Some(delta) = &q.money {
                    self.money.validate_prepared(delta)?;
                }
                if let Some(delta) = &q.goods {
                    self.goods.validate_prepared(delta)?;
                }
                for delta in &q.contracts {
                    c::validate_prepared(&self.contracts, &self.money, &self.goods, delta)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn apply_commit(&mut self, mut p: Prepared) -> Receipt {
        // No expected-error path below here. Exclusive owner borrow; no callback.
        self.world.apply_event(p.world);
        self.agenda.apply_prepared(p.agenda);
        match p.economy {
            EconomicPrepared::None => {}
            EconomicPrepared::Direct { money, goods } => {
                if let Some(q) = money {
                    self.money.apply_prepared(q);
                }
                if let Some(q) = goods {
                    self.goods.apply_prepared(q);
                }
            }
            EconomicPrepared::Contract(q) => {
                c::apply_prepared(&mut self.contracts, &mut self.money, &mut self.goods, q);
            }
            EconomicPrepared::Independent(q) => {
                if let Some(delta) = q.money {
                    self.money.apply_prepared(delta);
                }
                if let Some(delta) = q.goods {
                    self.goods.apply_prepared(delta);
                }
                for delta in q.contracts {
                    c::apply_prepared(&mut self.contracts, &mut self.money, &mut self.goods, delta);
                }
            }
        }
        for k in &p.entry.removed_watches {
            assert!(self.watches.remove(k).is_some());
        }
        for &(k, w) in &p.entry.added_watches {
            assert!(self.watches.insert(k, w).is_none());
        }
        self.revision = p.entry.receipt.revision;
        assert!(self.used.insert(p.entry.receipt.id));
        p.entry.receipt.after = self.revisions();
        let receipt = p.entry.receipt.clone();
        self.journal.push(p.entry);
        receipt
    }
    pub fn execute(&mut self, basis: Basis, mode: Mode, plan: Plan) -> Result<Receipt, Error> {
        let p = self.prepare(basis, mode, plan)?;
        self.commit(p)
    }
    /// Opt-in measurement, including rejected expected-error operations.
    /// No diagnostic data is part of the world or snapshot.
    pub fn execute_profiled(
        &mut self,
        basis: Basis,
        mode: Mode,
        plan: Plan,
        meter: &mut Profiler,
    ) -> Result<Receipt, Error> {
        let start = WallClock::now();
        let prepared = self.prepare_inner(basis, mode, plan, Vec::new(), Some(&mut *meter));
        meter.record(Phase::PrepareTransaction, start.elapsed());
        let res = match prepared {
            Ok(p) => {
                let start = WallClock::now();
                let res = self.commit(p);
                meter.record(Phase::CommitTransaction, start.elapsed());
                res
            }
            Err(e) => Err(e),
        };
        if res.is_ok() {
            meter.accepted_transactions = meter.accepted_transactions.saturating_add(1);
        } else {
            meter.rejected_transactions = meter.rejected_transactions.saturating_add(1);
        }
        res
    }
    pub fn audit_profiled(&self, meter: &mut Profiler) -> Result<(), Error> {
        let start = WallClock::now();
        let result = self.audit();
        meter.record(Phase::Audit, start.elapsed());
        result
    }
    /// Process at most budget due events; never jump time or skip failed work.
    /// Handler sees immutable state and must return detached plans, not external side effects.
    pub fn run_due<F>(
        &mut self,
        until: Instant,
        budget: usize,
        mut handler: F,
    ) -> Result<DueProgress, Error>
    where
        F: FnMut(&Simulation, Event) -> Result<(Disposition, Plan), Error>,
    {
        let mut processed = 0;
        loop {
            let Some(ticket) = self.agenda.peek_due(until)? else {
                return Ok(DueProgress {
                    processed,
                    no_due_work: true,
                });
            };
            if processed == budget {
                return Ok(DueProgress {
                    processed,
                    no_due_work: false,
                });
            }
            let (disposition, plan) = handler(self, ticket.event())?;
            self.execute(
                self.basis(),
                Mode::Event {
                    ticket,
                    disposition,
                },
                plan,
            )?;
            processed += 1;
        }
    }
    /// Cross-refs use historical entity existence, not a fictional automatic succession.
    fn reservation_conditions(&self, target: ReserveTarget) -> Option<crate::holds::Conditions> {
        match target {
            ReserveTarget::Money(id) => self.money.reservation(id).map(|r| r.conditions),
            ReserveTarget::Goods(id) => self.goods.reservation(id).map(|r| r.conditions),
        }
    }

    fn used_reservation(&self, target: ReserveTarget) -> bool {
        match target {
            ReserveTarget::Money(id) => self.money.used_reservation(id),
            ReserveTarget::Goods(id) => self.goods.used_reservation(id),
        }
    }
    fn audit_references(&self) -> Result<(), Error> {
        for (target, conditions) in self
            .money
            .reservations()
            .map(|r| (ReserveTarget::Money(r.id), r.conditions))
            .chain(
                self.goods
                    .reservations()
                    .map(|r| (ReserveTarget::Goods(r.id), r.conditions)),
            )
        {
            if let Some(expiry) = conditions.expiry() {
                if self.watch(expiry.event)
                    != Some(Watch::Reserve {
                        target,
                        due: expiry.at,
                    })
                {
                    return Err(Error::Invariant);
                }
            }
            if let Some(terms) = conditions.escrow() {
                self.known(terms.agent)?;
                if let Some(next) = terms.successor {
                    self.known(next)?;
                }
                let ReserveTarget::Money(id) = target else {
                    return Err(Error::Invariant);
                };
                self.check_escrow_parties(
                    self.money.reservation(id).ok_or(Error::Invariant)?.target,
                    terms,
                    false,
                )?;
            }
        }
        for t in self.goods.shipments() {
            if self.watch(t.event)
                != Some(Watch::Cargo {
                    lot: t.cargo.id,
                    arrival: t.arrival,
                })
            {
                return Err(Error::Invariant);
            }
        }
        for job in self.goods.jobs() {
            let o = &job.order;
            let site = self
                .goods
                .container_definition(o.site)
                .ok_or(Error::Invariant)?;
            if self.watch(o.event)
                != Some(Watch::Production {
                    order: job.id,
                    finish: o.finish,
                })
                || self.world.presence(o.worker).ok()
                    != Some(crate::world::Presence::At(site.place))
            {
                return Err(Error::Invariant);
            }
        }
        for (&event, watch) in &self.watches {
            let matches = match *watch {
                Watch::Reserve { target, due } => match self.reservation_conditions(target) {
                    Some(c) => c.expiry().is_some_and(|e| e.event == event && e.at == due),
                    None => self.used_reservation(target),
                },
                Watch::Cargo { lot, arrival } => self
                    .goods
                    .transit(lot)
                    .is_some_and(|t| t.event == event && t.arrival == arrival),
                Watch::Production { order, finish } => self
                    .goods
                    .work(order)
                    .is_some_and(|job| job.order.event == event && job.order.finish == finish),
                _ => true,
            };
            if !matches {
                return Err(Error::Invariant);
            }
        }
        for next in self.money.nominations().chain(self.goods.nominations()) {
            self.known(next)?;
        }
        for a in self.money.account_definitions() {
            self.known(a.owner)?;
            self.known(a.controller)?;
        }
        for c in self.money.currency_definitions() {
            self.known(c.issuer)?;
        }
        for c in self.goods.container_definitions() {
            self.known(c.controller)?;
            self.active(c.place)?;
            if !matches!(
                self.world.record(c.place).map(|r| r.kind),
                Some(Kind::Province | Kind::Settlement)
            ) {
                return Err(Error::Reference);
            }
        }
        for s in self.goods.source_definitions() {
            self.known(s.controller)?;
            self.active(s.place)?;
            if !matches!(
                self.world.record(s.place).map(|r| r.kind),
                Some(Kind::Province | Kind::Settlement)
            ) {
                return Err(Error::Reference);
            }
        }
        for a in self.goods.assets() {
            if let p::AssetId::Registered(id) = a.id {
                self.known(id)?;
            }
            for owner in a.owners() {
                self.known(owner)?;
            }
            for &heir in a.heirs.values() {
                self.known(heir)?;
            }
            self.known(a.title.holder)?;
            if let Some(i) = a.title.user {
                self.known(i)?
            }
            if let Some(i) = a.title.lien {
                self.known(i)?
            }
            if let Some(i) = a.item.and_then(|i| i.maker) {
                self.known(i)?
            }
        }
        for row in self.contracts.obligations() {
            self.known(row.promise.debtor)?;
            self.known(row.promise.creditor)?;
            for e in row
                .debtor_heir
                .into_iter()
                .chain(row.creditor_heir)
                .chain(row.guarantee.map(|g| g.guarantor))
                .chain(row.mandate.map(|m| m.officer))
            {
                self.known(e)?;
            }
        }
        for a in self.contracts.agreements() {
            self.known(a.a)?;
            self.known(a.b)?;
        }
        for e in self.agenda.pending() {
            if let Some(id) = e.spec.subject {
                self.known(id)?;
            }
        }
        Ok(())
    }
    fn audit_watch(&self, e: Event, w: Watch) -> Result<(), Error> {
        if e.occurrence != 0
            || e.spec.kind != w.kind()
            || e.spec.repeat.is_some()
            || e.spec.subject.is_some()
        {
            return Err(Error::Invariant);
        }
        let id = match w {
            Watch::Cargo { arrival, .. }
            | Watch::Production {
                finish: arrival, ..
            } => {
                return (e.spec.at == arrival).then_some(()).ok_or(Error::Invariant);
            }
            Watch::Reserve { due, .. } => {
                return (e.spec.at == due && e.spec.phase == 0)
                    .then_some(())
                    .ok_or(Error::Invariant);
            }
            Watch::Deadline { obligation, due } => {
                if due.checked_add(Span::new(1)) != Some(e.spec.at) {
                    return Err(Error::Invariant);
                }
                obligation
            }
            Watch::Inspect { obligation } => obligation,
        };
        if self.contracts.obligation(id).is_none() {
            return Err(Error::Invariant);
        }
        Ok(())
    }
    /// Accumulate bootstrap IDs only for audit; live dedup checks owner indexes directly.
    fn audit_bootstrap(&self) -> Result<BTreeSet<l::TxId>, Error> {
        let mut ids = BTreeSet::new();
        for b in self
            .money
            .journal()
            .iter()
            .take_while(|b| b.revision <= self.baseline.money)
        {
            for e in &b.entries {
                let a = &e.authorization;
                ids.insert(a.tx.id);
                self.known(a.tx.actor)?;
                for &id in &a.approvers {
                    self.known(id)?;
                }
            }
        }
        for b in self
            .goods
            .journal()
            .iter()
            .take_while(|b| b.revision <= self.baseline.goods)
        {
            for t in &b.transactions {
                ids.insert(t.id);
                self.known(t.actor)?;
                for &id in &t.approvers {
                    self.known(id)?;
                }
            }
        }
        for e in self
            .contracts
            .journal()
            .iter()
            .take_while(|b| b.revision <= self.baseline.contracts)
        {
            ids.insert(e.command.id);
            self.known(e.command.actor)?;
            for &id in &e.command.approvers {
                self.known(id)?;
            }
        }
        Ok(ids)
    }
    pub fn audit(&self) -> Result<(), Error> {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(floor) = self.journal_base {
            return self.audit_hot(floor);
        }
        self.world.validate()?;
        self.agenda.validate()?;
        self.money.audit()?;
        self.contracts.audit()?;
        exchange::audit_links(&self.money, &self.goods)?;
        c::audit_links(&self.contracts, &self.money, &self.goods)?;
        self.audit_references()?;
        if self.now() != self.agenda.now()
            || self.money.at() > self.now()
            || self.goods.at() > self.now()
            || self.contracts.at() > self.now()
        {
            return Err(Error::ClockMismatch);
        }
        let bootstrap = self.audit_bootstrap()?;
        let mut last_order = None;
        let mut created = BTreeSet::new();
        let mut before = self.baseline;
        let mut at = self.baseline_at;
        let mut used = BTreeSet::new();
        let mut child_ids = BTreeSet::new();
        let mut staged_liens = BTreeMap::<u64, Vec<m::LienClaim>>::new();
        let mut occurrences = BTreeSet::new();
        let mut watches = BTreeMap::new();
        let mut pledges = self
            .journal
            .iter()
            .any(|e| matches!(e.economy, Economy::Independent(_)))
            .then(|| {
                let mut history = PledgeHistory::default();
                for entry in self
                    .contracts
                    .journal()
                    .iter()
                    .take_while(|entry| entry.revision <= self.baseline.contracts)
                {
                    history.record(&entry.command.action);
                }
                history
            });
        let mut money = self
            .money
            .journal()
            .iter()
            .filter(|b| b.revision > self.baseline.money);
        let mut goods = self
            .goods
            .journal()
            .iter()
            .filter(|b| b.revision > self.baseline.goods);
        let mut contracts = self
            .contracts
            .journal()
            .iter()
            .filter(|b| b.revision > self.baseline.contracts);
        for (i, e) in self.journal.iter().enumerate() {
            let r = &e.receipt;
            if r.revision != i as u64 + 1
                || r.before != before
                || r.at < at
                || bootstrap.contains(&r.id)
                || child_ids.contains(&r.id)
                || !used.insert(r.id)
            {
                return Err(Error::Invariant);
            }
            self.known(e.actor)?;
            if let Cause::Event { event, .. } = r.cause {
                let order = (event.spec.at, event.spec.phase, event.spec.key);
                if last_order.is_some_and(|x| x >= order) {
                    return Err(Error::Invariant);
                }
                last_order = Some(order);
                if let Some(w) = r.watch {
                    self.audit_watch(event, w)?;
                    if !e.removed_watches.contains(&event.spec.key) {
                        return Err(Error::Invariant);
                    }
                }
                if typed(event.spec.kind) != r.watch.is_some()
                    || event.spec.at != r.at
                    || !occurrences.insert((event.spec.key, event.occurrence))
                    || watches.get(&event.spec.key).copied() != r.watch
                {
                    return Err(Error::Invariant);
                }
            } else if r.watch.is_some() || r.automatic_action {
                return Err(Error::Invariant);
            }
            if r.automatic_action {
                match (r.watch, &e.economy) {
                    (Some(Watch::Deadline { obligation, .. }), Economy::Contract(cmd))
                        if cmd.action == (c::Action::ObserveDeadline { obligation }) => {}
                    (Some(Watch::Inspect { obligation }), Economy::Contract(cmd))
                        if cmd.action == (c::Action::Inspect { obligation }) => {}
                    (
                        Some(Watch::Cargo { lot, .. }),
                        Economy::Direct {
                            money: None,
                            goods: Some(tx),
                        },
                    ) if tx.operations == [m::Operation::Arrive { cargo: lot }] => {}
                    (
                        Some(Watch::Production { order, .. }),
                        Economy::Direct {
                            money: None,
                            goods: Some(tx),
                        },
                    ) if tx.operations == [m::Operation::FinishProduction { order }] => {}
                    (
                        Some(Watch::Reserve {
                            target: ReserveTarget::Money(id),
                            ..
                        }),
                        Economy::Direct {
                            money: Some(tx),
                            goods: None,
                        },
                    ) if tx.tx.legs == [l::Leg::Expire { id }] => {}
                    (
                        Some(Watch::Reserve {
                            target: ReserveTarget::Goods(id),
                            ..
                        }),
                        Economy::Direct {
                            money: None,
                            goods: Some(tx),
                        },
                    ) if tx.operations == [m::Operation::ExpireHold { id }] => {}
                    _ => return Err(Error::Invariant),
                }
            } else if (r.watch.is_some() && e.economy != Economy::None)
                || matches!(&e.economy, Economy::Direct { goods: Some(tx), .. } if tx.operations.iter().any(|op| matches!(op, m::Operation::Arrive { .. } | m::Operation::FinishProduction { .. } | m::Operation::ExpireHold { .. })))
                || matches!(&e.economy, Economy::Direct { money: Some(tx), .. } if tx.tx.legs.iter().any(|leg| matches!(leg,l::Leg::Expire { .. } | l::Leg::EscrowPay { .. } | l::Leg::Enforced { .. })))
            {
                return Err(Error::Invariant);
            }
            let mut spawns: BTreeMap<_, _> = e
                .structural
                .iter()
                .filter_map(|s| {
                    if let Structural::Spawn {
                        key, kind, name, ..
                    } = s
                    {
                        Some((*key, (*kind, name)))
                    } else {
                        None
                    }
                })
                .collect();
            for &(key, id) in &r.created {
                let (kind, name) = spawns.remove(&key).ok_or(Error::Invariant)?;
                let record = self.world.record(id).ok_or(Error::Invariant)?;
                if !created.insert(id)
                    || record.kind != kind
                    || &record.name != name
                    || record.created_at != r.at
                {
                    return Err(Error::Invariant);
                }
            }
            if !spawns.is_empty() {
                return Err(Error::Invariant);
            }
            for op in &e.structural {
                if let Structural::Retire { entity, reason } = op {
                    let end = self
                        .world
                        .record(*entity)
                        .and_then(|r| r.retirement.as_ref())
                        .ok_or(Error::Invariant)?;
                    if end.at != r.at || &end.reason != reason {
                        return Err(Error::Invariant);
                    }
                }
            }
            let delayed = if let Some((lot, next)) = e.economy.cargo_delay() {
                let key = watches
                    .iter()
                    .find_map(|(&k, &watch)| match watch {
                        Watch::Cargo {
                            lot: current,
                            arrival,
                        } if current == lot && r.at < arrival && next > arrival => Some(k),
                        _ => None,
                    })
                    .ok_or(Error::Invariant)?;
                let phase = e
                    .queue
                    .iter()
                    .find_map(|edit| match *edit {
                        Edit::Reschedule { key: k, at, phase } if k == key && at == next => {
                            Some(phase)
                        }
                        _ => None,
                    })
                    .ok_or(Error::Invariant)?;
                let watch = Watch::Cargo { lot, arrival: next };
                if !e.removed_watches.contains(&key) || !e.added_watches.contains(&(key, watch)) {
                    return Err(Error::Invariant);
                }
                Some((
                    EventSpec {
                        key,
                        at: next,
                        phase,
                        kind: watch.kind(),
                        subject: None,
                        repeat: None,
                    },
                    watch,
                ))
            } else {
                None
            };
            for k in &e.removed_watches {
                if watches.remove(k).is_none() {
                    return Err(Error::Invariant);
                }
            }
            let mut linked =
                linked_outputs(&e.economy, &e.watch_links).map_err(|_| Error::Invariant)?;
            for (spec, watch) in e.economy.scheduled() {
                if !e.added_watches.contains(&(spec.key, watch))
                    || !e.queue.contains(&Edit::Schedule(spec))
                {
                    return Err(Error::Invariant);
                }
            }
            for &(k, w) in &e.added_watches {
                if w.protected()
                    && !e
                        .economy
                        .scheduled()
                        .chain(delayed)
                        .any(|(spec, watch)| spec.key == k && watch == w)
                {
                    return Err(Error::Invariant);
                }
                if let Some(promise) = linked.remove(&k) {
                    match w {
                        Watch::Deadline { obligation, due }
                            if obligation == promise.id && due == promise.due => {}
                        Watch::Inspect { obligation } if obligation == promise.id => {}
                        _ => return Err(Error::Invariant),
                    }
                } else if matches!(e.economy, Economy::Independent(_)) {
                    return Err(Error::Invariant);
                }
                let spec = delayed
                    .filter(|(spec, _)| spec.key == k)
                    .map(|(spec, _)| spec)
                    .or_else(|| {
                        e.queue.iter().find_map(|q| {
                            if let Edit::Schedule(s) = q {
                                if s.key == k {
                                    Some(*s)
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        })
                    })
                    .ok_or(Error::Invariant)?;
                self.audit_watch(
                    Event {
                        spec,
                        occurrence: 0,
                    },
                    w,
                )?;
                if watches.insert(k, w).is_some() {
                    return Err(Error::Invariant);
                }
            }
            if !linked.is_empty() {
                return Err(Error::Invariant);
            }
            if let Economy::Direct { money, goods } = &e.economy {
                for leg in money.iter().flat_map(|tx| &tx.tx.legs) {
                    if let l::Leg::Account(l::AccountChange::Succeed { former, .. }) = *leg {
                        self.retired_by(former, r.at)?;
                    }
                }
                for op in goods.iter().flat_map(|tx| &tx.operations) {
                    if let m::Operation::Warehouse(m::WarehouseChange::Succeed { former, .. }) = *op
                    {
                        self.retired_by(former, r.at)?;
                    }
                }
            }
            if let Economy::Contract(c::Command {
                action: c::Action::InheritParty { former, .. },
                ..
            }) = &e.economy
            {
                self.retired_by(*former, r.at)?;
            }
            if let Economy::Direct {
                goods: Some(tx), ..
            } = &e.economy
            {
                for op in &tx.operations {
                    if let m::Operation::Property(p::Action::InheritShare { former, .. }) = *op {
                        self.retired_by(former, r.at)?;
                    }
                }
            }
            let mut md = 0;
            let mut gd = 0;
            let mut cd = 0;
            match &e.economy {
                Economy::None => {}
                Economy::Direct { money: a, goods: b } => {
                    if let Some(a) = a {
                        let j = money.next().ok_or(Error::Invariant)?;
                        if a.tx.id != r.id
                            || a.tx.actor != e.actor
                            || j.at != r.at
                            || j.revision != r.after.money
                            || j.entries.len() != 1
                            || &j.entries[0].authorization != a
                            || j.contract
                            || j.joint != b.is_some()
                        {
                            return Err(Error::Invariant);
                        }
                        md = 1;
                    }
                    if let Some(b) = b {
                        let j = goods.next().ok_or(Error::Invariant)?;
                        if b.id != r.id
                            || b.actor != e.actor
                            || j.at != r.at
                            || j.revision != r.after.goods
                            || j.transactions.as_slice() != std::slice::from_ref(b)
                            || j.contract
                            || j.joint != a.is_some()
                        {
                            return Err(Error::Invariant);
                        }
                        gd = 1;
                    }
                }
                Economy::Contract(tx) => {
                    if let Some(history) = &mut pledges {
                        history.record(&tx.action);
                    }
                    let j = contracts.next().ok_or(Error::Invariant)?;
                    if tx.id != r.id
                        || tx.actor != e.actor
                        || j.money_basis_revision != before.money
                        || j.goods_basis_revision != before.goods
                        || j.at != r.at
                        || j.revision != r.after.contracts
                        || &j.command != tx
                    {
                        return Err(Error::Invariant);
                    }
                    cd = 1;
                    match j.evidence {
                        Some(c::Evidence::Money(rev)) => {
                            let b = money.next().ok_or(Error::Invariant)?;
                            if b.revision != rev || rev != r.after.money || !b.contract {
                                return Err(Error::Invariant);
                            }
                            md = 1;
                        }
                        Some(c::Evidence::Goods(rev)) => {
                            let b = goods.next().ok_or(Error::Invariant)?;
                            if b.revision != rev || rev != r.after.goods || !b.contract {
                                return Err(Error::Invariant);
                            }
                            gd = 1;
                        }
                        None => {}
                    }
                }
                Economy::Independent(economy) => {
                    let parts = economy
                        .split(r.id, e.actor, |id| {
                            bootstrap.contains(&id) || used.contains(&id) || !child_ids.insert(id)
                        })
                        .map_err(|_| Error::Invariant)?;
                    let history = pledges.as_mut().ok_or(Error::Invariant)?;
                    let mut access = EconomicAccess::new(&parts);
                    for part in &parts.contracts {
                        let tx = part.primary();
                        if let c::Action::Attach { key, .. } = tx.action {
                            if history.keys.contains(&key) {
                                return Err(Error::Invariant);
                            }
                        }
                        if let ContractPart::Secured(bundle) = part {
                            let claim = bundle.claim().map_err(|_| Error::Invariant)?;
                            if history.keys.contains(&c::Security::Lien(claim.asset)) {
                                return Err(Error::Invariant);
                            }
                            staged_liens.entry(r.after.goods).or_default().push(claim);
                        }
                        access
                            .claim(
                                &tx.action,
                                c::observed_security(&tx.action, |id| {
                                    history.by_obligation.get(&id).copied()
                                }),
                            )
                            .map_err(|_| Error::Invariant)?;
                    }
                    if !parts.money.is_empty() {
                        let j = money.next().ok_or(Error::Invariant)?;
                        if j.at != r.at
                            || j.revision != r.after.money
                            || j.joint != parts.joint
                            || j.contract
                            || !j.entries.iter().map(|x| &x.authorization).eq(parts.money)
                        {
                            return Err(Error::Invariant);
                        }
                        md = 1;
                    }
                    if !parts.goods.is_empty() {
                        let j = goods.next().ok_or(Error::Invariant)?;
                        if j.at != r.at
                            || j.revision != r.after.goods
                            || j.joint != parts.joint
                            || j.contract
                            || !j.transactions.iter().eq(parts.goods)
                        {
                            return Err(Error::Invariant);
                        }
                        gd = 1;
                    }
                    for part in parts.contracts {
                        let tx = part.primary();
                        let j = contracts.next().ok_or(Error::Invariant)?;
                        cd += 1;
                        if j.at != r.at
                            || before.contracts.checked_add(cd) != Some(j.revision)
                            || j.money_basis_revision != before.money
                            || j.goods_basis_revision != before.goods
                            || &j.command != tx
                        {
                            return Err(Error::Invariant);
                        }
                        match j.evidence {
                            Some(c::Evidence::Money(rev)) if md == 0 => {
                                let b = money.next().ok_or(Error::Invariant)?;
                                if b.revision != rev || rev != r.after.money || !b.contract {
                                    return Err(Error::Invariant);
                                }
                                md = 1;
                            }
                            Some(c::Evidence::Goods(rev)) if gd == 0 => {
                                let b = goods.next().ok_or(Error::Invariant)?;
                                if b.revision != rev || rev != r.after.goods || !b.contract {
                                    return Err(Error::Invariant);
                                }
                                gd = 1;
                            }
                            None => {}
                            _ => return Err(Error::Invariant),
                        }
                        history.record(&tx.action);
                        if let ContractPart::Secured(bundle) = part {
                            let attachment = bundle.attachment().map_err(|_| Error::Invariant)?;
                            let j = contracts.next().ok_or(Error::Invariant)?;
                            cd += 1;
                            if j.at != r.at
                                || before.contracts.checked_add(cd) != Some(j.revision)
                                || j.money_basis_revision != before.money
                                || j.goods_basis_revision != before.goods
                                || j.command != attachment
                                || j.evidence.is_some()
                                || j.observed != Some(1)
                            {
                                return Err(Error::Invariant);
                            }
                            history.record(&attachment.action);
                        }
                    }
                }
            }
            if r.after.money.checked_sub(before.money) != Some(md)
                || r.after.goods.checked_sub(before.goods) != Some(gd)
                || r.after.contracts.checked_sub(before.contracts) != Some(cd)
                || !matches!(r.after.world.checked_sub(before.world), Some(0 | 1))
                || !matches!(r.after.agenda.checked_sub(before.agenda), Some(0 | 1))
            {
                return Err(Error::Invariant);
            }
            before = r.after;
            at = r.at;
        }
        self.goods.audit_with_liens(staged_liens)?;
        if money.next().is_some()
            || goods.next().is_some()
            || contracts.next().is_some()
            || before != self.revisions()
            || at != self.now()
            || used != self.used
            || watches != self.watches
            || self.revision != self.journal.len() as u64
        {
            return Err(Error::Invariant);
        }
        for e in self.agenda.pending() {
            if typed(e.spec.kind) != self.watches.contains_key(&e.spec.key) {
                return Err(Error::Invariant);
            }
            if let Some(&w) = self.watches.get(&e.spec.key) {
                self.audit_watch(*e, w)?;
            }
        }
        if self.watches.keys().any(|&k| self.agenda.get(k).is_none()) {
            return Err(Error::Invariant);
        }
        Ok(())
    }
}

#[cfg(any(windows, target_os = "linux"))]
impl Simulation {
    fn audit_hot(&self, mut revision: u64) -> Result<(), Error> {
        self.world.validate()?;
        self.agenda.validate()?;
        self.money.audit()?;
        self.goods.audit()?;
        self.contracts.audit()?;
        exchange::audit_links(&self.money, &self.goods)?;
        c::audit_links(&self.contracts, &self.money, &self.goods)?;
        self.audit_references()?;
        if self.now() != self.agenda.now()
            || self.money.at() > self.now()
            || self.goods.at() > self.now()
            || self.contracts.at() > self.now()
            || self.used.len() as u64 != self.revision
            || self.used.iter().any(|id| id.source == 0 || id.serial == 0)
        {
            return Err(Error::Invariant);
        }
        let mut before = self.baseline;
        let mut at = self.baseline_at;
        for entry in &self.journal {
            revision = revision.checked_add(1).ok_or(Error::Overflow)?;
            let receipt = &entry.receipt;
            if receipt.revision != revision
                || receipt.at < at
                || receipt.before != before
                || !self.used.contains(&receipt.id)
            {
                return Err(Error::Invariant);
            }
            before = receipt.after;
            at = receipt.at;
        }
        if revision != self.revision || before != self.revisions() || at != self.now() {
            return Err(Error::Invariant);
        }
        for event in self.agenda.pending() {
            if let Some(&watch) = self.watches.get(&event.spec.key) {
                self.audit_watch(*event, watch)?;
            } else if typed(event.spec.kind) {
                return Err(Error::WatchMismatch);
            }
        }
        if self
            .watches
            .keys()
            .any(|&key| self.agenda.get(key).is_none())
        {
            return Err(Error::WatchMismatch);
        }
        Ok(())
    }

    pub(crate) fn hot(&self) -> crate::checkpoint::hot::State {
        crate::checkpoint::hot::State {
            revision: self.revision,
            world: self.world.checkpoint(),
            agenda: self.agenda.checkpoint(),
            money: self.money.hot(),
            goods: self.goods.hot(),
            contracts: self.contracts.hot(),
            watches: self.watches.clone(),
            used: self.used.clone(),
        }
    }

    pub(crate) fn from_hot(
        key: WorldKey,
        state: crate::checkpoint::hot::State,
    ) -> Result<Self, Error> {
        let world = World::restore(key, state.world)?;
        let agenda = Agenda::restore(state.agenda)?;
        let money = l::Ledger::from_hot(key, state.money)?;
        let goods = m::Store::from_hot(key, state.goods)?;
        let contracts = c::Book::from_hot(key, state.contracts)?;
        let baseline = Revisions {
            world: world.revision(),
            agenda: agenda.revision(),
            money: money.revision(),
            goods: goods.revision(),
            contracts: contracts.revision(),
        };
        let baseline_at = world.now();
        let instance = crate::runtime_id::next(&NEXT).map_err(|_| Error::Overflow)?;
        let out = Self {
            instance,
            revision: state.revision,
            world,
            agenda,
            money,
            goods,
            contracts,
            watches: state.watches,
            used: state.used,
            journal: vec![],
            journal_base: Some(state.revision),
            baseline,
            baseline_at,
        };
        out.audit()?;
        Ok(out)
    }

    /// Re-create the checked, normalized plan against the recovered opening revision.
    /// Component scope here is derived from already-approved mutation effects.
    pub(crate) fn prepare_wal_replay(&self, entry: &Entry) -> Result<Prepared, Error> {
        use crate::components::{AccessPlan, Scope};

        let receipt = &entry.receipt;
        if self.revision.checked_add(1) != Some(receipt.revision)
            || self.revisions() != receipt.before
        {
            return Err(Error::Invariant);
        }
        let mode = match receipt.cause {
            Cause::Idle => Mode::Idle { at: receipt.at },
            Cause::Event { event, disposition } => {
                let ticket = self.agenda.peek_due(receipt.at)?.ok_or(Error::Invariant)?;
                if ticket.event() != event {
                    return Err(Error::Invariant);
                }
                Mode::Event {
                    ticket,
                    disposition,
                }
            }
        };
        let mut plan = Plan::new(receipt.id, entry.actor, entry.memo.clone());
        plan.structural = entry.structural.clone();
        if !receipt.automatic_action {
            plan.economy = entry.economy.clone();
        }
        if !entry.mutations.is_empty() {
            let scope = Scope::entities(entry.mutations.iter().map(|m| m.entity));
            let writes: BTreeSet<_> = entry.mutations.iter().map(|m| m.change.id()).collect();
            let access = AccessPlan::new(&[], &writes.into_iter().collect::<Vec<_>>())
                .map_err(StructuralError::from)?;
            let snapshot = self
                .world
                .snapshot_scoped(&access, &scope, None, &[])
                .map_err(StructuralError::from)?;
            plan.components.push(ComponentBatch {
                snapshot,
                mutations: entry.mutations.clone(),
            });
        }
        let watches: BTreeMap<_, _> = entry.added_watches.iter().copied().collect();
        for &edit in &entry.queue {
            let intent = match edit {
                Edit::Schedule(spec) => match watches.get(&spec.key) {
                    Some(Watch::Deadline { obligation, .. }) => QueueIntent::Deadline {
                        key: spec.key,
                        obligation: *obligation,
                        phase: spec.phase,
                    },
                    Some(Watch::Inspect { obligation }) => QueueIntent::Inspect {
                        key: spec.key,
                        obligation: *obligation,
                        at: spec.at,
                        phase: spec.phase,
                    },
                    Some(
                        Watch::Cargo { .. } | Watch::Production { .. } | Watch::Reserve { .. },
                    ) => continue,
                    None => QueueIntent::Raw(edit),
                },
                Edit::Reschedule { key, .. }
                    if entry.economy.cargo_delay().is_some() && watches.contains_key(&key) =>
                {
                    continue
                }
                _ => QueueIntent::Raw(edit),
            };
            plan.queue.push(intent);
        }
        self.prepare_linked(self.basis(), mode, plan, entry.watch_links.clone())
    }
}

impl Simulation {
    pub(crate) fn checkpoint(&self) -> crate::checkpoint::Checkpoint {
        crate::checkpoint::Checkpoint {
            world: self.world.checkpoint(),
            agenda: self.agenda.checkpoint(),
            money: self.money.checkpoint(),
            goods: self.goods.checkpoint(),
            contracts: self.contracts.journal().to_vec(),
            revision: self.revision,
            baseline: self.baseline,
            baseline_at: self.baseline_at,
            watches: self.watches.clone(),
            journal: self.journal.clone(),
        }
    }
    pub(crate) fn restore(
        key: WorldKey,
        state: crate::checkpoint::Checkpoint,
    ) -> Result<Self, Error> {
        let world = World::restore(key, state.world)?;
        let agenda = Agenda::restore(state.agenda)?;
        let money = l::Ledger::restore(key, state.money)?;
        let goods = m::Store::restore(key, state.goods)?;
        let contracts = c::Book::restore(key, state.contracts)?;
        let instance = crate::runtime_id::next(&NEXT).map_err(|_| Error::Overflow)?;
        let used = state.journal.iter().map(|e| e.receipt.id).collect();
        let out = Self {
            instance,
            revision: state.revision,
            world,
            agenda,
            money,
            goods,
            contracts,
            watches: state.watches,
            used,
            journal: state.journal,
            journal_base: None,
            baseline: state.baseline,
            baseline_at: state.baseline_at,
        };
        out.audit()?;
        Ok(out)
    }
}

impl Economy {
    fn cargo_delay(&self) -> Option<(m::LotId, Instant)> {
        let Self::Direct {
            goods: Some(tx), ..
        } = self
        else {
            return None;
        };
        let [m::Operation::DelayTransit { cargo, arrival }] = tx.operations.as_slice() else {
            return None;
        };
        Some((*cargo, *arrival))
    }

    fn scheduled(&self) -> impl Iterator<Item = (EventSpec, Watch)> {
        let timed = match self {
            Self::Direct { money, goods } => [
                money.as_ref().and_then(|tx| match tx.tx.legs.as_slice() {
                    [l::Leg::HoldUntil { id, expiry, .. }
                    | l::Leg::FundEscrow { id, expiry, .. }] => {
                        Some((ReserveTarget::Money(*id), *expiry))
                    }
                    _ => None,
                }),
                goods
                    .as_ref()
                    .and_then(|tx| match tx.operations.as_slice() {
                        [m::Operation::HoldUntil { id, expiry, .. }] => {
                            Some((ReserveTarget::Goods(*id), *expiry))
                        }
                        _ => None,
                    }),
            ],
            _ => [None, None],
        };
        self.completion()
            .into_iter()
            .chain(timed.into_iter().flatten().map(|(target, expiry)| {
                let watch = Watch::Reserve {
                    target,
                    due: expiry.at,
                };
                (
                    EventSpec {
                        key: expiry.event,
                        at: expiry.at,
                        phase: 0,
                        kind: watch.kind(),
                        subject: None,
                        repeat: None,
                    },
                    watch,
                )
            }))
    }

    fn completion(&self) -> Option<(EventSpec, Watch)> {
        let Self::Direct {
            goods: Some(tx), ..
        } = self
        else {
            return None;
        };
        let (key, at, phase, watch) = match tx.operations.as_slice() {
            [m::Operation::Dispatch(d)] => (
                d.event,
                d.arrival,
                d.phase,
                Watch::Cargo {
                    lot: d.cargo,
                    arrival: d.arrival,
                },
            ),
            [m::Operation::BeginProduction(o)] => (
                o.event,
                o.finish,
                o.phase,
                Watch::Production {
                    order: tx.id,
                    finish: o.finish,
                },
            ),
            _ => return None,
        };
        Some((
            EventSpec {
                key,
                at,
                phase,
                kind: watch.kind(),
                subject: None,
                repeat: None,
            },
            watch,
        ))
    }
}

impl Simulation {
    fn automatic_goods(
        &self,
        watch: Watch,
        cause: Cause,
        at: Instant,
    ) -> Result<Option<m::Operation>, Error> {
        let (event_key, due, op) = match watch {
            Watch::Cargo { lot, arrival } => {
                let t = self.goods.transit(lot).ok_or(Error::WatchMismatch)?;
                if arrival != t.arrival {
                    return Err(Error::WatchMismatch);
                }
                (t.event, arrival, m::Operation::Arrive { cargo: lot })
            }
            Watch::Production { order, finish } => {
                let job = self.goods.work(order).ok_or(Error::WatchMismatch)?;
                if finish != job.order.finish {
                    return Err(Error::WatchMismatch);
                }
                (
                    job.order.event,
                    finish,
                    m::Operation::FinishProduction { order },
                )
            }
            _ => return Ok(None),
        };
        if !matches!(cause, Cause::Event { event, disposition: Disposition::Stop } if event.spec.key == event_key)
            || at != due
        {
            return Err(Error::WatchMismatch);
        }
        Ok(Some(op))
    }
}
