use super::*;
use crate::simulation::{EconomicAction, Economy, Entry};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included};
use std::sync::OnceLock;

#[path = "cold_index.rs"]
mod cold_index;
pub(super) use cold_index::MAX_INDEX_BYTES;

const SEG_MAGIC: &[u8; 8] = b"DWE2SEG1";
const SEG_HEADER: usize = 48;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WalLocation {
    pub segment_start: u64,
    pub offset: u64,
}

struct Frame {
    location: WalLocation,
    encoded_len: u64,
    payload_digest: u64,
    chain: u64,
    receipt: OnceLock<Box<Receipt>>,
}

pub(super) struct History {
    pub root: u64,
    pub base: u64,
    pub world: u64,
    pub active: u64,
    pub end: u64,
    pub tail: u64,
    frames: BTreeMap<u64, Frame>,
    transactions: BTreeMap<TxId, u64>,
    base_receipts: OnceLock<Vec<Receipt>>,
}

impl History {
    pub fn from_base(sim: &Simulation, header: &[u8; LOG_HEADER]) -> Result<Self, Error> {
        let base = sim_revision(sim);
        let mut history = Self {
            root: save::checksum(&[], header),
            base,
            world: sim.key().raw(),
            active: base.checked_add(1).ok_or(Error::IncompatibleJournal)?,
            end: LOG_HEADER as u64,
            tail: 0,
            frames: BTreeMap::new(),
            transactions: BTreeMap::new(),
            base_receipts: OnceLock::new(),
        };
        for entry in sim.journal() {
            for id in transaction_ids(entry) {
                if history
                    .transactions
                    .insert(id, entry.receipt.revision)
                    .is_some()
                {
                    return Err(Error::IncompatibleJournal);
                }
            }
        }
        Ok(history)
    }

    pub fn scan(
        &mut self,
        dir: &Path,
        base: &Simulation,
        header: &[u8; LOG_HEADER],
    ) -> Result<(), Error> {
        let first = self.base + 1;
        let segments: Vec<_> = self
            .segment_starts(dir)?
            .into_iter()
            .filter(|&start| start >= self.active)
            .collect();
        if segments.first() != Some(&self.active) {
            return Err(Error::InvalidSegment {
                first_revision: self.active,
            });
        }
        for (index, start) in segments.iter().copied().enumerate() {
            let last = index + 1 == segments.len();
            if self.head().checked_add(1) != Some(start) {
                return Err(Error::InvalidSegment {
                    first_revision: start,
                });
            }
            let mut file = archive_reader(&self.path(dir, start))?;
            let physical_len = file.metadata()?.len();
            let header_len = if start == first {
                require_header(&mut file, header, Error::IncompatibleJournal)?;
                LOG_HEADER
            } else {
                let expected = segment_header(self, start);
                require_header(
                    &mut file,
                    &expected,
                    Error::InvalidSegment {
                        first_revision: start,
                    },
                )?;
                SEG_HEADER
            } as u64;
            let mut offset = header_len;
            while offset < physical_len {
                let revision = self.head().checked_add(1).ok_or(Error::InvalidSegment {
                    first_revision: start,
                })?;
                let Some(payload) = read_frame(
                    &mut file,
                    physical_len - offset,
                    offset,
                    self.world,
                    revision,
                )?
                else {
                    if !last {
                        return Err(Error::InvalidSegment {
                            first_revision: start,
                        });
                    }
                    break;
                };
                let record =
                    save::decode_wal_record(&payload).map_err(|_| Error::Corrupt { offset })?;
                if record.entry.receipt.revision != revision {
                    return Err(Error::ReplayMismatch { revision });
                }
                let ids = transaction_ids(&record.entry);
                if ids
                    .iter()
                    .any(|id| base.used_transaction(*id) || self.transactions.contains_key(id))
                {
                    return Err(Error::ReplayMismatch { revision });
                }
                let location = WalLocation {
                    segment_start: start,
                    offset,
                };
                self.insert(&record.entry, ids, location, &payload);
                offset += encoded_len(&payload);
            }
            if !last && offset == header_len {
                return Err(Error::InvalidSegment {
                    first_revision: start,
                });
            }
            if last {
                self.active = start;
                self.end = offset;
                self.tail = physical_len - offset;
            }
        }
        Ok(())
    }

    fn segment_starts(&self, dir: &Path) -> Result<Vec<u64>, Error> {
        let first = self.base + 1;
        let mut segments = vec![first];
        for entry in fs::read_dir(dir)? {
            if let Some(start) =
                numbered_file(&entry?.file_name().to_string_lossy(), "wal-", ".seg")
            {
                if start <= first {
                    return Err(Error::InvalidSegment {
                        first_revision: start,
                    });
                }
                segments.push(start);
            }
        }
        segments.sort_unstable();
        Ok(segments)
    }

    pub fn path(&self, dir: &Path, start: u64) -> PathBuf {
        if self.base.checked_add(1) == Some(start) {
            dir.join("wal.log")
        } else {
            dir.join(format!("wal-{start:020}.seg"))
        }
    }

    pub fn head(&self) -> u64 {
        self.frames
            .last_key_value()
            .map_or(self.base, |(&revision, _)| revision)
    }

    pub fn matches_history(&self, other: &Self) -> bool {
        self.root == other.root
            && self.head() == other.head()
            && self.chain_at(self.head()) == other.chain_at(other.head())
    }

    pub fn chain_at(&self, revision: u64) -> Option<u64> {
        if revision == self.base {
            return Some(self.root);
        }
        self.frames.get(&revision).map(|row| row.chain)
    }

    pub fn location(&self, revision: u64) -> Option<WalLocation> {
        self.frames.get(&revision).map(|row| row.location)
    }

    pub fn revision_for_tx(&self, id: TxId) -> Option<u64> {
        self.transactions.get(&id).copied()
    }

    pub fn all_transactions_known(&self, sim: &Simulation) -> bool {
        self.transactions.keys().all(|id| sim.used_transaction(*id))
    }

    pub fn historical_receipt(&self, dir: &Path, revision: u64) -> Result<Option<&Receipt>, Error> {
        if let Some(frame) = self.frames.get(&revision) {
            if frame.receipt.get().is_none() {
                let mut file = archive_reader(&self.path(dir, frame.location.segment_start))?;
                file.seek(SeekFrom::Start(frame.location.offset))?;
                let payload = self.read_indexed(&mut file, revision, frame)?;
                let record = save::decode_wal_record(&payload)?;
                if record.entry.receipt.revision != revision {
                    return Err(Error::ReplayMismatch { revision });
                }
                let _ = frame.receipt.set(Box::new(record.entry.receipt));
            }
            return Ok(frame.receipt.get().map(Box::as_ref));
        }
        if revision != 0 && revision <= self.base {
            if self.base_receipts.get().is_none() {
                let bytes = read_snapshot(&dir.join("base.snap"))?;
                let sim = save::decode(&bytes, Some(crate::entity::WorldKey::new(self.world)))?;
                if self.root != save::checksum(&[], &log_header(&sim, &bytes)) {
                    return Err(Error::IncompatibleJournal);
                }
                let _ = self
                    .base_receipts
                    .set(sim.journal().iter().map(|e| e.receipt.clone()).collect());
            }
            let index = usize::try_from(revision - 1).map_err(|_| Error::IncompatibleJournal)?;
            return Ok(self.base_receipts.get().and_then(|rows| rows.get(index)));
        }
        Ok(None)
    }

    pub fn append(&mut self, entry: &Entry, frame: &[u8]) {
        let location = WalLocation {
            segment_start: self.active,
            offset: self.end,
        };
        let payload = &frame[FRAME_HEADER..frame.len() - FRAME_END.len()];
        self.insert(entry, transaction_ids(entry), location, payload);
        self.end += frame.len() as u64;
    }

    fn insert(
        &mut self,
        entry: &Entry,
        ids: BTreeSet<TxId>,
        location: WalLocation,
        payload: &[u8],
    ) {
        let revision = entry.receipt.revision;
        let prior = self.chain_at(self.head()).expect("validated history head");
        for id in ids {
            let old = self.transactions.insert(id, revision);
            debug_assert!(old.is_none());
        }
        self.frames.insert(
            revision,
            Frame {
                location,
                encoded_len: encoded_len(payload),
                payload_digest: save::checksum(&[], payload),
                chain: save::checksum(&prior.to_le_bytes(), payload),
                receipt: OnceLock::new(),
            },
        );
    }

    fn read_indexed(&self, file: &mut File, revision: u64, row: &Frame) -> Result<Vec<u8>, Error> {
        let payload = read_frame(
            file,
            row.encoded_len,
            row.location.offset,
            self.world,
            revision,
        )?
        .ok_or(Error::ReplayMismatch { revision })?;
        if save::checksum(&[], &payload) != row.payload_digest {
            return Err(Error::ReplayMismatch { revision });
        }
        Ok(payload)
    }

    pub fn next_segment(
        &self,
        dir: &Path,
    ) -> Result<Option<(u64, PathBuf, [u8; SEG_HEADER])>, Error> {
        if self.head() < self.active {
            return Ok(None);
        }
        let start = self.head().checked_add(1).ok_or(Error::InvalidSegment {
            first_revision: self.active,
        })?;
        let path = self.path(dir, start);
        if path.exists() {
            return Err(Error::InvalidSegment {
                first_revision: start,
            });
        }
        Ok(Some((start, path, segment_header(self, start))))
    }

    pub fn replay(&self, dir: &Path, sim: &mut Simulation) -> Result<u64, Error> {
        self.replay_through(dir, sim, self.head())
    }

    pub fn replay_through(&self, dir: &Path, sim: &mut Simulation, end: u64) -> Result<u64, Error> {
        let start = sim_revision(sim);
        if end < start || end > self.head() {
            return Err(Error::ReplayMismatch { revision: end });
        }
        let mut segment = None::<(u64, File)>;
        let mut replayed = 0;
        for (&revision, row) in self.frames.range((Excluded(start), Included(end))) {
            if !matches!(&segment, Some((start, _)) if *start == row.location.segment_start) {
                segment = Some((
                    row.location.segment_start,
                    archive_reader(&self.path(dir, row.location.segment_start))?,
                ));
            }
            let (_, file) = segment.as_mut().expect("opened replay segment");
            file.seek(SeekFrom::Start(row.location.offset))?;
            let payload = self.read_indexed(file, revision, row)?;
            let record = save::decode_wal_record(&payload)
                .map_err(|_| Error::ReplayMismatch { revision })?;
            let prepared = sim
                .prepare_wal_replay(&record.entry)
                .map_err(|_| Error::ReplayMismatch { revision })?;
            sim.validate_commit(&prepared)
                .map_err(|_| Error::ReplayMismatch { revision })?;
            if save::encode_wal_record(&prepared.wal_record(), MAX_FRAME_PAYLOAD)? != payload {
                return Err(Error::ReplayMismatch { revision });
            }
            sim.apply_commit(prepared);
            replayed += 1;
        }
        Ok(replayed)
    }

    pub fn verify_prepared(&self, dir: &Path, prepared: &Prepared) -> Result<(), Error> {
        let record = prepared.wal_record();
        let revision = record.entry.receipt.revision;
        let mismatch = Error::ReplayMismatch { revision };
        let row = self.frames.get(&revision).ok_or(mismatch)?;
        let mut file = archive_reader(&self.path(dir, row.location.segment_start))?;
        file.seek(SeekFrom::Start(row.location.offset))?;
        let payload = self.read_indexed(&mut file, revision, row)?;
        if save::encode_wal_record(&record, MAX_FRAME_PAYLOAD)? != payload {
            return Err(Error::ReplayMismatch { revision });
        }
        Ok(())
    }
}

fn transaction_ids(entry: &Entry) -> BTreeSet<TxId> {
    let mut ids = BTreeSet::from([entry.receipt.id]);
    if let Economy::Independent(batch) = &entry.economy {
        for (_, action) in batch.operations() {
            ids.insert(action.identity().0);
            if let EconomicAction::SecuredLoan(bundle) = action {
                ids.insert(bundle.pledge_id);
            }
        }
    }
    ids
}

fn encoded_len(payload: &[u8]) -> u64 {
    (FRAME_HEADER + FRAME_END.len() + payload.len()) as u64
}

pub(super) fn numbered_file(name: &str, prefix: &str, suffix: &str) -> Option<u64> {
    let decimal = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
    if decimal.len() != 20 || !decimal.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    decimal.parse().ok()
}

fn require_header(file: &mut File, expected: &[u8], bad: Error) -> Result<(), Error> {
    let mut header = vec![0; expected.len()];
    match file.read_exact(&mut header) {
        Ok(()) if header == expected => Ok(()),
        Ok(()) => Err(bad),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Err(bad),
        Err(error) => Err(error.into()),
    }
}

fn segment_header(history: &History, start: u64) -> [u8; SEG_HEADER] {
    let prior = history
        .chain_at(history.head())
        .expect("validated history head");
    segment_header_at(history, start, prior)
}

fn segment_header_at(history: &History, start: u64, chain: u64) -> [u8; SEG_HEADER] {
    let mut header = [0; SEG_HEADER];
    header[..8].copy_from_slice(SEG_MAGIC);
    header[8..16].copy_from_slice(&history.world.to_le_bytes());
    header[16..24].copy_from_slice(&history.root.to_le_bytes());
    header[24..32].copy_from_slice(&start.to_le_bytes());
    header[32..40].copy_from_slice(&chain.to_le_bytes());
    let digest = save::checksum(&header[..40], &[]);
    header[40..].copy_from_slice(&digest.to_le_bytes());
    header
}
