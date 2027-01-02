//! Monetary ledger, scoped to one world. Integer minor units, balanced postings,
//! explicit issue/destruction, and owner-only prepare/commit. No debt or World/Agenda
//! cross-transaction yet (paired exchange is separate). Authorization evidence comes from trusted domain systems.
use crate::entity::{EntityId, WorldKey};
use crate::holds::{self, Book, Conditions, Escrow, Expiry, HoldError, Reservation, ReservationId};
use crate::time::Instant;
use crate::units::Money;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct CurrencyId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct AccountId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct TxId {
    pub source: u64,
    pub serial: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Currency {
    pub id: CurrencyId,
    pub code: String,
    pub decimals: u8,
    pub issuer: EntityId,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Account {
    pub id: AccountId,
    pub currency: CurrencyId,
    pub owner: EntityId,
    pub controller: EntityId,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    Trade,
    Wage,
    Tax,
    Gift,
    Exchange,
    Issue,
    Destroy,
    Other,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountChange {
    Open(Account),
    Controller {
        account: AccountId,
        next: EntityId,
    },
    Close(AccountId),
    Nominate {
        account: AccountId,
        successor: Option<EntityId>,
    },
    Succeed {
        account: AccountId,
        former: EntityId,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Leg {
    Enforced {
        obligation: crate::contracts::ObligationId,
        from: AccountId,
        to: AccountId,
        amount: Money,
        hold: Option<ReservationId>,
    },
    HoldUntil {
        account: AccountId,
        id: ReservationId,
        amount: Money,
        expiry: Expiry,
    },
    FundEscrow {
        account: AccountId,
        id: ReservationId,
        amount: Money,
        expiry: Expiry,
        terms: Escrow,
    },
    EscrowPay {
        id: ReservationId,
        from: AccountId,
        to: AccountId,
        amount: Money,
        obligation: crate::contracts::ObligationId,
    },
    Expire {
        id: ReservationId,
    },
    Currency(Box<Currency>),
    Account(AccountChange),
    Transfer {
        from: AccountId,
        to: AccountId,
        amount: Money,
    },
    Issue {
        to: AccountId,
        amount: Money,
    },
    Destroy {
        from: AccountId,
        amount: Money,
    },
    Hold {
        account: AccountId,
        id: ReservationId,
        amount: Money,
    },
    Release {
        id: ReservationId,
        amount: Money,
    },
    Claim {
        id: ReservationId,
        amount: Money,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transaction {
    pub id: TxId,
    pub reason: Reason,
    pub memo: String,
    pub actor: EntityId,
    pub legs: Vec<Leg>,
}
/// These are decisions of a trusted authority/orchestrator, not authenticated signatures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Authorized {
    pub tx: Transaction,
    pub approvers: BTreeSet<EntityId>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Endpoint {
    Account(AccountId),
    Circulation(CurrencyId),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Debit,
    Credit,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Posting {
    pub currency: CurrencyId,
    pub endpoint: Endpoint,
    pub side: Side,
    pub amount: Money,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalTransaction {
    pub authorization: Authorized,
    pub postings: Vec<Posting>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalBatch {
    pub revision: u64,
    pub at: Instant,
    pub joint: bool,
    pub contract: bool,
    pub entries: Vec<JournalTransaction>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LedgerError {
    InvalidId,
    AccountInUse,
    InvalidCurrency,
    DuplicateCurrency,
    DuplicateAccount,
    UnknownCurrency,
    UnknownAccount,
    InvalidTransaction,
    DuplicateTransaction,
    EmptyBatch,
    ZeroAmount,
    SelfTransfer,
    CurrencyMismatch,
    UnauthorizedDebit,
    UnauthorizedIssue,
    InsufficientFunds,
    Overflow,
    Past,
    ForeignBasis,
    StaleBasis,
    Invariant,
    Reservation(HoldError),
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
pub struct LedgerView {
    basis: Basis,
    world: WorldKey,
    at: Instant,
    accounts: BTreeMap<AccountId, (Account, Money)>,
    currencies: BTreeMap<CurrencyId, (Currency, u128)>,
    pub reservations: Vec<Reservation<AccountId>>,
}
impl LedgerView {
    pub fn basis(&self) -> Basis {
        self.basis
    }
    pub fn world(&self) -> WorldKey {
        self.world
    }
    pub fn at(&self) -> Instant {
        self.at
    }
    pub fn account(&self, id: AccountId) -> Option<&(Account, Money)> {
        self.accounts.get(&id)
    }
    pub fn currency(&self, id: CurrencyId) -> Option<&(Currency, u128)> {
        self.currencies.get(&id)
    }
}
#[derive(Clone, Copy, Default)]
struct Flow {
    increase: u128,
    decrease: u128,
}
impl Flow {
    fn add(&mut self, side: Side, n: u64) -> Result<(), LedgerError> {
        let target = match side {
            Side::Debit => &mut self.increase,
            Side::Credit => &mut self.decrease,
        };
        *target = target.checked_add(n as u128).ok_or(LedgerError::Overflow)?;
        Ok(())
    }
    fn finish(self, opening: u128) -> Result<u128, LedgerError> {
        // Gross outgoing amount must be funded before the batch. No circular self-financing.
        opening
            .checked_sub(self.decrease)
            .ok_or(LedgerError::InsufficientFunds)?
            .checked_add(self.increase)
            .ok_or(LedgerError::Overflow)
    }
}
/// Private, single-use staging product; cannot be forged via the public Rust API.
#[derive(Debug)]
pub struct Prepared {
    basis: Basis,
    batch: JournalBatch,
    balances: BTreeMap<AccountId, Money>,
    account_change: Option<AccountChange>,
    new_currency: Option<Box<Currency>>,
    supplies: BTreeMap<CurrencyId, u128>,
    holds: holds::Delta<AccountId>,
}
impl Prepared {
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
#[derive(Debug)]
pub struct Ledger {
    world: WorldKey,
    instance: u64,
    revision: u64,
    at: Instant,
    accounts: BTreeMap<AccountId, (Account, Money)>,
    currencies: BTreeMap<CurrencyId, (Currency, u128)>,
    codes: BTreeSet<String>,
    opening_accounts: BTreeMap<AccountId, Account>,
    runtime_currencies: BTreeSet<CurrencyId>,
    successors: BTreeMap<AccountId, EntityId>,
    closed_accounts: BTreeSet<AccountId>,
    used: BTreeSet<TxId>,
    journal: Vec<JournalBatch>,
    holds: Book<AccountId>,
    #[cfg(any(windows, target_os = "linux"))]
    compact: bool,
}
impl Ledger {
    pub fn new(world: WorldKey) -> Result<Self, LedgerError> {
        let instance =
            crate::runtime_id::next(&NEXT_INSTANCE).map_err(|_| LedgerError::Overflow)?;
        Ok(Self {
            world,
            instance,
            revision: 0,
            at: Instant::new(0),
            accounts: BTreeMap::new(),
            currencies: BTreeMap::new(),
            codes: BTreeSet::new(),
            opening_accounts: BTreeMap::new(),
            runtime_currencies: BTreeSet::new(),
            successors: BTreeMap::new(),
            closed_accounts: BTreeSet::new(),
            used: BTreeSet::new(),
            journal: vec![],
            holds: Book::default(),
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
    pub fn snapshot(&self) -> LedgerView {
        LedgerView {
            basis: self.basis(),
            world: self.world,
            at: self.at,
            accounts: self.accounts.clone(),
            currencies: self.currencies.clone(),
            reservations: self.holds.reservations(),
        }
    }
    pub fn world(&self) -> WorldKey {
        self.world
    }
    pub fn reservation(&self, id: ReservationId) -> Option<Reservation<AccountId>> {
        self.holds.get(id)
    }
    pub fn reservations(&self) -> impl Iterator<Item = &Reservation<AccountId>> {
        self.holds.iter()
    }
    pub(crate) fn used_reservation(&self, id: ReservationId) -> bool {
        self.holds.used(id)
    }
    pub fn available(&self, id: AccountId) -> Option<Money> {
        self.balance(id)
            .map(|b| Money::new(b.raw() - self.holds.total(id)))
    }
    pub fn account_definitions(&self) -> impl Iterator<Item = &Account> {
        self.accounts.values().map(|(a, _)| a)
    }
    pub fn currency_definitions(&self) -> impl Iterator<Item = &Currency> {
        self.currencies.values().map(|(c, _)| c)
    }
    pub fn account_definition(&self, id: AccountId) -> Option<Account> {
        self.accounts.get(&id).map(|(a, _)| *a)
    }
    pub fn successor(&self, id: AccountId) -> Option<EntityId> {
        self.successors.get(&id).copied()
    }
    pub fn balance(&self, id: AccountId) -> Option<Money> {
        self.accounts.get(&id).map(|(_, b)| *b)
    }
    pub fn currency_exists(&self, id: CurrencyId) -> bool {
        self.currencies.contains_key(&id)
    }
    pub fn supply(&self, id: CurrencyId) -> Option<u128> {
        self.currencies.get(&id).map(|(_, s)| *s)
    }
    pub fn journal(&self) -> &[JournalBatch] {
        &self.journal
    }
    pub fn has_transaction(&self, id: TxId) -> bool {
        self.used.contains(&id)
    }
    fn next_revision(&self) -> Result<u64, LedgerError> {
        self.revision.checked_add(1).ok_or(LedgerError::Overflow)
    }
    pub(crate) fn check_basis(&self, basis: Basis) -> Result<(), LedgerError> {
        if basis.instance != self.instance {
            return Err(LedgerError::ForeignBasis);
        }
        if basis.revision != self.revision {
            return Err(LedgerError::StaleBasis);
        }
        Ok(())
    }
    fn valid_code(code: &str) -> bool {
        !code.is_empty()
            && code.len() <= 32
            && code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    }
    fn validate_currency(&self, c: &Currency) -> Result<(), LedgerError> {
        if c.id.0 == 0 {
            return Err(LedgerError::InvalidId);
        }
        if !Self::valid_code(&c.code) || c.decimals > 9 {
            return Err(LedgerError::InvalidCurrency);
        }
        if self.currencies.contains_key(&c.id) || self.codes.contains(&c.code) {
            return Err(LedgerError::DuplicateCurrency);
        }
        Ok(())
    }
    pub fn register_currency(&mut self, c: Currency) -> Result<(), LedgerError> {
        self.validate_currency(&c)?;
        let rev = self.next_revision()?;
        self.codes.insert(c.code.clone());
        self.currencies.insert(c.id, (c, 0));
        self.revision = rev;
        Ok(())
    }
    pub fn open_account(&mut self, a: Account) -> Result<(), LedgerError> {
        if a.id.0 == 0 {
            return Err(LedgerError::InvalidId);
        }
        if !self.currencies.contains_key(&a.currency) {
            return Err(LedgerError::UnknownCurrency);
        }
        if self.accounts.contains_key(&a.id) || self.closed_accounts.contains(&a.id) {
            return Err(LedgerError::DuplicateAccount);
        }
        let rev = self.next_revision()?;
        self.opening_accounts.insert(a.id, a);
        self.accounts.insert(a.id, (a, Money::new(0)));
        self.revision = rev;
        Ok(())
    }
    fn account(&self, id: AccountId) -> Result<Account, LedgerError> {
        self.accounts
            .get(&id)
            .map(|(a, _)| *a)
            .ok_or(LedgerError::UnknownAccount)
    }
    fn postings(&self, a: &Authorized, at: Instant) -> Result<Vec<Posting>, LedgerError> {
        let tx = &a.tx;
        if tx.id.source == 0 || tx.id.serial == 0 {
            return Err(LedgerError::InvalidId);
        }
        if tx.memo.trim().is_empty() || tx.memo.len() > 256 || tx.legs.is_empty() {
            return Err(LedgerError::InvalidTransaction);
        }
        let mut out = Vec::new();
        let approved = |id| a.approvers.contains(&id);
        for leg in &tx.legs {
            let (currency, debit, credit, amount) = match *leg {
                Leg::Enforced {
                    from,
                    to,
                    amount,
                    obligation,
                    ..
                } => {
                    if from == to || obligation.0 == 0 || !approved(tx.actor) {
                        return Err(LedgerError::UnauthorizedDebit);
                    }
                    let source = self.account(from)?;
                    let destination = self.account(to)?;
                    if source.currency != destination.currency {
                        return Err(LedgerError::CurrencyMismatch);
                    }
                    (
                        source.currency,
                        Endpoint::Account(to),
                        Endpoint::Account(from),
                        amount,
                    )
                }
                Leg::EscrowPay {
                    id,
                    from,
                    to,
                    amount,
                    obligation,
                } => {
                    let r = self
                        .holds
                        .available_hold(id, at)
                        .map_err(LedgerError::Reservation)?;
                    let terms = r
                        .conditions
                        .escrow()
                        .ok_or(LedgerError::Reservation(HoldError::Restricted))?;
                    if r.target != from
                        || terms.beneficiary != to
                        || terms.obligation != obligation
                        || !(tx.actor == terms.agent || Some(tx.actor) == terms.successor)
                        || !approved(tx.actor)
                    {
                        return Err(LedgerError::UnauthorizedDebit);
                    }
                    let source = self.account(from)?;
                    let destination = self.account(to)?;
                    if source.currency != destination.currency {
                        return Err(LedgerError::CurrencyMismatch);
                    }
                    (
                        source.currency,
                        Endpoint::Account(to),
                        Endpoint::Account(from),
                        amount,
                    )
                }
                Leg::Transfer { from, to, amount } => {
                    if from == to {
                        return Err(LedgerError::SelfTransfer);
                    }
                    let x = self.account(from)?;
                    let y = self.account(to)?;
                    if x.currency != y.currency {
                        return Err(LedgerError::CurrencyMismatch);
                    }
                    if !approved(x.controller) {
                        return Err(LedgerError::UnauthorizedDebit);
                    }
                    (
                        x.currency,
                        Endpoint::Account(to),
                        Endpoint::Account(from),
                        amount,
                    )
                }
                Leg::Issue { to, amount } => {
                    let x = self.account(to)?;
                    let issuer = self
                        .currencies
                        .get(&x.currency)
                        .ok_or(LedgerError::UnknownCurrency)?
                        .0
                        .issuer;
                    if !approved(issuer) {
                        return Err(LedgerError::UnauthorizedIssue);
                    }
                    (
                        x.currency,
                        Endpoint::Account(to),
                        Endpoint::Circulation(x.currency),
                        amount,
                    )
                }
                Leg::Destroy { from, amount } => {
                    let x = self.account(from)?;
                    if !approved(x.controller) {
                        return Err(LedgerError::UnauthorizedDebit);
                    }
                    // Physical destruction is recorded against a controller-authorized account.
                    (
                        x.currency,
                        Endpoint::Circulation(x.currency),
                        Endpoint::Account(from),
                        amount,
                    )
                }
                Leg::HoldUntil { .. }
                | Leg::FundEscrow { .. }
                | Leg::Expire { .. }
                | Leg::Hold { .. }
                | Leg::Release { .. }
                | Leg::Claim { .. }
                | Leg::Account(_)
                | Leg::Currency(_) => continue,
            };
            if amount.raw() == 0 {
                return Err(LedgerError::ZeroAmount);
            }
            out.push(Posting {
                currency,
                endpoint: debit,
                side: Side::Debit,
                amount,
            });
            out.push(Posting {
                currency,
                endpoint: credit,
                side: Side::Credit,
                amount,
            });
        }
        Ok(out)
    }
    fn validate_escrow_funding(
        &self,
        auth: &Authorized,
        account: AccountId,
        terms: Escrow,
    ) -> Result<(), LedgerError> {
        let source = self.account(account)?;
        let dest = self.account(terms.beneficiary)?;
        if source.currency != dest.currency {
            return Err(LedgerError::CurrencyMismatch);
        }
        if account == dest.id
            || source.owner == dest.owner
            || terms.obligation.0 == 0
            || terms.agent == source.owner
            || terms.agent == dest.owner
            || terms
                .successor
                .is_some_and(|e| e == source.owner || e == dest.owner || e == terms.agent)
        {
            return Err(LedgerError::InvalidTransaction);
        }
        let required = [source.owner, source.controller, dest.owner, terms.agent];
        if required
            .into_iter()
            .chain(terms.successor)
            .any(|e| !auth.approvers.contains(&e))
        {
            return Err(LedgerError::UnauthorizedDebit);
        }
        Ok(())
    }

    fn validate_account_change(
        &self,
        auth: &Authorized,
        change: AccountChange,
    ) -> Result<(), LedgerError> {
        let approved = |actor| auth.approvers.contains(&actor);
        match change {
            AccountChange::Open(a) => {
                if a.id.0 == 0 {
                    return Err(LedgerError::InvalidId);
                }
                if !self.currency_exists(a.currency) {
                    return Err(LedgerError::UnknownCurrency);
                }
                if self.accounts.contains_key(&a.id) || self.closed_accounts.contains(&a.id) {
                    return Err(LedgerError::DuplicateAccount);
                }
                if !approved(a.owner) || !approved(a.controller) {
                    return Err(LedgerError::UnauthorizedDebit);
                }
            }
            AccountChange::Controller { account, next } => {
                let a = self.account(account)?;
                if a.controller == next {
                    return Err(LedgerError::InvalidTransaction);
                }
                if !approved(a.owner) || !approved(a.controller) || !approved(next) {
                    return Err(LedgerError::UnauthorizedDebit);
                }
            }
            AccountChange::Nominate { account, successor } => {
                let a = self.account(account)?;
                if !approved(a.owner)
                    || !approved(a.controller)
                    || successor.is_some_and(|next| next == a.controller || !approved(next))
                {
                    return Err(LedgerError::UnauthorizedDebit);
                }
                if self.successor(account) == successor {
                    return Err(LedgerError::InvalidTransaction);
                }
            }
            AccountChange::Succeed {
                account: id,
                former,
            } => {
                if self.account(id)?.controller != former {
                    return Err(LedgerError::UnauthorizedDebit);
                }
                let next = self.successor(id).ok_or(LedgerError::UnauthorizedDebit)?;
                if !approved(next) {
                    return Err(LedgerError::UnauthorizedDebit);
                }
            }
            AccountChange::Close(id) => {
                let a = self.account(id)?;
                if !approved(a.owner) || !approved(a.controller) {
                    return Err(LedgerError::UnauthorizedDebit);
                }
                if self.balance(id) != Some(Money::new(0))
                    || self.holds.total(id) != 0
                    || self
                        .holds
                        .iter()
                        .any(|r| r.conditions.escrow().is_some_and(|c| c.beneficiary == id))
                {
                    return Err(LedgerError::AccountInUse);
                }
            }
        }
        Ok(())
    }

    /// Sparse staging only touches participating accounts/currencies. Batch order canonical,
    /// all debits funded at opening. Business conflict resolution belongs upstream.
    pub fn prepare(
        &self,
        basis: Basis,
        at: Instant,
        transactions: &[Authorized],
    ) -> Result<Prepared, LedgerError> {
        self.prepare_refs(basis, at, transactions)
    }

    pub(crate) fn prepare_refs<'a>(
        &self,
        basis: Basis,
        at: Instant,
        transactions: impl IntoIterator<Item = &'a Authorized>,
    ) -> Result<Prepared, LedgerError> {
        self.prepare_inner(basis, at, transactions, false)
    }

    pub(crate) fn prepare_contract_money(
        &self,
        basis: Basis,
        at: Instant,
        tx: &Authorized,
    ) -> Result<Prepared, LedgerError> {
        self.prepare_inner(basis, at, [tx], true)
    }

    fn prepare_inner<'a>(
        &self,
        basis: Basis,
        at: Instant,
        transactions: impl IntoIterator<Item = &'a Authorized>,
        contract: bool,
    ) -> Result<Prepared, LedgerError> {
        self.check_basis(basis)?;
        if at < self.at {
            return Err(LedgerError::Past);
        }
        let mut sorted: Vec<_> = transactions.into_iter().collect();
        if sorted.is_empty() {
            return Err(LedgerError::EmptyBatch);
        }
        sorted.sort_by_key(|a| a.tx.id);
        let mut account_change = None;
        let mut new_currency = None;
        for auth in &sorted {
            if auth.tx.legs.iter().any(Leg::administrative) {
                if sorted.len() != 1 || auth.tx.legs.len() != 1 {
                    return Err(LedgerError::InvalidTransaction);
                }
                match &auth.tx.legs[0] {
                    Leg::Account(change) => {
                        self.validate_account_change(auth, *change)?;
                        account_change = Some(*change);
                    }
                    Leg::Currency(c) => {
                        self.validate_currency(c)?;
                        if !auth.approvers.contains(&c.issuer) {
                            return Err(LedgerError::UnauthorizedIssue);
                        }
                        new_currency = Some(c.clone());
                    }
                    _ => unreachable!("administrative leg"),
                }
            }
        }
        let mut seen = BTreeSet::new();
        let mut entries = Vec::new();
        let mut accounts: BTreeMap<AccountId, Flow> = BTreeMap::new();
        let mut supplies: BTreeMap<CurrencyId, Flow> = BTreeMap::new();
        let mut hs = holds::Stage::default();
        for a in sorted {
            if self.used.contains(&a.tx.id) || !seen.insert(a.tx.id) {
                return Err(LedgerError::DuplicateTransaction);
            }
            if a.tx.legs.len() != 1 && a.tx.legs.iter().any(Leg::s6) {
                return Err(LedgerError::InvalidTransaction);
            }
            if a.tx
                .legs
                .iter()
                .any(|leg| matches!(leg, Leg::Enforced { .. }))
                && (!contract || a.tx.legs.len() != 1)
            {
                return Err(LedgerError::UnauthorizedDebit);
            }
            let postings = self.postings(a, at)?;
            let mut claims = BTreeMap::new();
            let mut debits = BTreeMap::new();
            for leg in &a.tx.legs {
                match *leg {
                    Leg::HoldUntil {
                        account,
                        id,
                        amount,
                        expiry,
                    } => {
                        if !a.approvers.contains(&self.account(account)?.controller) {
                            return Err(LedgerError::UnauthorizedDebit);
                        }
                        self.holds
                            .hold(
                                &mut hs,
                                id,
                                account,
                                amount.raw(),
                                at,
                                Conditions::Timed(expiry),
                            )
                            .map_err(LedgerError::Reservation)?;
                    }
                    Leg::FundEscrow {
                        account,
                        id,
                        amount,
                        expiry,
                        terms,
                    } => {
                        self.validate_escrow_funding(a, account, terms)?;
                        self.holds
                            .hold(
                                &mut hs,
                                id,
                                account,
                                amount.raw(),
                                at,
                                Conditions::Escrow(expiry, terms),
                            )
                            .map_err(LedgerError::Reservation)?;
                    }
                    Leg::Enforced {
                        from,
                        amount,
                        hold: Some(id),
                        ..
                    } => {
                        let target = self
                            .holds
                            .reduce(&mut hs, id, amount.raw(), true, at)
                            .map_err(LedgerError::Reservation)?;
                        if target != from {
                            return Err(LedgerError::Reservation(HoldError::UnmatchedClaim));
                        }
                        holds::add(&mut claims, from, amount.raw() as u128)
                            .map_err(LedgerError::Reservation)?;
                    }
                    Leg::EscrowPay { id, amount, .. } => {
                        let target = self
                            .holds
                            .capture(&mut hs, id, amount.raw(), at)
                            .map_err(LedgerError::Reservation)?;
                        holds::add(&mut claims, target, amount.raw() as u128)
                            .map_err(LedgerError::Reservation)?;
                    }
                    Leg::Expire { id } => {
                        if !a.approvers.is_empty() {
                            return Err(LedgerError::InvalidTransaction);
                        }
                        self.holds
                            .expire(&mut hs, id, at)
                            .map_err(LedgerError::Reservation)?;
                    }
                    Leg::Hold {
                        account,
                        id,
                        amount,
                    } => {
                        if !a.approvers.contains(&self.account(account)?.controller) {
                            return Err(LedgerError::UnauthorizedDebit);
                        }
                        self.holds
                            .hold(&mut hs, id, account, amount.raw(), at, Conditions::Untimed)
                            .map_err(LedgerError::Reservation)?;
                    }
                    Leg::Release { id, amount } | Leg::Claim { id, amount } => {
                        let r = self
                            .holds
                            .get(id)
                            .ok_or(LedgerError::Reservation(HoldError::Unknown))?;
                        if !a.approvers.contains(&self.account(r.target)?.controller) {
                            return Err(LedgerError::UnauthorizedDebit);
                        }
                        let claim = matches!(leg, Leg::Claim { .. });
                        self.holds
                            .reduce(&mut hs, id, amount.raw(), claim, at)
                            .map_err(LedgerError::Reservation)?;
                        if claim {
                            holds::add(&mut claims, r.target, amount.raw() as u128)
                                .map_err(LedgerError::Reservation)?;
                        }
                    }
                    _ => {}
                }
            }
            for p in &postings {
                if let Endpoint::Account(id) = p.endpoint {
                    if p.side == Side::Credit {
                        holds::add(&mut debits, id, p.amount.raw() as u128)
                            .map_err(LedgerError::Reservation)?;
                    }
                }
                match p.endpoint {
                    Endpoint::Account(id) => accounts
                        .entry(id)
                        .or_default()
                        .add(p.side, p.amount.raw())?,
                    Endpoint::Circulation(c) => {
                        // The virtual contra account has credit-normal supply.
                        let reversed = match p.side {
                            Side::Debit => Side::Credit,
                            Side::Credit => Side::Debit,
                        };
                        supplies
                            .entry(c)
                            .or_default()
                            .add(reversed, p.amount.raw())?;
                    }
                }
            }
            for (id, n) in claims {
                if n > debits.get(&id).copied().unwrap_or(0) {
                    return Err(LedgerError::Reservation(HoldError::UnmatchedClaim));
                }
            }
            entries.push(JournalTransaction {
                authorization: a.clone(),
                postings,
            });
        }
        let mut balances = BTreeMap::new();
        let gross = accounts.iter().map(|(&id, f)| (id, f.decrease)).collect();
        for (id, flow) in accounts {
            let opening = self.balance(id).ok_or(LedgerError::Invariant)?.raw() as u128;
            balances.insert(
                id,
                Money::new(
                    u64::try_from(flow.finish(opening)?).map_err(|_| LedgerError::Overflow)?,
                ),
            );
        }
        let mut next_supplies = BTreeMap::new();
        for (id, flow) in supplies {
            let opening = self.supply(id).ok_or(LedgerError::Invariant)?;
            next_supplies.insert(id, flow.finish(opening)?);
        }
        let holds = self
            .holds
            .finish(hs, &gross, |id| self.balance(id).map(|b| b.raw()))
            .map_err(LedgerError::Reservation)?;
        let revision = self.next_revision()?;
        Ok(Prepared {
            basis,
            batch: JournalBatch {
                revision,
                at,
                joint: false,
                contract: false,
                entries,
            },
            balances,
            account_change,
            new_currency,
            supplies: next_supplies,
            holds,
        })
    }
    /// Changes happen only here after complete expected-error preflight. No OOM/panic rollback.
    pub fn commit(&mut self, p: Prepared) -> Result<u64, LedgerError> {
        self.validate_prepared(&p)?;
        Ok(self.apply_prepared(p))
    }
    pub(crate) fn validate_prepared(&self, p: &Prepared) -> Result<(), LedgerError> {
        self.check_basis(p.basis)
    }
    pub(crate) fn apply_prepared(&mut self, p: Prepared) -> u64 {
        self.apply_state(p, true)
    }
    // The audit uses a private scratch owner; it needs the state, not a second journal.
    fn apply_state(&mut self, p: Prepared, record: bool) -> u64 {
        self.holds.apply(p.holds);
        if let Some(c) = p.new_currency {
            let c = *c;
            self.runtime_currencies.insert(c.id);
            self.codes.insert(c.code.clone());
            self.currencies.insert(c.id, (c, 0));
        }
        if let Some(change) = p.account_change {
            match change {
                AccountChange::Open(a) => {
                    self.accounts.insert(a.id, (a, Money::new(0)));
                }
                AccountChange::Controller { account, next } => {
                    self.accounts
                        .get_mut(&account)
                        .expect("prepared account")
                        .0
                        .controller = next;
                    self.successors.remove(&account);
                }
                AccountChange::Nominate { account, successor } => {
                    if let Some(next) = successor {
                        self.successors.insert(account, next);
                    } else {
                        self.successors.remove(&account);
                    }
                }
                AccountChange::Succeed { account, .. } => {
                    let next = self
                        .successors
                        .remove(&account)
                        .expect("prepared nomination");
                    self.accounts
                        .get_mut(&account)
                        .expect("prepared account")
                        .0
                        .controller = next;
                }
                AccountChange::Close(id) => {
                    self.accounts.remove(&id);
                    self.successors.remove(&id);
                    self.closed_accounts.insert(id);
                }
            }
        }
        for (id, balance) in p.balances {
            self.accounts.get_mut(&id).expect("prepared account").1 = balance;
        }
        for (id, supply) in p.supplies {
            self.currencies.get_mut(&id).expect("prepared currency").1 = supply;
        }
        for e in &p.batch.entries {
            assert!(self.used.insert(e.authorization.tx.id));
        }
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
        transactions: &[Authorized],
    ) -> Result<u64, LedgerError> {
        let p = self.prepare(basis, at, transactions)?;
        self.commit(p)
    }
    /// Replay from bootstrap metadata and check the current balances independently.
    pub fn audit(&self) -> Result<(), LedgerError> {
        #[cfg(any(windows, target_os = "linux"))]
        if self.compact {
            return self.audit_current();
        }
        let mut replay = Self::new(self.world)?;
        for c in self.bootstrap_currencies() {
            replay.register_currency(c.clone())?;
        }
        for a in self.opening_accounts.values() {
            replay.open_account(*a)?;
        }
        let mut last_revision = 0;
        for batch in &self.journal {
            if batch.revision <= last_revision || batch.revision > self.revision {
                return Err(LedgerError::Invariant);
            }
            let txs: Vec<_> = batch
                .entries
                .iter()
                .map(|e| e.authorization.clone())
                .collect();
            let mut p = replay
                .prepare_inner(replay.basis(), batch.at, &txs, batch.contract)
                .map_err(|_| LedgerError::Invariant)?;
            if p.batch.entries != batch.entries {
                return Err(LedgerError::Invariant);
            }
            p.batch.joint = batch.joint;
            p.batch.contract = batch.contract;
            replay.validate_prepared(&p)?;
            replay.apply_state(p, false);
            last_revision = batch.revision;
        }
        if replay.accounts != self.accounts
            || replay.closed_accounts != self.closed_accounts
            || replay.successors != self.successors
            || replay.runtime_currencies != self.runtime_currencies
            || replay.currencies != self.currencies
            || replay.used != self.used
            || replay.holds != self.holds
            || replay.at != self.at
            || replay.codes != self.codes
            || replay.revision != self.revision
        {
            return Err(LedgerError::Invariant);
        }
        self.audit_current()
    }

    fn audit_current(&self) -> Result<(), LedgerError> {
        if self.successors.iter().any(|(&id, &next)| {
            self.account_definition(id)
                .map_or(true, |a| a.controller == next)
        }) || self.closed_accounts.contains(&AccountId(0))
            || self
                .accounts
                .keys()
                .any(|id| self.closed_accounts.contains(id))
        {
            return Err(LedgerError::Invariant);
        }
        self.holds
            .audit(|id| self.balance(id).map(|b| b.raw()))
            .map_err(LedgerError::Reservation)?;
        for r in self.holds.iter() {
            if let Some(terms) = r.conditions.escrow() {
                let from = self.account(r.target)?;
                let dest = self.account(terms.beneficiary)?;
                if from.currency != dest.currency
                    || from.owner == dest.owner
                    || terms.obligation.0 == 0
                    || terms.agent == from.owner
                    || terms.agent == dest.owner
                    || terms
                        .successor
                        .is_some_and(|e| e == from.owner || e == dest.owner || e == terms.agent)
                {
                    return Err(LedgerError::Invariant);
                }
            }
        }
        let mut totals: BTreeMap<CurrencyId, u128> = BTreeMap::new();
        for (a, b) in self.accounts.values() {
            let total = totals.entry(a.currency).or_default();
            *total = total
                .checked_add(b.raw() as u128)
                .ok_or(LedgerError::Invariant)?;
        }
        for (&id, (_, s)) in &self.currencies {
            if totals.get(&id).copied().unwrap_or(0) != *s {
                return Err(LedgerError::Invariant);
            }
        }
        Ok(())
    }
}

impl Ledger {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn hot(&self) -> crate::checkpoint::hot::Ledger {
        crate::checkpoint::hot::Ledger {
            revision: self.revision,
            at: self.at,
            closed_accounts: self.closed_accounts.clone(),
            successors: self.successors.clone(),
            accounts: self.accounts.values().copied().collect(),
            currencies: self.currencies.values().cloned().collect(),
            used: self.used.clone(),
            holds: self.holds.hot(),
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn from_hot(
        key: WorldKey,
        state: crate::checkpoint::hot::Ledger,
    ) -> Result<Self, LedgerError> {
        let mut ledger = Self::new(key)?;
        for (def, supply) in state.currencies {
            let id = def.id;
            ledger.register_currency(def)?;
            ledger
                .currencies
                .get_mut(&id)
                .ok_or(LedgerError::Invariant)?
                .1 = supply;
        }
        for (def, balance) in state.accounts {
            ledger.open_account(def)?;
            ledger
                .accounts
                .get_mut(&def.id)
                .ok_or(LedgerError::Invariant)?
                .1 = balance;
        }
        if ledger.revision > state.revision
            || state.used.iter().any(|id| id.source == 0 || id.serial == 0)
        {
            return Err(LedgerError::Invariant);
        }
        ledger.revision = state.revision;
        ledger.at = state.at;
        ledger.used = state.used;
        ledger.holds = Book::from_hot(state.holds, state.at).map_err(LedgerError::Reservation)?;
        ledger.opening_accounts.clear();
        ledger.closed_accounts = state.closed_accounts;
        ledger.successors = state.successors;
        ledger.compact = true;
        ledger.audit_current()?;
        Ok(ledger)
    }
    pub(crate) fn checkpoint(&self) -> crate::checkpoint::MoneyState {
        crate::checkpoint::MoneyState {
            revision: self.revision,
            currencies: self.bootstrap_currencies().cloned().collect(),
            accounts: self.opening_accounts.values().copied().collect(),
            journal: self.journal.clone(),
        }
    }
    pub(crate) fn restore(
        key: WorldKey,
        state: crate::checkpoint::MoneyState,
    ) -> Result<Self, LedgerError> {
        let mut out = Self::new(key)?;
        for c in state.currencies {
            out.register_currency(c)?;
        }
        for a in state.accounts {
            out.open_account(a)?;
        }
        let mut last = 0;
        for batch in &state.journal {
            if batch.revision <= last
                || batch.revision > state.revision
                || batch.joint && batch.contract
            {
                return Err(LedgerError::Invariant);
            }
            let txs: Vec<_> = batch
                .entries
                .iter()
                .map(|e| e.authorization.clone())
                .collect();
            let p = out.prepare_inner(out.basis(), batch.at, &txs, batch.contract)?;
            if p.batch.entries != batch.entries {
                return Err(LedgerError::Invariant);
            }
            out.apply_state(p, false);
            last = batch.revision;
        }
        if out.revision != state.revision {
            return Err(LedgerError::Invariant);
        }
        out.journal = state.journal;
        out.audit()?;
        Ok(out)
    }
}

impl Ledger {
    fn bootstrap_currencies(&self) -> impl Iterator<Item = &Currency> {
        self.currency_definitions()
            .filter(|c| !self.runtime_currencies.contains(&c.id))
    }
    pub(crate) fn nominations(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.successors.values().copied()
    }
}

impl Leg {
    pub(crate) fn s6(&self) -> bool {
        matches!(
            self,
            Self::HoldUntil { .. }
                | Self::FundEscrow { .. }
                | Self::EscrowPay { .. }
                | Self::Expire { .. }
        )
    }

    pub(crate) fn administrative(&self) -> bool {
        matches!(self, Self::Currency(_) | Self::Account(_))
    }
    pub(crate) fn v6(&self) -> bool {
        matches!(
            self,
            Self::Currency(_)
                | Self::Account(AccountChange::Nominate { .. } | AccountChange::Succeed { .. })
        )
    }
}
