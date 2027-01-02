//! Versioned, little-endian standalone checkpoint. No WAL or crash-safe replacement yet.
//! Decoding constructs a new isolated owner; no untrusted runtime leases or executable data.
use crate::{
    checkpoint::Checkpoint,
    entity::WorldKey,
    simulation::{Error as SimulationError, Simulation},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    path::Path,
};
const MAGIC: &[u8; 8] = b"DWE2SNAP";
const SCHEMA_BASE: u64 = 0x44574532534e0000;
const HEADER: usize = 44;
pub const MAX_PAYLOAD: usize = 256 * 1024 * 1024;
const MAX_ITEMS: usize = 1_000_000;
const MAX_STRING: usize = 1024 * 1024;
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Size,
    Magic,
    Version,
    Schema,
    World,
    Checksum,
    Truncated,
    Trailing,
    Invalid,
    NonCanonical,
    HistoryRequired,
    State(SimulationError),
}
impl From<std::io::Error> for Error {
    fn from(x: std::io::Error) -> Self {
        Self::Io(x)
    }
}
impl From<SimulationError> for Error {
    fn from(x: SimulationError) -> Self {
        Self::State(x)
    }
}
type Result<T> = std::result::Result<T, Error>;
pub(super) struct Writer {
    bytes: Vec<u8>,
    version: u16,
    limit: usize,
    remaining_items: usize,
}
impl Writer {
    fn new(version: u16) -> Self {
        Self {
            bytes: Vec::new(),
            version,
            limit: MAX_PAYLOAD,
            remaining_items: usize::MAX,
        }
    }
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        if self
            .bytes
            .len()
            .checked_add(bytes.len())
            .ok_or(Error::Size)?
            > self.limit
        {
            return Err(Error::Size);
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
    fn count(&mut self, n: usize, limit: usize) -> Result<()> {
        if n > limit {
            return Err(Error::Size);
        }
        self.remaining_items = self.remaining_items.checked_sub(n).ok_or(Error::Size)?;
        (n as u32).put(self)
    }
}
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    version: u16,
    remaining_items: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], version: u16) -> Self {
        Self {
            bytes,
            pos: 0,
            version,
            remaining_items: usize::MAX,
        }
    }
    fn raw(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::Size)?;
        let slice = self.bytes.get(self.pos..end).ok_or(Error::Truncated)?;
        self.pos = end;
        Ok(slice)
    }
    fn count(&mut self, limit: usize) -> Result<usize> {
        let n = u32::get(self)? as usize;
        if n > limit {
            return Err(Error::Size);
        }
        self.remaining_items = self.remaining_items.checked_sub(n).ok_or(Error::Size)?;
        Ok(n)
    }
    fn done(&self) -> bool {
        self.pos == self.bytes.len()
    }
}
pub(super) trait Wire: Sized {
    fn put(&self, w: &mut Writer) -> Result<()>;
    fn get(r: &mut Reader<'_>) -> Result<Self>;
}
macro_rules! number {
    ($t:ty) => {
        impl Wire for $t {
            fn put(&self, w: &mut Writer) -> Result<()> {
                w.raw(&self.to_le_bytes())
            }
            fn get(r: &mut Reader<'_>) -> Result<Self> {
                let b = r.raw(std::mem::size_of::<Self>())?;
                Ok(Self::from_le_bytes(
                    b.try_into().map_err(|_| Error::Truncated)?,
                ))
            }
        }
    };
}
number!(u8);
number!(u16);
number!(u32);
number!(u64);
number!(u128);
impl Wire for bool {
    fn put(&self, w: &mut Writer) -> Result<()> {
        u8::from(*self).put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        match u8::get(r)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Invalid),
        }
    }
}
impl Wire for String {
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.count(self.len(), MAX_STRING)?;
        w.raw(self.as_bytes())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        let n = r.count(MAX_STRING)?;
        String::from_utf8(r.raw(n)?.to_vec()).map_err(|_| Error::Invalid)
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.is_some().put(w)?;
        if let Some(v) = self {
            v.put(w)?
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        if bool::get(r)? {
            Ok(Some(T::get(r)?))
        } else {
            Ok(None)
        }
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.count(self.len(), MAX_ITEMS)?;
        for v in self {
            v.put(w)?
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        let n = r.count(MAX_ITEMS)?;
        let mut v = Vec::new();
        for _ in 0..n {
            v.push(T::get(r)?)
        }
        Ok(v)
    }
}
impl<T: Wire + Ord> Wire for BTreeSet<T> {
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.count(self.len(), MAX_ITEMS)?;
        for v in self {
            v.put(w)?
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        let n = r.count(MAX_ITEMS)?;
        let mut s = BTreeSet::new();
        for _ in 0..n {
            let v = T::get(r)?;
            if s.last().is_some_and(|x| x >= &v) {
                return Err(Error::NonCanonical);
            }
            s.insert(v);
        }
        Ok(s)
    }
}
impl<K: Wire + Ord, V: Wire> Wire for BTreeMap<K, V> {
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.count(self.len(), MAX_ITEMS)?;
        for (k, v) in self {
            k.put(w)?;
            v.put(w)?
        }
        Ok(())
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        let n = r.count(MAX_ITEMS)?;
        let mut m = BTreeMap::new();
        for _ in 0..n {
            let k = K::get(r)?;
            if m.last_key_value().is_some_and(|(x, _)| x >= &k) {
                return Err(Error::NonCanonical);
            }
            m.insert(k, V::get(r)?);
        }
        Ok(m)
    }
}
impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)?;
        self.1.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok((A::get(r)?, B::get(r)?))
    }
}
impl<A: Wire, B: Wire, C: Wire> Wire for (A, B, C) {
    fn put(&self, w: &mut Writer) -> Result<()> {
        self.0.put(w)?;
        self.1.put(w)?;
        self.2.put(w)
    }
    fn get(r: &mut Reader<'_>) -> Result<Self> {
        Ok((A::get(r)?, B::get(r)?, C::get(r)?))
    }
}
#[cfg(any(windows, target_os = "linux"))]
#[path = "save_hot.rs"]
pub(crate) mod hot;
#[path = "save_wire.rs"]
mod wire;
// FNV-1a is accidental corruption detection, not a MAC or security signature.
pub(crate) fn checksum(prefix: &[u8], payload: &[u8]) -> u64 {
    prefix
        .iter()
        .chain(payload)
        .fold(0xcbf29ce484222325u64, |h, &b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        })
}
#[cfg(any(windows, target_os = "linux"))]
const WAL_DECODE_ITEMS: usize = 2_000_000;

#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn encode_wal_record(
    record: &crate::simulation::WalRecord,
    limit: usize,
) -> Result<Vec<u8>> {
    let mut writer = Writer::new(9);
    writer.limit = limit;
    writer.remaining_items = WAL_DECODE_ITEMS;
    record.entry.put(&mut writer)?;
    record.money.put(&mut writer)?;
    record.goods.put(&mut writer)?;
    record.contracts.put(&mut writer)?;
    Ok(writer.bytes)
}

#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn decode_wal_record(bytes: &[u8]) -> Result<crate::simulation::WalRecord> {
    let mut reader = Reader::new(bytes, 9);
    reader.remaining_items = WAL_DECODE_ITEMS;
    let record = crate::simulation::WalRecord {
        entry: Wire::get(&mut reader)?,
        money: Wire::get(&mut reader)?,
        goods: Wire::get(&mut reader)?,
        contracts: Wire::get(&mut reader)?,
    };
    if !reader.done() {
        return Err(Error::Trailing);
    }
    Ok(record)
}
fn version(sim: &Simulation) -> u16 {
    if !sim.world().population().is_empty() {
        return 9;
    }
    let money = sim
        .money()
        .journal()
        .iter()
        .flat_map(|b| &b.entries)
        .flat_map(|e| &e.authorization.tx.legs);
    let goods = sim
        .goods()
        .journal()
        .iter()
        .flat_map(|b| &b.transactions)
        .flat_map(|t| &t.operations);
    if money
        .clone()
        .any(|leg| matches!(leg, crate::ledger::Leg::Enforced { .. }))
        || goods.clone().any(
            |op| matches!(op, crate::materials::Operation::Property(action) if action.rights_v8()),
        )
        || sim
            .contracts()
            .journal()
            .iter()
            .any(|e| e.command.action.rights_v8())
    {
        return 8;
    }
    if money.clone().any(crate::ledger::Leg::s6)
        || goods.clone().any(crate::materials::Operation::s6)
    {
        return 7;
    }
    if money.clone().any(crate::ledger::Leg::v6)
        || goods.clone().any(crate::materials::Operation::v6)
    {
        return 6;
    }
    if money.into_iter().any(crate::ledger::Leg::administrative)
        || goods.into_iter().any(crate::materials::Operation::s5)
    {
        return 5;
    }
    let mut version = 1;
    for entry in sim.journal() {
        if let crate::simulation::Economy::Independent(batch) = &entry.economy {
            if batch.has_secured_loan() {
                return 4;
            }
            version = version.max(2);
        }
        if !entry.watch_links.is_empty() {
            version = version.max(3);
        }
    }
    version
}
/// Serializes a consistent immutable owner. No writes or wall-clock data.
pub fn encode(sim: &Simulation) -> Result<Vec<u8>> {
    if sim.journal_base_revision().is_some() {
        return Err(Error::HistoryRequired);
    }
    sim.audit()?;
    let version = version(sim);
    let mut w = Writer::new(version);
    sim.checkpoint().put(&mut w)?;
    let payload = w.bytes;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&version.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    let schema = SCHEMA_BASE | u64::from(version);
    bytes.extend_from_slice(&schema.to_le_bytes());
    bytes.extend_from_slice(&sim.key().raw().to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    let digest = checksum(&bytes, &payload);
    bytes.extend_from_slice(&digest.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}
/// Verifies envelope, schema and bounds before decoding. expected world optional.
pub fn decode(bytes: &[u8], expected: Option<WorldKey>) -> Result<Simulation> {
    if bytes.len() > MAX_PAYLOAD + HEADER {
        return Err(Error::Size);
    }
    let mut r = Reader::new(bytes, 1);
    if r.raw(8)? != MAGIC {
        return Err(Error::Magic);
    }
    let stored_version = u16::get(&mut r)?;
    if !(1..=9).contains(&stored_version) || u16::get(&mut r)? != 0 {
        return Err(Error::Version);
    }
    let schema = SCHEMA_BASE | u64::from(stored_version);
    if u64::get(&mut r)? != schema {
        return Err(Error::Schema);
    }
    let key = WorldKey::new(u64::get(&mut r)?);
    if expected.is_some_and(|e| e != key) {
        return Err(Error::World);
    }
    let n = usize::try_from(u64::get(&mut r)?).map_err(|_| Error::Size)?;
    if n > MAX_PAYLOAD {
        return Err(Error::Size);
    }
    let wanted = u64::get(&mut r)?;
    let payload = r.raw(n)?;
    if !r.done() {
        return Err(Error::Trailing);
    }
    if checksum(&bytes[..HEADER - 8], payload) != wanted {
        return Err(Error::Checksum);
    }
    let mut body = Reader::new(payload, stored_version);
    let state = Checkpoint::get(&mut body)?;
    if !body.done() {
        return Err(Error::Trailing);
    }
    let sim = Simulation::restore(key, state)?;
    // Reject noncanonical owner ordering / alternate representations after normalizing.
    let mut canonical = Writer::new(stored_version);
    sim.checkpoint().put(&mut canonical)?;
    if canonical.bytes != payload || version(&sim) != stored_version {
        return Err(Error::NonCanonical);
    }
    Ok(sim)
}
/// Opt-in checkpoint timings, inclusive of validation and audit.
pub fn encode_profiled(sim: &Simulation, meter: &mut crate::profile::Profiler) -> Result<Vec<u8>> {
    let start = std::time::Instant::now();
    let result = encode(sim);
    meter.record(crate::profile::Phase::Encode, start.elapsed());
    result
}
pub fn decode_profiled(
    bytes: &[u8],
    expected: Option<WorldKey>,
    meter: &mut crate::profile::Profiler,
) -> Result<Simulation> {
    let start = std::time::Instant::now();
    let result = decode(bytes, expected);
    meter.record(crate::profile::Phase::Decode, start.elapsed());
    result
}
/// Never overwrites an existing file. Caller may retain old checkpoint. Not atomic publication.
pub fn save_new(sim: &Simulation, path: impl AsRef<Path>) -> Result<()> {
    let bytes = encode(sim)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}
pub fn load(path: impl AsRef<Path>, expected: Option<WorldKey>) -> Result<Simulation> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take((MAX_PAYLOAD + HEADER + 1) as u64)
        .read_to_end(&mut bytes)?;
    decode(&bytes, expected)
}
