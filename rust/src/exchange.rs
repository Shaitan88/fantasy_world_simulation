//! Joint, in-memory commit of two independent state owners. No external effects,
//! no durable rollback. Only the coordinator can mark jointly committed batches.
use crate::entity::EntityId;
use crate::holds::ReservationId;
use crate::time::Instant;
use crate::units::Money;
use crate::{ledger as l, materials as m};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    WorldMismatch,
    PairMismatch,
    InvalidTrade,
    TitleMismatch,
    Overflow,
    Money(l::LedgerError),
    Material(m::Error),
}
impl From<l::LedgerError> for Error {
    fn from(x: l::LedgerError) -> Self {
        Self::Money(x)
    }
}
impl From<m::Error> for Error {
    fn from(x: m::Error) -> Self {
        Self::Material(x)
    }
}

#[derive(Debug)]
pub struct Prepared {
    money: l::Prepared,
    goods: m::Prepared,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub at: Instant,
    pub ids: Vec<l::TxId>,
    pub money_revision: u64,
    pub material_revision: u64,
}
pub fn prepare(
    money: &l::Ledger,
    goods: &m::Store,
    money_basis: l::Basis,
    material_basis: m::Basis,
    at: Instant,
    payments: &[l::Authorized],
    transfers: &[m::Transaction],
) -> Result<Prepared, Error> {
    if money.world() != goods.world() {
        return Err(Error::WorldMismatch);
    }
    let left: BTreeMap<_, _> = payments.iter().map(|a| (a.tx.id, a.tx.actor)).collect();
    let right: BTreeMap<_, _> = transfers.iter().map(|a| (a.id, a.actor)).collect();
    if left.is_empty()
        || left.len() != payments.len()
        || right.len() != transfers.len()
        || left != right
    {
        return Err(Error::PairMismatch);
    }
    let mut money = money.prepare(money_basis, at, payments)?;
    let mut goods = goods.prepare(material_basis, at, transfers)?;
    money.mark_joint();
    goods.mark_joint();
    Ok(Prepared { money, goods })
}
pub fn commit(money: &mut l::Ledger, goods: &mut m::Store, p: Prepared) -> Result<Receipt, Error> {
    if money.world() != goods.world() {
        return Err(Error::WorldMismatch);
    }
    // All expected failures precede the first mutation. Exclusive borrows prevent
    // intervening commits. Receipt allocation also precedes mutation.
    money.validate_prepared(&p.money)?;
    goods.validate_prepared(&p.goods)?;
    let at = p.money.journal().at;
    let ids = p
        .money
        .journal()
        .entries
        .iter()
        .map(|e| e.authorization.tx.id)
        .collect();
    let money_revision = money.apply_prepared(p.money);
    let material_revision = goods.apply_prepared(p.goods);
    Ok(Receipt {
        at,
        ids,
        money_revision,
        material_revision,
    })
}
/// Check correspondence between marked batches, independently of local audits.
/// Standalone operations with matching IDs are NOT marked joint.
pub fn audit_links(money: &l::Ledger, goods: &m::Store) -> Result<(), Error> {
    if money.world() != goods.world() {
        return Err(Error::WorldMismatch);
    }
    let mut left = money.journal().iter().filter(|b| b.joint);
    let mut right = goods.journal().iter().filter(|b| b.joint);
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ok(()),
            (Some(a), Some(b))
                if a.at == b.at
                    && a.entries
                        .iter()
                        .map(|e| (e.authorization.tx.id, e.authorization.tx.actor))
                        .eq(b.transactions.iter().map(|t| (t.id, t.actor))) => {}
            _ => return Err(Error::PairMismatch),
        }
    }
}
/// A local delivery-versus-payment contract. Price is an input, not a price model.
/// Approvals are trusted decisions from upstream, not signatures or proof of ownership.
#[derive(Clone, Debug)]
pub struct Trade {
    pub id: l::TxId,
    pub actor: EntityId,
    pub memo: String,
    pub buyer: l::AccountId,
    pub seller: l::AccountId,
    pub lot: m::LotId,
    pub destination: m::ContainerId,
    pub new_lot: m::LotId,
    pub units: u64,
    pub unit_price: Money,
    pub money_hold: Option<ReservationId>,
    pub goods_hold: Option<ReservationId>,
    pub approvers: BTreeSet<EntityId>,
}
impl Trade {
    pub fn intents(&self) -> Result<(l::Authorized, m::Transaction), Error> {
        if self.units == 0 || self.unit_price.raw() == 0 {
            return Err(Error::InvalidTrade);
        }
        let amount = Money::new(
            self.units
                .checked_mul(self.unit_price.raw())
                .ok_or(Error::Overflow)?,
        );
        let mut legs = vec![];
        let mut operations = vec![];
        if let Some(id) = self.money_hold {
            legs.push(l::Leg::Claim { id, amount });
        }
        if let Some(id) = self.goods_hold {
            operations.push(m::Operation::Claim {
                id,
                units: self.units,
            });
        }
        legs.push(l::Leg::Transfer {
            from: self.buyer,
            to: self.seller,
            amount,
        });
        operations.push(m::Operation::Move {
            from: self.lot,
            to: self.destination,
            new_lot: self.new_lot,
            units: self.units,
        });
        Ok((
            l::Authorized {
                tx: l::Transaction {
                    id: self.id,
                    reason: l::Reason::Trade,
                    memo: self.memo.clone(),
                    actor: self.actor,
                    legs,
                },
                approvers: self.approvers.clone(),
            },
            m::Transaction {
                id: self.id,
                actor: self.actor,
                memo: self.memo.clone(),
                operations,
                approvers: self.approvers.clone(),
            },
        ))
    }
}

/// Sale of a specific named object. Ownership must match the credited account;
/// buyer account owner receives title, and optional delivery changes custody.
#[derive(Clone, Debug)]
pub struct ItemSale {
    pub id: l::TxId,
    pub actor: EntityId,
    pub memo: String,
    pub buyer: l::AccountId,
    pub seller: l::AccountId,
    pub item: crate::property::ItemId,
    pub delivery: Option<(m::ContainerId, m::LotId)>,
    pub price: Money,
    pub money_hold: Option<ReservationId>,
    pub approvers: BTreeSet<EntityId>,
}
impl ItemSale {
    pub fn prepare(
        &self,
        money: &l::Ledger,
        goods: &m::Store,
        money_basis: l::Basis,
        material_basis: m::Basis,
        at: Instant,
    ) -> Result<Prepared, Error> {
        use crate::property::{Action, AssetId};
        if money.world() != goods.world() {
            return Err(Error::WorldMismatch);
        }
        if self.price.raw() == 0 {
            return Err(Error::InvalidTrade);
        }
        let buyer = money
            .account_definition(self.buyer)
            .ok_or(l::LedgerError::UnknownAccount)?;
        let seller = money
            .account_definition(self.seller)
            .ok_or(l::LedgerError::UnknownAccount)?;
        let row = goods
            .asset(AssetId::Item(self.item))
            .ok_or(Error::TitleMismatch)?;
        if row.retired.is_some()
            || !row.shares.is_empty()
            || row.title.owner != seller.owner
            || buyer.owner == seller.owner
        {
            return Err(Error::TitleMismatch);
        }
        let mut legs = vec![];
        if let Some(id) = self.money_hold {
            legs.push(l::Leg::Claim {
                id,
                amount: self.price,
            });
        }
        legs.push(l::Leg::Transfer {
            from: self.buyer,
            to: self.seller,
            amount: self.price,
        });
        let operation = match self.delivery {
            Some((to, new_lot)) => m::Operation::MoveItem {
                item: self.item,
                to,
                new_lot,
                new_owner: Some(buyer.owner),
            },
            None => m::Operation::Property(Action::Transfer {
                asset: AssetId::Item(self.item),
                to: buyer.owner,
            }),
        };
        let a = l::Authorized {
            tx: l::Transaction {
                id: self.id,
                reason: l::Reason::Trade,
                memo: self.memo.clone(),
                actor: self.actor,
                legs,
            },
            approvers: self.approvers.clone(),
        };
        let b = m::Transaction {
            id: self.id,
            actor: self.actor,
            memo: self.memo.clone(),
            operations: vec![operation],
            approvers: self.approvers.clone(),
        };
        prepare(money, goods, money_basis, material_basis, at, &[a], &[b])
    }
}
