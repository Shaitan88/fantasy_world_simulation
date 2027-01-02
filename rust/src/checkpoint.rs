//! Persistent DTOs. No runtime handles, leases, caches, worker state or prepared plans.
use crate::{
    components as comp, contracts as c, entity as e, ledger as l, materials as m, origin,
    simulation as s, time::Instant, timeline as a, world as w,
};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug)]
pub(crate) struct EntityRow {
    pub id: e::EntityId,
    pub kind: e::Kind,
    pub name: String,
    pub created: Instant,
    pub retirement: Option<e::Retirement>,
    pub presence: Option<w::Presence>,
    pub origin: Option<origin::LegacyOrigin>,
    pub vitality: Option<comp::Vitality>,
    pub durability: Option<comp::Durability>,
    pub classification: Option<comp::Classification>,
}
#[derive(Clone, Debug)]
pub(crate) struct WorldState {
    pub population: crate::population::Population,
    pub revision: u64,
    pub at: Instant,
    pub next: u64,
    pub rows: Vec<EntityRow>,
}
#[derive(Clone, Debug)]
pub(crate) struct AgendaState {
    pub revision: u64,
    pub at: Instant,
    pub frontier: Option<(Instant, u16, a::EventKey)>,
    pub count: u64,
    pub limit: u64,
    pub pending: Vec<a::Event>,
    pub used: BTreeSet<a::EventKey>,
}
#[derive(Clone, Debug)]
pub(crate) struct MoneyState {
    pub revision: u64,
    pub currencies: Vec<l::Currency>,
    pub accounts: Vec<l::Account>,
    pub journal: Vec<l::JournalBatch>,
}
#[derive(Clone, Debug)]
pub(crate) struct GoodsState {
    pub revision: u64,
    pub resources: Vec<m::Resource>,
    pub containers: Vec<m::Container>,
    pub sources: Vec<m::Source>,
    pub recipes: Vec<m::Recipe>,
    pub journal: Vec<m::JournalBatch>,
}
#[derive(Clone, Debug)]
pub(crate) struct Checkpoint {
    pub world: WorldState,
    pub agenda: AgendaState,
    pub money: MoneyState,
    pub goods: GoodsState,
    pub contracts: Vec<c::Entry>,
    pub revision: u64,
    pub baseline: s::Revisions,
    pub baseline_at: Instant,
    pub watches: BTreeMap<a::EventKey, s::Watch>,
    pub journal: Vec<s::Entry>,
}

#[cfg(any(windows, target_os = "linux"))]
pub(crate) mod hot {
    use super::*;
    use crate::{holds, property, units::Money};

    pub(crate) struct Holds<K> {
        pub(crate) active: Vec<holds::Reservation<K>>,
        pub(crate) used: BTreeSet<holds::ReservationId>,
    }
    pub(crate) struct Ledger {
        pub(crate) revision: u64,
        pub(crate) at: Instant,
        pub(crate) accounts: Vec<(l::Account, Money)>,
        pub(crate) closed_accounts: BTreeSet<l::AccountId>,
        pub(crate) successors: BTreeMap<l::AccountId, e::EntityId>,
        pub(crate) currencies: Vec<(l::Currency, u128)>,
        pub(crate) used: BTreeSet<l::TxId>,
        pub(crate) holds: Holds<l::AccountId>,
    }
    pub(crate) struct Store {
        pub(crate) revision: u64,
        pub(crate) at: Instant,
        pub(crate) resources: Vec<m::Resource>,
        pub(crate) containers: Vec<(m::Container, m::Load)>,
        pub(crate) closed_containers: BTreeSet<m::ContainerId>,
        pub(crate) transit: BTreeMap<m::LotId, m::Transit>,
        pub(crate) work: BTreeMap<l::TxId, m::WorkInProgress>,
        pub(crate) successors: BTreeMap<m::ContainerId, e::EntityId>,
        pub(crate) replenished_mass: u128,
        pub(crate) sources: Vec<(m::Source, u64)>,
        pub(crate) recipes: Vec<m::Recipe>,
        pub(crate) lots: Vec<m::Lot>,
        pub(crate) used_lots: BTreeSet<m::LotId>,
        pub(crate) used_tx: BTreeSet<l::TxId>,
        pub(crate) lost_mass: u128,
        pub(crate) holds: Holds<m::LotId>,
        pub(crate) assets: Vec<property::Asset>,
    }
    pub(crate) struct Book {
        pub(crate) revision: u64,
        pub(crate) at: Instant,
        pub(crate) agreements: Vec<c::Agreement>,
        pub(crate) obligations: Vec<c::Obligation>,
        pub(crate) used: BTreeSet<l::TxId>,
    }
    pub(crate) struct State {
        pub(crate) revision: u64,
        pub(crate) world: WorldState,
        pub(crate) agenda: AgendaState,
        pub(crate) money: Ledger,
        pub(crate) goods: Store,
        pub(crate) contracts: Book,
        pub(crate) watches: BTreeMap<a::EventKey, s::Watch>,
        pub(crate) used: BTreeSet<l::TxId>,
    }
}
