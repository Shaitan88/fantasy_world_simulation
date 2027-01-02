//! Promises are not balances. A settlement changes an obligation only together with
//! a verified real payment/delivery. Single-writer, in-memory expected-error atomicity.
use crate::entity::{EntityId, WorldKey};
use crate::holds::ReservationId;
use crate::time::Instant;
use crate::units::Money;
use crate::{ledger as l, materials as m, property as p};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct AgreementId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ObligationId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Terms {
    Money(l::CurrencyId),
    Goods {
        resource: m::ResourceId,
        min_quality: u16,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Agreement {
    pub id: AgreementId,
    pub a: EntityId,
    pub b: EntityId,
    pub label: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Promise {
    pub id: ObligationId,
    pub debtor: EntityId,
    pub creditor: EntityId,
    pub terms: Terms,
    pub amount: u64,
    pub due: Instant,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Security {
    MoneyHold(ReservationId),
    GoodsHold(ReservationId),
    Lien(p::AssetId),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pledge {
    pub key: Security,
    pub observed: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Pending,
    Overdue,
    Uncollectible,
    Fulfilled,
    ClosedWaived,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Party {
    Debtor,
    Creditor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Guarantee {
    pub guarantor: EntityId,
    pub limit: u64,
    pub paid: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mandate {
    pub officer: EntityId,
    pub rank: u16,
    pub limit: u64,
    pub collected: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Obligation {
    pub original_parties: Option<(EntityId, EntityId)>,
    pub debtor_heir: Option<EntityId>,
    pub creditor_heir: Option<EntityId>,
    pub guarantee: Option<Guarantee>,
    pub mandate: Option<Mandate>,
    pub agreement: AgreementId,
    pub promise: Promise,
    pub due: Instant,
    pub created: Instant,
    pub paid: u64,
    pub waived: u64,
    pub uncollectible: bool,
    pub late_count: u64,
    pub late_recorded: bool,
    pub security: Option<Pledge>,
    pub security_losses: u64,
}
impl Obligation {
    pub fn remaining(&self) -> u64 {
        self.promise.amount - self.paid - self.waived
    }
    pub fn status(&self, at: Instant) -> Status {
        if self.remaining() == 0 {
            if self.waived == 0 {
                Status::Fulfilled
            } else {
                Status::ClosedWaived
            }
        } else if self.uncollectible {
            Status::Uncollectible
        } else if at > self.due {
            Status::Overdue
        } else {
            Status::Pending
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    NominateHeir {
        obligation: ObligationId,
        side: Party,
        heir: Option<EntityId>,
    },
    ReplaceParty {
        obligation: ObligationId,
        side: Party,
        former: EntityId,
        next: EntityId,
    },
    InheritParty {
        obligation: ObligationId,
        side: Party,
        former: EntityId,
        heir: EntityId,
    },
    Guarantee {
        obligation: ObligationId,
        guarantor: EntityId,
        limit: u64,
    },
    ReleaseGuarantee {
        obligation: ObligationId,
    },
    PayGuarantee {
        obligation: ObligationId,
        from: l::AccountId,
        to: l::AccountId,
        amount: u64,
    },
    AuthorizeEnforcement {
        obligation: ObligationId,
        officer: EntityId,
        rank: u16,
        limit: u64,
    },
    RevokeEnforcement {
        obligation: ObligationId,
    },
    Enforce {
        obligation: ObligationId,
        from: l::AccountId,
        to: l::AccountId,
        amount: u64,
        hold: Option<ReservationId>,
    },
    Open {
        agreement: Agreement,
        promises: Vec<Promise>,
    },
    OpenLoan {
        agreement: Agreement,
        promise: Promise,
        from: l::AccountId,
        to: l::AccountId,
        principal: u64,
    },
    Pay {
        obligation: ObligationId,
        from: l::AccountId,
        to: l::AccountId,
        amount: u64,
        hold: Option<ReservationId>,
    },
    PayEscrow {
        obligation: ObligationId,
        from: l::AccountId,
        to: l::AccountId,
        amount: u64,
        hold: ReservationId,
    },
    Deliver {
        obligation: ObligationId,
        from: m::LotId,
        to: m::ContainerId,
        new_lot: m::LotId,
        units: u64,
        hold: Option<ReservationId>,
    },
    ObserveDeadline {
        obligation: ObligationId,
    },
    Reschedule {
        obligation: ObligationId,
        due: Instant,
    },
    Waive {
        obligation: ObligationId,
        amount: u64,
    },
    SetUncollectible {
        obligation: ObligationId,
        value: bool,
    },
    Attach {
        obligation: ObligationId,
        key: Security,
    },
    Inspect {
        obligation: ObligationId,
    },
    Detach {
        obligation: ObligationId,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Command {
    pub id: l::TxId,
    pub actor: EntityId,
    pub memo: String,
    pub approvers: BTreeSet<EntityId>,
    pub action: Action,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Evidence {
    Money(u64),
    Goods(u64),
}
/// observed is a read of actual security at opening. In a settlement, used
/// collateral is subtracted separately; it is not classified as a breach.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub revision: u64,
    pub at: Instant,
    pub command: Command,
    pub evidence: Option<Evidence>,
    pub observed: Option<u64>,
    pub money_basis_revision: u64,
    pub goods_basis_revision: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Unknown,
    Duplicate,
    Unauthorized,
    Closed,
    NoChange,
    Overpay,
    WrongTerms,
    PartyMismatch,
    SecurityMismatch,
    SecurityInUse,
    EncumberedParty,
    NotDue,
    Priority,
    Limit,
    Past,
    ForeignBasis,
    StaleBasis,
    WorldMismatch,
    Overflow,
    Invariant,
    Money(l::LedgerError),
    Goods(m::Error),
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
    pub basis: Basis,
    pub at: Instant,
    pub agreements: BTreeMap<AgreementId, Agreement>,
    pub obligations: BTreeMap<ObligationId, Obligation>,
}
#[derive(Debug)]
pub struct Book {
    world: WorldKey,
    instance: u64,
    revision: u64,
    at: Instant,
    agreements: BTreeMap<AgreementId, Agreement>,
    obligations: BTreeMap<ObligationId, Obligation>,
    securities: BTreeMap<Security, ObligationId>,
    due: BTreeSet<(Instant, ObligationId)>,
    enforcement: BTreeSet<rights::EnforcementKey>,
    used: BTreeSet<l::TxId>,
    journal: Vec<Entry>,
    #[cfg(any(windows, target_os = "linux"))]
    compact: bool,
}
#[derive(Debug)]
struct Delta {
    agreement: Option<Agreement>,
    rows: Vec<Obligation>,
    entry: Entry,
}
/// Conflicts between commands staged against the same opening Book.
#[derive(Default)]
pub(crate) struct IndependentWrites {
    agreements: BTreeSet<AgreementId>,
    obligations: BTreeSet<ObligationId>,
    securities: BTreeSet<Security>,
}

impl IndependentWrites {
    pub(crate) fn claim_security(&mut self, key: Security) -> bool {
        self.securities.insert(key)
    }
    pub(crate) fn claim(&mut self, action: &Action) -> bool {
        match action {
            Action::Open {
                agreement,
                promises,
            } => {
                self.agreements.insert(agreement.id)
                    && promises
                        .iter()
                        .all(|promise| self.obligations.insert(promise.id))
            }
            Action::OpenLoan {
                agreement, promise, ..
            } => self.agreements.insert(agreement.id) && self.obligations.insert(promise.id),
            Action::Attach { obligation, key } => {
                self.obligations.insert(*obligation) && self.securities.insert(*key)
            }
            other => id_of(other).is_some_and(|id| self.obligations.insert(id)),
        }
    }
}
#[derive(Debug)]
pub struct Prepared {
    bases: PrepareBases,
    delta: Delta,
    settlement: Settlement,
}
#[derive(Debug)]
enum Settlement {
    None,
    Money(l::Prepared),
    Goods(m::Prepared),
}
impl Prepared {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn wal_evidence(
        &self,
    ) -> (&Entry, Option<&l::JournalBatch>, Option<&m::JournalBatch>) {
        let (money, goods) = match &self.settlement {
            Settlement::None => (None, None),
            Settlement::Money(p) => (Some(p.journal()), None),
            Settlement::Goods(p) => (None, Some(p.journal())),
        };
        (&self.delta.entry, money, goods)
    }
    pub(crate) fn offset_book_revision(&mut self, offset: u64) -> Result<(), Error> {
        self.delta.entry.revision = self
            .delta
            .entry
            .revision
            .checked_add(offset)
            .ok_or(Error::Overflow)?;
        Ok(())
    }

    /// Stage a second journal entry against the single obligation opened by this loan.
    /// The coordinator proves the actual lien in the independently prepared Store delta.
    pub(crate) fn stage_loan_lien(
        &self,
        book: &Book,
        command: Command,
        goods: &m::Prepared,
    ) -> Result<Self, Error> {
        let Action::Attach {
            obligation,
            key: Security::Lien(asset),
        } = command.action
        else {
            return Err(Error::Invariant);
        };
        let [row] = self.delta.rows.as_slice() else {
            return Err(Error::Invariant);
        };
        if !matches!(self.delta.entry.command.action, Action::OpenLoan { .. })
            || row.promise.id != obligation
        {
            return Err(Error::Invariant);
        }
        if !goods.proves_lien(m::LienClaim {
            asset,
            debtor: row.promise.debtor,
            creditor: row.promise.creditor,
        }) {
            return Err(Error::SecurityMismatch);
        }
        let mut row = row.clone();
        book.attach(&mut row, &command, Security::Lien(asset), 1)?;
        let loan = &self.delta.entry;
        Ok(Self {
            bases: self.bases,
            delta: Delta {
                agreement: None,
                rows: vec![row],
                entry: Entry {
                    revision: loan.revision.checked_add(1).ok_or(Error::Overflow)?,
                    at: loan.at,
                    command,
                    evidence: None,
                    observed: Some(1),
                    money_basis_revision: loan.money_basis_revision,
                    goods_basis_revision: loan.goods_basis_revision,
                },
            },
            settlement: Settlement::None,
        })
    }
}

pub(crate) fn observed_security(
    action: &Action,
    opening_pledge: impl Fn(ObligationId) -> Option<Security>,
) -> Option<Security> {
    match *action {
        Action::Attach { key, .. } => Some(key),
        Action::PayGuarantee { obligation, .. }
        | Action::Enforce { obligation, .. }
        | Action::PayEscrow { obligation, .. }
        | Action::Pay { obligation, .. }
        | Action::Deliver { obligation, .. }
        | Action::Inspect { obligation } => opening_pledge(obligation),
        _ => None,
    }
}
#[derive(Clone, Copy, Debug)]
pub struct PrepareBases {
    pub book: Basis,
    pub money: l::Basis,
    pub goods: m::Basis,
}
fn approve(c: &Command, e: EntityId) -> Result<(), Error> {
    if c.approvers.contains(&e) {
        Ok(())
    } else {
        Err(Error::Unauthorized)
    }
}
fn take(row: &Obligation, n: u64) -> Result<(), Error> {
    if n == 0 {
        Err(Error::Invalid)
    } else if n > row.remaining() {
        Err(Error::Overpay)
    } else {
        Ok(())
    }
}
fn id_of(a: &Action) -> Option<ObligationId> {
    match *a {
        Action::Open { .. } | Action::OpenLoan { .. } => None,
        Action::NominateHeir { obligation, .. }
        | Action::ReplaceParty { obligation, .. }
        | Action::InheritParty { obligation, .. }
        | Action::Guarantee { obligation, .. }
        | Action::ReleaseGuarantee { obligation }
        | Action::AuthorizeEnforcement { obligation, .. }
        | Action::RevokeEnforcement { obligation }
        | Action::PayGuarantee { obligation, .. }
        | Action::Enforce { obligation, .. }
        | Action::PayEscrow { obligation, .. }
        | Action::Pay { obligation, .. }
        | Action::Deliver { obligation, .. }
        | Action::ObserveDeadline { obligation }
        | Action::Reschedule { obligation, .. }
        | Action::Waive { obligation, .. }
        | Action::SetUncollectible { obligation, .. }
        | Action::Attach { obligation, .. }
        | Action::Inspect { obligation }
        | Action::Detach { obligation } => Some(obligation),
    }
}
fn valid_terms(t: Terms) -> bool {
    match t {
        Terms::Money(c) => c.0 != 0,
        Terms::Goods {
            resource,
            min_quality,
        } => resource.0 != 0 && min_quality <= 10000,
    }
}
fn observe(row: &mut Obligation, n: u64, used: u64) -> Result<(), Error> {
    let s = row.security.as_mut().ok_or(Error::SecurityMismatch)?;
    if n < s.observed {
        row.security_losses = row.security_losses.checked_add(1).ok_or(Error::Overflow)?;
    }
    s.observed = n.checked_sub(used).ok_or(Error::SecurityMismatch)?;
    Ok(())
}
impl Book {
    pub fn new(world: WorldKey) -> Result<Self, Error> {
        let instance = crate::runtime_id::next(&NEXT).map_err(|_| Error::Overflow)?;
        Ok(Self {
            world,
            instance,
            revision: 0,
            at: Instant::new(0),
            agreements: BTreeMap::new(),
            obligations: BTreeMap::new(),
            securities: BTreeMap::new(),
            due: BTreeSet::new(),
            enforcement: BTreeSet::new(),
            used: BTreeSet::new(),
            journal: vec![],
            #[cfg(any(windows, target_os = "linux"))]
            compact: false,
        })
    }
    pub fn world(&self) -> WorldKey {
        self.world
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
            basis: self.basis(),
            at: self.at,
            agreements: self.agreements.clone(),
            obligations: self.obligations.clone(),
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn at(&self) -> Instant {
        self.at
    }
    pub fn agreement(&self, id: AgreementId) -> Option<&Agreement> {
        self.agreements.get(&id)
    }
    pub fn obligation(&self, id: ObligationId) -> Option<&Obligation> {
        self.obligations.get(&id)
    }
    pub fn journal(&self) -> &[Entry] {
        &self.journal
    }
    pub fn has_transaction(&self, id: l::TxId) -> bool {
        self.used.contains(&id)
    }
    pub fn agreements(&self) -> impl Iterator<Item = &Agreement> {
        self.agreements.values()
    }
    pub(crate) fn open_money_obligation(&self, owner: EntityId, currency: l::CurrencyId) -> bool {
        self.obligations.values().any(|o| {
            o.remaining() > 0
                && o.promise.terms == Terms::Money(currency)
                && (o.promise.debtor == owner || o.promise.creditor == owner)
        })
    }
    pub fn overdue(&self, at: Instant) -> Vec<ObligationId> {
        self.due
            .iter()
            .take_while(|(d, _)| *d < at)
            .map(|(_, i)| *i)
            .collect()
    }
    pub fn pledged_to(&self, key: Security) -> Option<ObligationId> {
        self.securities.get(&key).copied()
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
    fn attach(
        &self,
        row: &mut Obligation,
        command: &Command,
        key: Security,
        observed: u64,
    ) -> Result<(), Error> {
        approve(command, row.promise.debtor)?;
        approve(command, row.promise.creditor)?;
        if row.security.is_some() || self.securities.contains_key(&key) {
            return Err(Error::SecurityInUse);
        }
        if observed == 0 {
            return Err(Error::SecurityMismatch);
        }
        row.security = Some(Pledge { key, observed });
        Ok(())
    }
    fn stage(&self, e: Entry) -> Result<Delta, Error> {
        if e.at < self.at {
            return Err(Error::Past);
        }
        if e.revision != self.revision.checked_add(1).ok_or(Error::Overflow)? {
            return Err(Error::Invariant);
        }
        let c = &e.command;
        if c.id.source == 0 || c.id.serial == 0 || c.memo.trim().is_empty() || c.memo.len() > 256 {
            return Err(Error::Invalid);
        }
        if self.used.contains(&c.id) {
            return Err(Error::Duplicate);
        }
        let needs = match c.action {
            Action::PayEscrow { .. }
            | Action::Pay { .. }
            | Action::OpenLoan { .. }
            | Action::PayGuarantee { .. }
            | Action::Enforce { .. } => Some(Evidence::Money(
                e.money_basis_revision
                    .checked_add(1)
                    .ok_or(Error::Overflow)?,
            )),
            Action::Deliver { .. } => Some(Evidence::Goods(
                e.goods_basis_revision
                    .checked_add(1)
                    .ok_or(Error::Overflow)?,
            )),
            _ => None,
        };
        if e.evidence != needs {
            return Err(Error::Invariant);
        }
        let open = match &c.action {
            Action::Open {
                agreement,
                promises,
            } => Some((agreement, promises.as_slice())),
            Action::OpenLoan {
                agreement,
                promise,
                principal,
                ..
            } => {
                if *principal == 0
                    || *principal > promise.amount
                    || !matches!(promise.terms, Terms::Money(_))
                {
                    return Err(Error::Invalid);
                }
                Some((agreement, std::slice::from_ref(promise)))
            }
            _ => None,
        };
        if let Some((agreement, promises)) = open {
            if e.observed.is_some()
                || agreement.id.0 == 0
                || agreement.a == agreement.b
                || agreement.label.trim().is_empty()
                || agreement.label.len() > 128
                || promises.is_empty()
            {
                return Err(Error::Invalid);
            }
            if self.agreements.contains_key(&agreement.id) {
                return Err(Error::Duplicate);
            }
            approve(c, agreement.a)?;
            approve(c, agreement.b)?;
            let mut rows = Vec::new();
            let mut seen = BTreeSet::new();
            for pr in promises {
                if pr.id.0 == 0 || pr.amount == 0 || pr.due < e.at || !valid_terms(pr.terms) {
                    return Err(Error::Invalid);
                }
                if self.obligations.contains_key(&pr.id) || !seen.insert(pr.id) {
                    return Err(Error::Duplicate);
                }
                if !((pr.debtor == agreement.a && pr.creditor == agreement.b)
                    || (pr.debtor == agreement.b && pr.creditor == agreement.a))
                {
                    return Err(Error::PartyMismatch);
                }
                rows.push(Obligation {
                    original_parties: None,
                    debtor_heir: None,
                    creditor_heir: None,
                    guarantee: None,
                    mandate: None,
                    agreement: agreement.id,
                    promise: *pr,
                    due: pr.due,
                    created: e.at,
                    paid: 0,
                    waived: 0,
                    uncollectible: false,
                    late_count: 0,
                    late_recorded: false,
                    security: None,
                    security_losses: 0,
                });
            }
            rows.sort_by_key(|r| r.promise.id);
            return Ok(Delta {
                agreement: Some(agreement.clone()),
                rows,
                entry: e,
            });
        }
        let id = id_of(&c.action).ok_or(Error::Invariant)?;
        let mut row = self.obligation(id).ok_or(Error::Unknown)?.clone();
        let pr = row.promise;
        // A closed claim may still have collateral left; detach/inspect remain possible.
        if row.remaining() == 0
            && !matches!(
                c.action,
                Action::Detach { .. }
                    | Action::Inspect { .. }
                    | Action::ReleaseGuarantee { .. }
                    | Action::RevokeEnforcement { .. }
            )
        {
            return Err(Error::Closed);
        }
        let newly_late = row.remaining() > 0 && e.at > row.due && !row.late_recorded;
        if newly_late {
            row.late_recorded = true;
            row.late_count = row.late_count.checked_add(1).ok_or(Error::Overflow)?;
        }
        let expected_observation =
            matches!(c.action, Action::Attach { .. } | Action::Inspect { .. })
                || (matches!(
                    c.action,
                    Action::PayEscrow { .. }
                        | Action::Pay { .. }
                        | Action::Deliver { .. }
                        | Action::PayGuarantee { .. }
                        | Action::Enforce { .. }
                ) && row.security.is_some());
        if e.observed.is_some() != expected_observation {
            return Err(Error::Invariant);
        }
        match c.action {
            Action::Pay { amount, hold, .. } => {
                if !matches!(pr.terms, Terms::Money(_)) {
                    return Err(Error::WrongTerms);
                }
                approve(c, pr.debtor)?;
                take(&row, amount)?;
                if let Some(h) = hold {
                    if row.security.map(|s| s.key) != Some(Security::MoneyHold(h)) {
                        return Err(Error::SecurityMismatch);
                    }
                }
                if let Some(n) = e.observed {
                    observe(&mut row, n, if hold.is_some() { amount } else { 0 })?;
                }
                row.paid += amount;
            }
            Action::PayEscrow { amount, .. } => {
                if !matches!(pr.terms, Terms::Money(_)) {
                    return Err(Error::WrongTerms);
                }
                approve(c, c.actor)?;
                take(&row, amount)?;
                if let Some(n) = e.observed {
                    observe(&mut row, n, 0)?;
                }
                row.paid += amount;
            }
            Action::Deliver { units, hold, .. } => {
                if !matches!(pr.terms, Terms::Goods { .. }) {
                    return Err(Error::WrongTerms);
                }
                approve(c, pr.debtor)?;
                take(&row, units)?;
                if let Some(h) = hold {
                    if row.security.map(|s| s.key) != Some(Security::GoodsHold(h)) {
                        return Err(Error::SecurityMismatch);
                    }
                }
                if let Some(n) = e.observed {
                    observe(&mut row, n, if hold.is_some() { units } else { 0 })?;
                }
                row.paid += units;
            }
            Action::ObserveDeadline { .. } => {
                if !newly_late {
                    return Err(Error::NoChange);
                }
            }
            Action::Reschedule { due, .. } => {
                approve(c, pr.debtor)?;
                approve(c, pr.creditor)?;
                if due < e.at || due == row.due {
                    return Err(Error::Invalid);
                }
                row.due = due;
                row.late_recorded = false;
            }
            Action::Waive { amount, .. } => {
                approve(c, pr.creditor)?;
                take(&row, amount)?;
                row.waived += amount;
            }
            Action::SetUncollectible { value, .. } => {
                approve(c, pr.creditor)?;
                if row.uncollectible == value {
                    return Err(Error::NoChange);
                }
                row.uncollectible = value;
            }
            Action::Attach { key, .. } => {
                self.attach(&mut row, c, key, e.observed.ok_or(Error::Invariant)?)?;
            }
            Action::Inspect { .. } => {
                let n = e.observed.ok_or(Error::Invariant)?;
                if row.security.ok_or(Error::SecurityMismatch)?.observed == n && !newly_late {
                    return Err(Error::NoChange);
                }
                observe(&mut row, n, 0)?;
            }
            Action::Detach { .. } => {
                approve(c, pr.creditor)?;
                if row.security.take().is_none() {
                    return Err(Error::NoChange);
                }
            }
            _ => self.stage_rights(&mut row, &e)?,
        }
        Ok(Delta {
            agreement: None,
            rows: vec![row],
            entry: e,
        })
    }
    fn apply(&mut self, d: Delta) -> u64 {
        self.apply_state(d, true)
    }
    fn apply_state(&mut self, d: Delta, record: bool) -> u64 {
        if let Some(a) = d.agreement {
            self.agreements.insert(a.id, a);
        }
        for row in d.rows {
            let id = row.promise.id;
            if let Some(old) = self.obligations.get(&id) {
                self.due.remove(&(old.due, id));
                if let Some(key) = old.enforcement_key() {
                    self.enforcement.remove(&key);
                }
                if let Some(s) = old.security {
                    self.securities.remove(&s.key);
                }
            }
            if row.remaining() > 0 {
                self.due.insert((row.due, id));
            }
            if let Some(s) = row.security {
                self.securities.insert(s.key, id);
            }
            if let Some(key) = row.enforcement_key() {
                self.enforcement.insert(key);
            }
            self.obligations.insert(id, row);
        }
        self.used.insert(d.entry.command.id);
        self.at = d.entry.at;
        self.revision = d.entry.revision;
        if record {
            self.journal.push(d.entry);
        }
        self.revision
    }
    pub fn audit(&self) -> Result<(), Error> {
        #[cfg(any(windows, target_os = "linux"))]
        if self.compact {
            let mut due = BTreeSet::new();
            let mut securities = BTreeMap::new();
            let mut enforcement = BTreeSet::new();
            for (&id, row) in &self.obligations {
                if !row.valid_rights()
                    || row.promise.id != id
                    || !self.agreements.contains_key(&row.agreement)
                    || row
                        .paid
                        .checked_add(row.waived)
                        .map_or(true, |settled| settled > row.promise.amount)
                {
                    return Err(Error::Invariant);
                }
                if row.remaining() > 0 {
                    due.insert((row.due, id));
                }
                if let Some(key) = row.enforcement_key() {
                    enforcement.insert(key);
                }
                if let Some(pledge) = row.security {
                    if securities.insert(pledge.key, id).is_some() {
                        return Err(Error::Invariant);
                    }
                }
            }
            return if self.revision == self.used.len() as u64
                && due == self.due
                && securities == self.securities
                && enforcement == self.enforcement
            {
                Ok(())
            } else {
                Err(Error::Invariant)
            };
        }
        let mut replay = Self::new(self.world)?;
        for e in &self.journal {
            let d = replay.stage(e.clone()).map_err(|_| Error::Invariant)?;
            replay.apply_state(d, false);
        }
        if replay.agreements != self.agreements
            || replay.obligations != self.obligations
            || replay.securities != self.securities
            || replay.enforcement != self.enforcement
            || replay.due != self.due
            || replay.used != self.used
            || replay.revision != self.revision
            || replay.at != self.at
        {
            return Err(Error::Invariant);
        }
        Ok(())
    }
}
/// Check actual existing security, not merely a caller-supplied value. Missing or
/// changed collateral is zero when inspecting a previously valid pledge.
pub(crate) fn security_amount(
    money: &l::Ledger,
    goods: &m::Store,
    row: &Obligation,
    key: Security,
) -> u64 {
    let pr = row.promise;
    match (key, pr.terms) {
        (Security::MoneyHold(id), Terms::Money(currency)) => money
            .reservation(id)
            .filter(|r| r.conditions.escrow().is_none())
            .and_then(|r| {
                money
                    .account_definition(r.target)
                    .filter(|a| a.owner == pr.debtor && a.currency == currency)
                    .map(|_| r.units)
            })
            .unwrap_or(0),
        (
            Security::GoodsHold(id),
            Terms::Goods {
                resource,
                min_quality,
            },
        ) => goods
            .reservation(id)
            .and_then(|r| {
                goods
                    .lot(r.target)
                    .filter(|l| l.resource == resource && l.quality >= min_quality)
                    .and_then(|l| goods.container_definition(l.container))
                    .filter(|c| c.controller == pr.debtor)
                    .map(|_| r.units)
            })
            .unwrap_or(0),
        (Security::Lien(id), _) => goods
            .asset(id)
            .filter(|a| {
                a.retired.is_none()
                    && a.shares.is_empty()
                    && a.title.owner == pr.debtor
                    && a.title.lien == Some(pr.creditor)
            })
            .map(|_| 1)
            .unwrap_or(0),
        _ => 0,
    }
}
/// Slot zero is the agreement. Promises follow in their declared order.
pub(crate) fn created_promise(action: &Action, slot: u16) -> Option<Promise> {
    let index = usize::from(slot.checked_sub(1)?);
    match action {
        Action::Open { promises, .. } => promises.get(index).copied(),
        Action::OpenLoan { promise, .. } if index == 0 => Some(*promise),
        _ => None,
    }
}

fn money_intent(c: &Command) -> Option<l::Authorized> {
    if let Action::OpenLoan {
        from,
        to,
        principal,
        ..
    } = c.action
    {
        Some(l::Authorized {
            tx: l::Transaction {
                id: c.id,
                reason: l::Reason::Other,
                memo: c.memo.clone(),
                actor: c.actor,
                legs: vec![l::Leg::Transfer {
                    from,
                    to,
                    amount: Money::new(principal),
                }],
            },
            approvers: c.approvers.clone(),
        })
    } else if let Action::Enforce {
        obligation,
        from,
        to,
        amount,
        hold,
    } = c.action
    {
        Some(l::Authorized {
            tx: l::Transaction {
                id: c.id,
                reason: l::Reason::Other,
                memo: c.memo.clone(),
                actor: c.actor,
                legs: vec![l::Leg::Enforced {
                    obligation,
                    from,
                    to,
                    amount: Money::new(amount),
                    hold,
                }],
            },
            approvers: c.approvers.clone(),
        })
    } else if let Action::PayGuarantee {
        from, to, amount, ..
    } = c.action
    {
        Some(l::Authorized {
            tx: l::Transaction {
                id: c.id,
                reason: l::Reason::Other,
                memo: c.memo.clone(),
                actor: c.actor,
                legs: vec![l::Leg::Transfer {
                    from,
                    to,
                    amount: Money::new(amount),
                }],
            },
            approvers: c.approvers.clone(),
        })
    } else if let Action::PayEscrow {
        obligation,
        from,
        to,
        amount,
        hold,
    } = c.action
    {
        Some(l::Authorized {
            tx: l::Transaction {
                id: c.id,
                reason: l::Reason::Other,
                memo: c.memo.clone(),
                actor: c.actor,
                legs: vec![l::Leg::EscrowPay {
                    id: hold,
                    from,
                    to,
                    amount: Money::new(amount),
                    obligation,
                }],
            },
            approvers: c.approvers.clone(),
        })
    } else if let Action::Pay {
        from,
        to,
        amount,
        hold,
        ..
    } = c.action
    {
        let mut legs = vec![];
        if let Some(id) = hold {
            legs.push(l::Leg::Claim {
                id,
                amount: Money::new(amount),
            });
        }
        legs.push(l::Leg::Transfer {
            from,
            to,
            amount: Money::new(amount),
        });
        Some(l::Authorized {
            tx: l::Transaction {
                id: c.id,
                reason: l::Reason::Other,
                memo: c.memo.clone(),
                actor: c.actor,
                legs,
            },
            approvers: c.approvers.clone(),
        })
    } else {
        None
    }
}
fn goods_intent(c: &Command) -> Option<m::Transaction> {
    if let Action::Deliver {
        from,
        to,
        new_lot,
        units,
        hold,
        ..
    } = c.action
    {
        let mut operations = vec![];
        if let Some(id) = hold {
            operations.push(m::Operation::Claim { id, units });
        }
        operations.push(m::Operation::Move {
            from,
            to,
            new_lot,
            units,
        });
        Some(m::Transaction {
            id: c.id,
            actor: c.actor,
            memo: c.memo.clone(),
            operations,
            approvers: c.approvers.clone(),
        })
    } else {
        None
    }
}
/// Compatibility entry point for callers that supply the three bases separately.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    book: &Book,
    money: &l::Ledger,
    goods: &m::Store,
    basis: Basis,
    money_basis: l::Basis,
    goods_basis: m::Basis,
    at: Instant,
    c: Command,
) -> Result<Prepared, Error> {
    prepare_with_bases(
        book,
        money,
        goods,
        PrepareBases {
            book: basis,
            money: money_basis,
            goods: goods_basis,
        },
        at,
        c,
    )
}

pub fn prepare_with_bases(
    book: &Book,
    money: &l::Ledger,
    goods: &m::Store,
    bases: PrepareBases,
    at: Instant,
    c: Command,
) -> Result<Prepared, Error> {
    let PrepareBases {
        book: basis,
        money: money_basis,
        goods: goods_basis,
    } = bases;
    if book.world() != money.world() || book.world() != goods.world() {
        return Err(Error::WorldMismatch);
    }
    book.check(basis)?;
    money.check_basis(money_basis)?;
    goods.check_basis(goods_basis)?;
    if at < book.at() || at < money.at() || at < goods.at() {
        return Err(Error::Past);
    }
    if book.used.contains(&c.id) {
        return Err(Error::Duplicate);
    }
    let mut observed = None;
    let mut evidence = None;
    let mut settlement = Settlement::None;
    if let Action::Open { promises, .. } = &c.action {
        for pr in promises {
            if !(match pr.terms {
                Terms::Money(currency) => money.currency_exists(currency),
                Terms::Goods { resource, .. } => goods.resource_exists(resource),
            }) {
                return Err(Error::WrongTerms);
            }
        }
    } else if let Action::OpenLoan {
        agreement,
        promise,
        from,
        to,
        ..
    } = &c.action
    {
        if book.agreement(agreement.id).is_some() || book.obligation(promise.id).is_some() {
            return Err(Error::Duplicate);
        }
        let a = money
            .account_definition(*from)
            .ok_or(Error::PartyMismatch)?;
        let b = money.account_definition(*to).ok_or(Error::PartyMismatch)?;
        if a.owner != promise.creditor || b.owner != promise.debtor {
            return Err(Error::PartyMismatch);
        }
        if promise.terms != Terms::Money(a.currency) || a.currency != b.currency {
            return Err(Error::WrongTerms);
        }
        let mut p = money.prepare_contract_money(
            money_basis,
            at,
            &money_intent(&c).ok_or(Error::Invariant)?,
        )?;
        p.mark_contract();
        evidence = Some(Evidence::Money(p.journal().revision));
        settlement = Settlement::Money(p);
    } else {
        let row = book
            .obligation(id_of(&c.action).ok_or(Error::Invariant)?)
            .ok_or(Error::Unknown)?;
        let pr = row.promise;
        match c.action {
            Action::Pay { from, to, .. }
            | Action::PayEscrow { from, to, .. }
            | Action::PayGuarantee { from, to, .. }
            | Action::Enforce { from, to, .. } => {
                let a = money.account_definition(from).ok_or(Error::PartyMismatch)?;
                let b = money.account_definition(to).ok_or(Error::PartyMismatch)?;
                let payer = if matches!(c.action, Action::PayGuarantee { .. }) {
                    row.guarantee.ok_or(Error::Unauthorized)?.guarantor
                } else {
                    pr.debtor
                };
                if a.owner != payer || b.owner != pr.creditor {
                    return Err(Error::PartyMismatch);
                }
                if pr.terms != Terms::Money(a.currency) || a.currency != b.currency {
                    return Err(Error::WrongTerms);
                }
                let mut p = money.prepare_contract_money(
                    money_basis,
                    at,
                    &money_intent(&c).ok_or(Error::Invariant)?,
                )?;
                p.mark_contract();
                evidence = Some(Evidence::Money(p.journal().revision));
                settlement = Settlement::Money(p);
                observed = row
                    .security
                    .map(|s| security_amount(money, goods, row, s.key));
            }
            Action::Deliver { from, to, .. } => {
                let l = goods.lot(from).ok_or(Error::WrongTerms)?;
                let a = goods
                    .container_definition(l.container)
                    .ok_or(Error::PartyMismatch)?;
                let b = goods.container_definition(to).ok_or(Error::PartyMismatch)?;
                if a.controller != pr.debtor || b.controller != pr.creditor {
                    return Err(Error::PartyMismatch);
                }
                if !matches!(pr.terms,Terms::Goods{resource,min_quality} if resource==l.resource&&l.quality>=min_quality)
                {
                    return Err(Error::WrongTerms);
                }
                let mut p = goods.prepare(
                    goods_basis,
                    at,
                    &[goods_intent(&c).ok_or(Error::Invariant)?],
                )?;
                p.mark_contract();
                evidence = Some(Evidence::Goods(p.journal().revision));
                settlement = Settlement::Goods(p);
                observed = row
                    .security
                    .map(|s| security_amount(money, goods, row, s.key));
            }
            Action::ReplaceParty { .. } | Action::InheritParty { .. } => {
                if money.reservations().any(|r| {
                    r.conditions
                        .escrow()
                        .is_some_and(|terms| terms.obligation == pr.id)
                }) {
                    return Err(Error::EncumberedParty);
                }
            }
            Action::Attach { key, .. } => observed = Some(security_amount(money, goods, row, key)),
            Action::Inspect { .. } => {
                observed = Some(security_amount(
                    money,
                    goods,
                    row,
                    row.security.ok_or(Error::SecurityMismatch)?.key,
                ))
            }
            _ => {}
        }
    }
    let entry = Entry {
        revision: book.revision.checked_add(1).ok_or(Error::Overflow)?,
        at,
        command: c,
        evidence,
        observed,
        money_basis_revision: money_basis.revision(),
        goods_basis_revision: goods_basis.revision(),
    };
    let delta = book.stage(entry)?;
    Ok(Prepared {
        bases,
        delta,
        settlement,
    })
}
pub fn commit(
    book: &mut Book,
    money: &mut l::Ledger,
    goods: &mut m::Store,
    p: Prepared,
) -> Result<u64, Error> {
    validate_prepared(book, money, goods, &p)?;
    Ok(apply_prepared(book, money, goods, p))
}
pub(crate) fn validate_prepared(
    book: &Book,
    money: &l::Ledger,
    goods: &m::Store,
    p: &Prepared,
) -> Result<(), Error> {
    if book.world() != money.world() || book.world() != goods.world() {
        return Err(Error::WorldMismatch);
    }
    book.check(p.bases.book)?;
    money.check_basis(p.bases.money)?;
    goods.check_basis(p.bases.goods)?;
    match &p.settlement {
        Settlement::None => {}
        Settlement::Money(q) => money.validate_prepared(q)?,
        Settlement::Goods(q) => goods.validate_prepared(q)?,
    }
    Ok(())
}
pub(crate) fn apply_prepared(
    book: &mut Book,
    money: &mut l::Ledger,
    goods: &mut m::Store,
    p: Prepared,
) -> u64 {
    match p.settlement {
        Settlement::None => {}
        Settlement::Money(q) => {
            money.apply_prepared(q);
        }
        Settlement::Goods(q) => {
            goods.apply_prepared(q);
        }
    }
    book.apply(p.delta)
}
/// Bijection of marked domain batches and fulfillment records; exact original intent,
/// timestamp and revision. Security reads are journaled observations, not retrospective
/// proof of every external mutation (full historical cross-replay is R00+.7).
pub fn audit_links(book: &Book, money: &l::Ledger, goods: &m::Store) -> Result<(), Error> {
    if book.world() != money.world() || book.world() != goods.world() {
        return Err(Error::WorldMismatch);
    }
    let mut mb = money.journal().iter().filter(|b| b.contract);
    let mut gb = goods.journal().iter().filter(|b| b.contract);
    for e in book.journal() {
        match e.evidence {
            Some(Evidence::Money(rev)) => {
                let b = mb.next().ok_or(Error::Invariant)?;
                if b.joint
                    || b.revision != rev
                    || b.at != e.at
                    || b.entries.len() != 1
                    || Some(&b.entries[0].authorization) != money_intent(&e.command).as_ref()
                {
                    return Err(Error::Invariant);
                }
            }
            Some(Evidence::Goods(rev)) => {
                let b = gb.next().ok_or(Error::Invariant)?;
                if b.joint
                    || b.revision != rev
                    || b.at != e.at
                    || b.transactions.len() != 1
                    || Some(&b.transactions[0]) != goods_intent(&e.command).as_ref()
                {
                    return Err(Error::Invariant);
                }
            }
            None => {}
        }
    }
    if mb.next().is_some() || gb.next().is_some() {
        return Err(Error::Invariant);
    }
    Ok(())
}

impl Book {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn hot(&self) -> crate::checkpoint::hot::Book {
        crate::checkpoint::hot::Book {
            revision: self.revision,
            at: self.at,
            agreements: self.agreements.values().cloned().collect(),
            obligations: self.obligations.values().cloned().collect(),
            used: self.used.clone(),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn from_hot(
        key: WorldKey,
        state: crate::checkpoint::hot::Book,
    ) -> Result<Self, Error> {
        let mut out = Self::new(key)?;
        if state.revision != state.used.len() as u64
            || state.used.iter().any(|id| id.source == 0 || id.serial == 0)
        {
            return Err(Error::Invariant);
        }
        for a in state.agreements {
            if a.id.0 == 0
                || a.a == a.b
                || a.label.trim().is_empty()
                || a.label.len() > 128
                || out.agreements.insert(a.id, a).is_some()
            {
                return Err(Error::Invariant);
            }
        }
        for row in state.obligations {
            let a = out.agreement(row.agreement).ok_or(Error::Invariant)?;
            let p = row.promise;
            let (original_debtor, original_creditor) =
                row.original_parties.unwrap_or((p.debtor, p.creditor));
            if p.id.0 == 0
                || p.amount == 0
                || !valid_terms(p.terms)
                || !row.valid_rights()
                || !((original_debtor == a.a && original_creditor == a.b)
                    || (original_debtor == a.b && original_creditor == a.a))
                || row.created > state.at
                || p.due < row.created
                || row.due < row.created
                || row
                    .paid
                    .checked_add(row.waived)
                    .map_or(true, |settled| settled > p.amount)
                || (row.late_recorded && row.late_count == 0)
            {
                return Err(Error::Invariant);
            }
            if row.remaining() > 0 {
                out.due.insert((row.due, p.id));
            }
            if let Some(pledge) = row.security {
                if out.securities.insert(pledge.key, p.id).is_some() {
                    return Err(Error::Invariant);
                }
            }
            if let Some(key) = row.enforcement_key() {
                out.enforcement.insert(key);
            }
            if out.obligations.insert(p.id, row).is_some() {
                return Err(Error::Invariant);
            }
        }
        out.revision = state.revision;
        out.at = state.at;
        out.used = state.used;
        out.compact = true;
        Ok(out)
    }
    pub(crate) fn restore(key: WorldKey, journal: Vec<Entry>) -> Result<Self, Error> {
        let mut book = Self::new(key)?;
        for e in journal {
            let d = book.stage(e)?;
            book.apply(d);
        }
        book.audit()?;
        Ok(book)
    }
}

mod rights;
