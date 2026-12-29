use super::*;
use crate::{checkpoint::hot, contracts, holds, materials, property};

const MAGIC: &[u8; 8] = b"DWE2HOT1";
const MAGIC_S5: &[u8; 8] = b"DWE2HOT2";
const MAGIC_V6: &[u8; 8] = b"DWE2HOT3";
const MAGIC_V7: &[u8; 8] = b"DWE2HOT4";
const MAGIC_V8: &[u8; 8] = b"DWE2HOT5";
const MAGIC_V9: &[u8; 8] = b"DWE2HOT6";
const HEADER_BYTES: usize = 32;
const MAX_HOT_ITEMS: usize = 12_000_000;

macro_rules! fields {
    ($ty:ty; $($f:ident),+ $(,)? $(; $($new:ident),+ $(; $($latest:ident),+)?)?) => {
        impl Wire for $ty {
            fn put(&self, w: &mut Writer) -> Result<()> {
                $(self.$f.put(w)?;)+
                $(if w.version >= 5 { $(self.$new.put(w)?;)+ } $(if w.version >= 6 { $(self.$latest.put(w)?;)+ })?)?
                Ok(())
            }
            fn get(r: &mut Reader<'_>) -> Result<Self> {
                Ok(Self { $($f: Wire::get(r)?,)+ $($($new: if r.version >= 5 { Wire::get(r)? } else { Default::default() },)+ $($($latest: if r.version >= 6 { Wire::get(r)? } else { Default::default() },)+)?)? })
            }
        }
    };
}

macro_rules! fields_v8 {
    ($ty:ty; $($f:ident),+; $($rights:ident),+) => {
        impl Wire for $ty {
            fn put(&self, w: &mut Writer) -> Result<()> {
                $(self.$f.put(w)?;)+
                if w.version >= 8 { $(self.$rights.put(w)?;)+ }
                Ok(())
            }
            fn get(r: &mut Reader<'_>) -> Result<Self> {
                Ok(Self { $($f: Wire::get(r)?,)+ $($rights: if r.version >= 8 { Wire::get(r)? } else { Default::default() },)+ })
            }
        }
    };
}

fields!(hot::Ledger; revision, at, accounts, currencies, used, holds; closed_accounts; successors);
fields!(hot::Store; revision, at, resources, containers, sources, recipes, lots,
    used_lots, used_tx, lost_mass, holds, assets; closed_containers, transit; work, successors, replenished_mass);
fields!(hot::Book; revision, at, agreements, obligations, used);
fields!(hot::State; revision, world, agenda, money, goods, contracts, watches, used);
fields!(materials::Transit; cargo, origin, arrival, event);
fields!(materials::WorkInProgress; id, order, started, input_mass, output, loss_mass);
fields!(materials::Load; mass_g, volume_ml);
fields!(contracts::Pledge; key, observed);
fields!(contracts::Guarantee; guarantor, limit, paid);
fields!(contracts::Mandate; officer, rank, limit, collected);
fields_v8!(contracts::Obligation; agreement, promise, due, created, paid, waived,
    uncollectible, late_count, late_recorded, security, security_losses;
    original_parties, debtor_heir, creditor_heir, guarantee, mandate);
fields!(property::Title; owner, holder, user, lien);
fields!(property::ItemData; lot, maker, condition);
fields!(property::Retirement; at, reason);
fields_v8!(property::Asset; id, kind, label, title, item, created_at, retired; shares, heirs);

impl Wire for property::EndReason {
    fn put(&self, w: &mut Writer) -> Result<()> {
        let tag = match self {
            Self::Destroyed => 1u8,
            Self::Consumed => 2,
            Self::Decay => 3,
            Self::Spilled => 4,
        };
        tag.put(w)
    }

    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            1 => Ok(Self::Destroyed),
            2 => Ok(Self::Consumed),
            3 => Ok(Self::Decay),
            4 => Ok(Self::Spilled),
            _ => Err(Error::Invalid),
        }
    }
}

impl<K: Wire> Wire for holds::Reservation<K> {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.id.put(w)?;
        self.target.put(w)?;
        self.units.put(w)?;
        self.created_at.put(w)?;
        if w.version >= 7 {
            match self.conditions {
                holds::Conditions::Untimed => 0u8.put(w)?,
                holds::Conditions::Timed(expiry) => {
                    1u8.put(w)?;
                    expiry.put(w)?;
                }
                holds::Conditions::Escrow(expiry, terms) => {
                    2u8.put(w)?;
                    expiry.put(w)?;
                    terms.put(w)?;
                }
            }
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id: Wire::get(r)?,
            target: Wire::get(r)?,
            units: Wire::get(r)?,
            created_at: Wire::get(r)?,
            conditions: if r.version >= 7 {
                match u8::get(r)? {
                    0 => holds::Conditions::Untimed,
                    1 => holds::Conditions::Timed(Wire::get(r)?),
                    2 => holds::Conditions::Escrow(Wire::get(r)?, Wire::get(r)?),
                    _ => return Err(Error::Invalid),
                }
            } else {
                holds::Conditions::Untimed
            },
        })
    }
}

impl<K: Wire> Wire for hot::Holds<K> {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.active.put(w)?;
        self.used.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            active: Wire::get(r)?,
            used: Wire::get(r)?,
        })
    }
}

fn encode_state(sim: &Simulation) -> Result<Vec<u8>> {
    let state = sim.hot();
    let s5 = !state.money.closed_accounts.is_empty()
        || !state.goods.closed_containers.is_empty()
        || !state.goods.transit.is_empty();
    let v6 = !state.money.successors.is_empty()
        || !state.goods.successors.is_empty()
        || !state.goods.work.is_empty()
        || state.goods.replenished_mass != 0
        || state.goods.transit.values().any(|t| t.cargo.units == 0);
    let v7 = state
        .watches
        .values()
        .any(|w| matches!(w, crate::simulation::Watch::Reserve { .. }));
    let v8 = state
        .goods
        .assets
        .iter()
        .any(|asset| !asset.shares.is_empty() || !asset.heirs.is_empty())
        || state.contracts.obligations.iter().any(|row| {
            row.original_parties.is_some()
                || row.debtor_heir.is_some()
                || row.creditor_heir.is_some()
                || row.guarantee.is_some()
                || row.mandate.is_some()
        });
    let (version, magic) = if !state.world.population.is_empty() {
        (9, MAGIC_V9)
    } else if v8 {
        (8, MAGIC_V8)
    } else if v7 {
        (7, MAGIC_V7)
    } else if v6 {
        (6, MAGIC_V6)
    } else if s5 {
        (5, MAGIC_S5)
    } else {
        (4, MAGIC)
    };
    let mut writer = Writer::new(version);
    writer.remaining_items = MAX_HOT_ITEMS;
    state.put(&mut writer)?;
    let mut bytes = Vec::with_capacity(HEADER_BYTES + writer.bytes.len());
    bytes.extend_from_slice(magic);
    bytes.extend_from_slice(&sim.key().raw().to_le_bytes());
    bytes.extend_from_slice(&(writer.bytes.len() as u64).to_le_bytes());
    let digest = checksum(&bytes, &writer.bytes);
    bytes.extend_from_slice(&digest.to_le_bytes());
    bytes.extend_from_slice(&writer.bytes);
    Ok(bytes)
}

pub(crate) fn encode(sim: &Simulation) -> Result<Vec<u8>> {
    sim.audit()?;
    encode_state(sim)
}

pub(crate) fn decode(bytes: &[u8], world: WorldKey) -> Result<Simulation> {
    let mut reader = Reader::new(bytes, 4);
    let version = match reader.raw(8)? {
        magic if magic == MAGIC => 4,
        magic if magic == MAGIC_S5 => 5,
        magic if magic == MAGIC_V6 => 6,
        magic if magic == MAGIC_V7 => 7,
        magic if magic == MAGIC_V8 => 8,
        magic if magic == MAGIC_V9 => 9,
        _ => return Err(Error::Magic),
    };
    if u64::get(&mut reader)? != world.raw() {
        return Err(Error::World);
    }
    let size = usize::try_from(u64::get(&mut reader)?).map_err(|_| Error::Size)?;
    if size > MAX_PAYLOAD {
        return Err(Error::Size);
    }
    let digest = u64::get(&mut reader)?;
    let body = reader.raw(size)?;
    if !reader.done() {
        return Err(Error::Trailing);
    }
    if checksum(&bytes[..24], body) != digest {
        return Err(Error::Checksum);
    }
    let mut reader = Reader::new(body, version);
    reader.remaining_items = MAX_HOT_ITEMS;
    let state = hot::State::get(&mut reader)?;
    if !reader.done() {
        return Err(Error::Trailing);
    }
    let sim = Simulation::from_hot(world, state)?;
    if encode_state(&sim)? != bytes {
        return Err(Error::NonCanonical);
    }
    Ok(sim)
}
