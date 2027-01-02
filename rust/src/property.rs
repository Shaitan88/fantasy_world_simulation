//! Legal titles and unique-item metadata. Owned by Store and committed with physical lots.
//! Not a legal system: trusted upstream authorities decide registration and approvals.
use crate::entity::EntityId;
use crate::materials::LotId;
use crate::time::Instant;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ItemId(pub u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum AssetId {
    Item(ItemId),
    Registered(EntityId),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetKind {
    Item,
    Land,
    Building,
    Enterprise,
    Other,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Title {
    pub owner: EntityId,
    pub holder: EntityId,
    pub user: Option<EntityId>,
    pub lien: Option<EntityId>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ItemData {
    pub lot: LotId,
    pub maker: Option<EntityId>,
    pub condition: u16,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndReason {
    Destroyed,
    Consumed,
    Decay,
    Spilled,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Retirement {
    pub at: Instant,
    pub reason: EndReason,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Asset {
    pub shares: BTreeMap<EntityId, u16>,
    pub heirs: BTreeMap<EntityId, EntityId>,
    pub id: AssetId,
    pub kind: AssetKind,
    pub label: String,
    pub title: Title,
    pub item: Option<ItemData>,
    pub created_at: Instant,
    pub retired: Option<Retirement>,
}
pub const WHOLE: u16 = 10_000;

impl Asset {
    /// An empty share table is the canonical representation of a sole owner.
    pub fn share(&self, owner: EntityId) -> u16 {
        if self.shares.is_empty() && self.title.owner == owner {
            WHOLE
        } else {
            self.shares.get(&owner).copied().unwrap_or(0)
        }
    }
    pub fn owners(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.shares
            .keys()
            .copied()
            .chain(self.shares.is_empty().then_some(self.title.owner))
    }
    pub(crate) fn require_owners(
        &self,
        approvals: &BTreeSet<EntityId>,
    ) -> Result<(), PropertyError> {
        for owner in self.owners() {
            require(approvals, owner)?;
        }
        Ok(())
    }
}

fn shares_valid(shares: &BTreeMap<EntityId, u16>, representative: EntityId) -> bool {
    !shares.is_empty()
        && shares.len() <= 64
        && shares.contains_key(&representative)
        && shares.values().all(|n| *n != 0)
        && shares.values().map(|&n| u64::from(n)).sum::<u64>() == u64::from(WHOLE)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    SetShares {
        asset: AssetId,
        representative: EntityId,
        shares: BTreeMap<EntityId, u16>,
    },
    NominateHeir {
        asset: AssetId,
        owner: EntityId,
        heir: Option<EntityId>,
    },
    InheritShare {
        asset: AssetId,
        former: EntityId,
        heir: EntityId,
    },
    Register {
        entity: EntityId,
        kind: AssetKind,
        label: String,
        owner: EntityId,
        holder: EntityId,
    },
    Transfer {
        asset: AssetId,
        to: EntityId,
    },
    ChangeHolder {
        asset: AssetId,
        to: EntityId,
    },
    GrantUse {
        asset: AssetId,
        user: EntityId,
    },
    RevokeUse {
        asset: AssetId,
    },
    PlaceLien {
        asset: AssetId,
        creditor: EntityId,
    },
    ReleaseLien {
        asset: AssetId,
    },
    Wear {
        item: ItemId,
        amount: u16,
    },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PropertyError {
    Invalid,
    Duplicate,
    Unknown,
    Retired,
    Conflict,
    Unauthorized,
    Encumbered,
    NoChange,
    PhysicalItem,
    InvalidCondition,
    Invariant,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Book {
    rows: BTreeMap<AssetId, Asset>,
    backing: BTreeMap<LotId, ItemId>,
    owners: BTreeMap<EntityId, BTreeSet<AssetId>>,
    holders: BTreeMap<EntityId, BTreeSet<AssetId>>,
}
pub(crate) type Changes = BTreeMap<AssetId, Asset>;
pub(crate) fn require(
    approvers: &BTreeSet<EntityId>,
    entity: EntityId,
) -> Result<(), PropertyError> {
    if approvers.contains(&entity) {
        Ok(())
    } else {
        Err(PropertyError::Unauthorized)
    }
}
pub(crate) fn label_ok(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 128
}
fn index_add(index: &mut BTreeMap<EntityId, BTreeSet<AssetId>>, k: EntityId, id: AssetId) {
    assert!(index.entry(k).or_default().insert(id));
}
fn index_remove(index: &mut BTreeMap<EntityId, BTreeSet<AssetId>>, k: EntityId, id: AssetId) {
    let set = index.get_mut(&k).expect("prepared index");
    assert!(set.remove(&id));
    if set.is_empty() {
        index.remove(&k);
    }
}
impl Book {
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn from_hot(rows: Vec<Asset>, now: Instant) -> Result<Self, PropertyError> {
        let mut book = Self::default();
        let mut stage = Changes::new();
        let mut backing = BTreeSet::new();
        for row in rows {
            if row.created_at > now
                || row
                    .retired
                    .is_some_and(|r| r.at < row.created_at || r.at > now)
                || row.retired.is_none() && row.item.is_some_and(|item| !backing.insert(item.lot))
            {
                return Err(PropertyError::Invariant);
            }
            Self::stage(&mut stage, row)?;
        }
        book.apply(stage);
        book.audit()?;
        Ok(book)
    }
    pub fn asset(&self, id: AssetId) -> Option<&Asset> {
        self.rows.get(&id)
    }
    pub fn item_for_lot(&self, id: LotId) -> Option<ItemId> {
        self.backing.get(&id).copied()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Asset> {
        self.rows.values()
    }
    pub fn assets(&self) -> Vec<Asset> {
        self.rows.values().cloned().collect()
    }
    pub fn owned(&self, owner: EntityId) -> Vec<AssetId> {
        self.owners
            .get(&owner)
            .into_iter()
            .flatten()
            .copied()
            .collect()
    }
    pub fn held(&self, holder: EntityId) -> Vec<AssetId> {
        self.holders
            .get(&holder)
            .into_iter()
            .flatten()
            .copied()
            .collect()
    }
    pub fn active(&self, id: AssetId) -> Result<Asset, PropertyError> {
        let row = self.asset(id).ok_or(PropertyError::Unknown)?;
        if row.retired.is_some() {
            return Err(PropertyError::Retired);
        }
        Ok(row.clone())
    }
    pub fn insert(&self, stage: &mut Changes, row: Asset) -> Result<(), PropertyError> {
        if self.rows.contains_key(&row.id) {
            return Err(PropertyError::Duplicate);
        }
        Self::stage(stage, row)
    }
    pub fn stage(stage: &mut Changes, row: Asset) -> Result<(), PropertyError> {
        if stage.contains_key(&row.id) {
            return Err(PropertyError::Conflict);
        }
        stage.insert(row.id, row);
        Ok(())
    }
    pub fn transfer(
        row: &mut Asset,
        to: EntityId,
        approvers: &BTreeSet<EntityId>,
    ) -> Result<(), PropertyError> {
        if !row.shares.is_empty() {
            return Err(PropertyError::Conflict);
        }
        row.require_owners(approvers)?;
        require(approvers, to)?;
        if row.title.owner == to {
            return Err(PropertyError::NoChange);
        }
        if row.title.lien.is_some() {
            return Err(PropertyError::Encumbered);
        }
        row.title.owner = to;
        row.heirs.clear();
        Ok(())
    }
    pub fn legal(
        &self,
        stage: &mut Changes,
        at: Instant,
        op: &Action,
        approvers: &BTreeSet<EntityId>,
    ) -> Result<(), PropertyError> {
        if let Action::Register {
            entity,
            kind,
            label,
            owner,
            holder,
        } = op
        {
            if *kind == AssetKind::Item || !label_ok(label) {
                return Err(PropertyError::Invalid);
            }
            require(approvers, *owner)?;
            require(approvers, *holder)?;
            return self.insert(
                stage,
                Asset {
                    id: AssetId::Registered(*entity),
                    kind: *kind,
                    label: label.clone(),
                    title: Title {
                        owner: *owner,
                        holder: *holder,
                        user: None,
                        lien: None,
                    },
                    item: None,
                    created_at: at,
                    retired: None,
                    shares: BTreeMap::new(),
                    heirs: BTreeMap::new(),
                },
            );
        }
        let id = match *op {
            Action::SetShares { asset, .. }
            | Action::NominateHeir { asset, .. }
            | Action::InheritShare { asset, .. }
            | Action::Transfer { asset, .. }
            | Action::ChangeHolder { asset, .. }
            | Action::GrantUse { asset, .. }
            | Action::RevokeUse { asset }
            | Action::PlaceLien { asset, .. }
            | Action::ReleaseLien { asset } => asset,
            Action::Wear { item, .. } => AssetId::Item(item),
            Action::Register { .. } => unreachable!(),
        };
        let mut row = self.active(id)?;
        match *op {
            Action::SetShares {
                representative,
                ref shares,
                ..
            } => {
                if row.title.lien.is_some() {
                    return Err(PropertyError::Encumbered);
                }
                if !shares_valid(shares, representative) {
                    return Err(PropertyError::Invalid);
                }
                row.require_owners(approvers)?;
                for &owner in shares.keys() {
                    require(approvers, owner)?;
                }
                let next = if shares.len() == 1 {
                    BTreeMap::new()
                } else {
                    shares.clone()
                };
                if row.shares == next && row.title.owner == representative {
                    return Err(PropertyError::NoChange);
                }
                row.shares = next;
                row.title.owner = representative;
                row.heirs.retain(|owner, _| {
                    if row.shares.is_empty() {
                        *owner == representative
                    } else {
                        row.shares.contains_key(owner)
                    }
                });
            }
            Action::NominateHeir { owner, heir, .. } => {
                if row.share(owner) == 0 || heir == Some(owner) {
                    return Err(PropertyError::Invalid);
                }
                require(approvers, owner)?;
                if row.heirs.get(&owner).copied() == heir {
                    return Err(PropertyError::NoChange);
                }
                if let Some(heir) = heir {
                    require(approvers, heir)?;
                    row.heirs.insert(owner, heir);
                } else {
                    row.heirs.remove(&owner);
                }
            }
            Action::InheritShare { former, heir, .. } => {
                if row.title.lien.is_some() {
                    return Err(PropertyError::Encumbered);
                }
                if row.heirs.get(&former) != Some(&heir) {
                    return Err(PropertyError::Unauthorized);
                }
                require(approvers, heir)?;
                if !row.shares.is_empty() {
                    let transferred = row.shares.remove(&former).ok_or(PropertyError::Invariant)?;
                    let value = row.shares.entry(heir).or_default();
                    *value = value
                        .checked_add(transferred)
                        .ok_or(PropertyError::Invariant)?;
                    if row.shares.len() == 1 {
                        row.shares.clear();
                    }
                }
                if row.title.owner == former {
                    row.title.owner = heir;
                }
                row.heirs.remove(&former);
            }
            Action::Transfer { to, .. } => Self::transfer(&mut row, to, approvers)?,
            Action::ChangeHolder { to, .. } => {
                if row.item.is_some() {
                    return Err(PropertyError::PhysicalItem);
                }
                row.require_owners(approvers)?;
                require(approvers, row.title.holder)?;
                require(approvers, to)?;
                if row.title.holder == to {
                    return Err(PropertyError::NoChange);
                }
                row.title.holder = to;
            }
            Action::GrantUse { user, .. } => {
                row.require_owners(approvers)?;
                require(approvers, user)?;
                if row.title.user == Some(user) {
                    return Err(PropertyError::NoChange);
                }
                // Replacing an existing user requires an explicit revocation first.
                if row.title.user.is_some() {
                    return Err(PropertyError::Conflict);
                }
                row.title.user = Some(user);
            }
            Action::RevokeUse { .. } => {
                row.require_owners(approvers)?;
                if row.title.user.take().is_none() {
                    return Err(PropertyError::NoChange);
                }
            }
            Action::PlaceLien { creditor, .. } => {
                row.require_owners(approvers)?;
                require(approvers, creditor)?;
                if !row.shares.is_empty() || creditor == row.title.owner {
                    return Err(PropertyError::Invalid);
                }
                if row.title.lien.is_some() {
                    return Err(PropertyError::Encumbered);
                }
                row.title.lien = Some(creditor);
            }
            Action::ReleaseLien { .. } => {
                require(approvers, row.title.lien.ok_or(PropertyError::NoChange)?)?;
                row.title.lien = None;
            }
            Action::Wear { amount, .. } => {
                if !approvers.contains(&row.title.holder)
                    && !row.title.user.is_some_and(|u| approvers.contains(&u))
                {
                    return Err(PropertyError::Unauthorized);
                }
                let item = row.item.as_mut().ok_or(PropertyError::Invalid)?;
                if amount == 0 || amount > item.condition {
                    return Err(PropertyError::InvalidCondition);
                }
                item.condition -= amount;
            }
            Action::Register { .. } => unreachable!(),
        }
        Self::stage(stage, row)
    }
    pub fn apply(&mut self, stage: Changes) {
        for (id, row) in stage {
            if let Some(old) = self.rows.get(&id) {
                if old.retired.is_none() {
                    for owner in old.owners() {
                        index_remove(&mut self.owners, owner, id);
                    }
                    index_remove(&mut self.holders, old.title.holder, id);
                    if let Some(i) = old.item {
                        assert!(self.backing.remove(&i.lot).is_some());
                    }
                }
            }
            if row.retired.is_none() {
                for owner in row.owners() {
                    index_add(&mut self.owners, owner, id);
                }
                index_add(&mut self.holders, row.title.holder, id);
                if let (AssetId::Item(item), Some(i)) = (id, row.item) {
                    assert!(self.backing.insert(i.lot, item).is_none());
                }
            }
            self.rows.insert(id, row);
        }
    }
    pub fn audit(&self) -> Result<(), PropertyError> {
        let mut owners: BTreeMap<EntityId, BTreeSet<AssetId>> = BTreeMap::new();
        let mut holders: BTreeMap<EntityId, BTreeSet<AssetId>> = BTreeMap::new();
        let mut backing = BTreeMap::new();
        for (&id, row) in &self.rows {
            if row.id != id
                || !label_ok(&row.label)
                || (!row.shares.is_empty()
                    && (row.shares.len() < 2
                        || !shares_valid(&row.shares, row.title.owner)
                        || row.title.lien.is_some()))
                || row
                    .heirs
                    .iter()
                    .any(|(&owner, &heir)| row.share(owner) == 0 || owner == heir)
            {
                return Err(PropertyError::Invariant);
            }
            if row.retired.is_none() {
                for owner in row.owners() {
                    owners.entry(owner).or_default().insert(id);
                }
                holders.entry(row.title.holder).or_default().insert(id);
                if let (AssetId::Item(item), Some(data)) = (id, row.item) {
                    if backing.insert(data.lot, item).is_some() {
                        return Err(PropertyError::Invariant);
                    }
                }
            }
            match (id, row.kind, row.item) {
                (AssetId::Item(i), AssetKind::Item, Some(data))
                    if i.0 > 0 && data.lot.0 > 0 && data.condition <= 10000 => {}
                (AssetId::Registered(_), kind, None)
                    if kind != AssetKind::Item && row.retired.is_none() => {}
                _ => return Err(PropertyError::Invariant),
            }
        }
        if owners != self.owners || holders != self.holders || backing != self.backing {
            return Err(PropertyError::Invariant);
        }
        Ok(())
    }
}

impl Action {
    pub(crate) fn rights_v8(&self) -> bool {
        matches!(
            self,
            Self::SetShares { .. } | Self::NominateHeir { .. } | Self::InheritShare { .. }
        )
    }
}
