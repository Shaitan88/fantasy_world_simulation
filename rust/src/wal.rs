//! Windows single-writer journal. A receipt is returned only after the frame is synced.
//! An I/O error is ambiguous; drop the writer and reopen to determine what survived.
use crate::composite::{CompositePlan, ExecuteError};
use crate::ledger::TxId;
use crate::save;
use crate::simulation::{self, Mode, Plan, Prepared, Receipt, Simulation};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

mod checkpoints;
mod history;
mod hot;
use history::History;
pub use history::WalLocation;

const SEGMENT_TARGET_BYTES: u64 = 8 * 1024 * 1024;
const LOG_MAGIC: &[u8; 8] = b"DWE2WAL1";
const FRAME_MAGIC: &[u8; 8] = b"DWE2REC1";
const FRAME_END: &[u8; 8] = b"DWE2END1";
const LOG_HEADER: usize = 40;
const FRAME_HEADER: usize = 44;
pub const MAX_FRAME_PAYLOAD: usize = 16 * 1024 * 1024;
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Save(save::Error),
    State(simulation::Error),
    Plan(ExecuteError),
    IncompatibleJournal,
    InvalidSegment { first_revision: u64 },
    MissingHistory { checkpoint_revision: u64 },
    Corrupt { offset: u64 },
    ReplayMismatch { revision: u64 },
    RecoveryRequired,
    CheckpointConflict,
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}
impl From<save::Error> for Error {
    fn from(value: save::Error) -> Self {
        Self::Save(value)
    }
}
impl From<simulation::Error> for Error {
    fn from(value: simulation::Error) -> Self {
        Self::State(value)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Recovery {
    pub replayed: u64,
    pub discarded_tail_bytes: u64,
    pub checkpoint_revision: Option<u64>,
    pub rejected_checkpoints: u64,
    pub hot_checkpoint: bool,
    pub skipped_archive_frames: u64,
    pub skipped_archive_bytes: u64,
}

/// Owns the sole writable Simulation and an OS-released exclusive file lock.
pub struct DurableSimulation {
    sim: Simulation,
    journal: File,
    history: History,
    dir: PathBuf,
    poisoned: bool,
    _lock: File,
}

impl DurableSimulation {
    /// Initializes a new directory. Existing data are never overwritten.
    pub fn create(path: impl AsRef<Path>, sim: Simulation) -> Result<Self, Error> {
        let base = save::encode(&sim)?;
        let dir = path.as_ref().to_path_buf();
        fs::create_dir(&dir)?;
        let lock = acquire(&dir)?;
        publish(&dir.join("base.tmp"), &dir.join("base.snap"), &base)?;
        let mut journal = journal_options()
            .create_new(true)
            .open(dir.join("wal.log"))?;
        let header = log_header(&sim, &base);
        let history = History::from_base(&sim, &header)?;
        journal.write_all(&header)?;
        journal.sync_all()?;
        Ok(Self {
            sim,
            journal,
            history,
            dir,
            poisoned: false,
            _lock: lock,
        })
    }

    /// Replays complete frames and repairs a verified, incomplete EOF tail.
    /// A complete bad frame fails recovery and leaves the journal untouched.
    pub fn open(path: impl AsRef<Path>) -> Result<(Self, Recovery), Error> {
        let dir = path.as_ref().to_path_buf();
        let lock = acquire(&dir)?;
        let bytes = read_snapshot(&dir.join("base.snap"))?;
        let base = save::decode(&bytes, None)?;
        let header = log_header(&base, &bytes);
        let root = History::from_base(&base, &header)?;
        let (compact, rejected_hot) = hot::recover(&dir, &root, &header)?;
        let mut recovery = Recovery {
            rejected_checkpoints: rejected_hot,
            ..Recovery::default()
        };
        let (mut history, mut sim) = if let Some(mut found) = compact {
            found.history.scan(&dir, &base, &header)?;
            checkpoints::check_watermark(&dir, &found.history)?;
            recovery.checkpoint_revision = Some(found.revision);
            recovery.hot_checkpoint = true;
            recovery.skipped_archive_frames = found.revision - base.revision();
            recovery.skipped_archive_bytes = found.skipped_bytes;
            (found.history, found.sim)
        } else {
            let mut history = root;
            history.scan(&dir, &base, &header)?;
            let (generation, rejected) = checkpoints::recover_generation(&dir, &history)?;
            recovery.rejected_checkpoints += rejected;
            let sim = match generation {
                Some((revision, sim)) => {
                    recovery.checkpoint_revision = Some(revision);
                    sim
                }
                None => base,
            };
            (history, sim)
        };
        hot::check_watermark(&dir, &history)?;
        let replayed = history.replay(&dir, &mut sim)?;
        sim.audit()?;
        let mut journal = journal_options().open(history.path(&dir, history.active))?;
        let discarded_tail_bytes = history.tail;
        if discarded_tail_bytes != 0 {
            journal.set_len(history.end)?;
            journal.sync_all()?;
            history.tail = 0;
        }
        journal.seek(SeekFrom::Start(history.end))?;
        recovery.replayed = replayed;
        recovery.discarded_tail_bytes = discarded_tail_bytes;
        Ok((
            Self {
                sim,
                journal,
                history,
                dir,
                poisoned: false,
                _lock: lock,
            },
            recovery,
        ))
    }

    /// Read the current in-memory state. After an ambiguous I/O failure, reopen
    /// before treating it as the durable head.
    pub fn simulation(&self) -> &Simulation {
        &self.sim
    }

    /// Includes child TxIds of composite receipts.
    pub fn receipt(&self, id: TxId) -> Option<&Receipt> {
        self.receipt_at_revision(self.history.revision_for_tx(id)?)
    }

    pub fn receipt_at_revision(&self, revision: u64) -> Option<&Receipt> {
        self.read_receipt_at_revision(revision).ok().flatten()
    }

    /// Check the frame checksum and decode a historical receipt on demand.
    pub fn read_receipt_at_revision(&self, revision: u64) -> Result<Option<&Receipt>, Error> {
        if let Some(entry) = self.sim.entry_at_revision(revision) {
            return Ok(Some(&entry.receipt));
        }
        self.history.historical_receipt(&self.dir, revision)
    }

    pub fn location_at_revision(&self, revision: u64) -> Option<WalLocation> {
        self.history.location(revision)
    }

    pub fn location_for_tx(&self, id: TxId) -> Option<WalLocation> {
        self.location_at_revision(self.history.revision_for_tx(id)?)
    }

    pub fn execute(&mut self, mode: Mode, plan: Plan) -> Result<Receipt, Error> {
        self.ensure_writable()?;
        let prepared = self.sim.prepare(self.sim.basis(), mode, plan)?;
        self.commit(prepared)
    }

    pub fn execute_composite(&mut self, mode: Mode, plan: CompositePlan) -> Result<Receipt, Error> {
        self.ensure_writable()?;
        let prepared = self
            .sim
            .prepare_composite(self.sim.basis(), mode, plan)
            .map_err(Error::Plan)?;
        self.commit(prepared)
    }

    pub fn commit(&mut self, prepared: Prepared) -> Result<Receipt, Error> {
        self.commit_with(
            prepared,
            |journal, frame| {
                journal.write_all(frame)?;
                journal.sync_all()
            },
            || {},
        )
    }

    fn commit_with(
        &mut self,
        prepared: Prepared,
        append_sync: impl FnOnce(&mut File, &[u8]) -> io::Result<()>,
        after_sync: impl FnOnce(),
    ) -> Result<Receipt, Error> {
        self.ensure_writable()?;
        self.sim.validate_commit(&prepared)?;
        let record = prepared.wal_record();
        let frame = encode_frame(self.sim.key().raw(), &record)?;
        if self.history.end.saturating_add(frame.len() as u64) > SEGMENT_TARGET_BYTES {
            self.rotate_segment()?;
        }
        // Keep this set across unwinding or ambiguous I/O. Only recovery can
        // distinguish an absent, partial or complete unacknowledged frame.
        self.poisoned = true;
        append_sync(&mut self.journal, &frame)?;
        after_sync();
        let receipt = self.sim.apply_commit(prepared);
        debug_assert_eq!(receipt, record.entry.receipt);
        self.history.append(&record.entry, &frame);
        self.poisoned = false;
        Ok(receipt)
    }

    /// Publish an empty next segment through a synced temporary header.
    /// Calling this with an empty current segment is idempotent.
    pub fn rotate_segment(&mut self) -> Result<bool, Error> {
        self.rotate_with(publish)
    }

    fn rotate_with(
        &mut self,
        publish_segment: impl FnOnce(&Path, &Path, &[u8]) -> io::Result<()>,
    ) -> Result<bool, Error> {
        self.ensure_writable()?;
        let Some((start, path, header)) = self.history.next_segment(&self.dir)? else {
            return Ok(false);
        };
        self.poisoned = true;
        publish_segment(&self.dir.join("wal-next.tmp"), &path, &header)?;
        let mut journal = journal_options().open(path)?;
        journal.seek(SeekFrom::Start(header.len() as u64))?;
        self.journal = journal;
        self.history.active = start;
        self.history.end = header.len() as u64;
        self.poisoned = false;
        Ok(true)
    }

    /// Publish a snapshot, then a separate marker binding it to verified WAL history.
    pub fn publish_checkpoint(&self) -> Result<PathBuf, Error> {
        self.ensure_writable()?;
        checkpoints::publish_generation(&self.dir, &self.sim, &self.history)
    }

    /// Seal the covered WAL and publish owner state and its archive index.
    /// The new journal floor takes effect on the next open.
    pub fn publish_hot_checkpoint(&mut self) -> Result<PathBuf, Error> {
        self.ensure_writable()?;
        self.rotate_segment()?;
        hot::publish_generation(&self.dir, &self.sim, &self.history)
    }

    /// Replay and verify the complete archive and produce a portable full snapshot.
    pub fn export_snapshot(&self) -> Result<Vec<u8>, Error> {
        save::encode(&self.verified_archive()?).map_err(Into::into)
    }

    /// Check all archived frame bodies and compare replayed state with the head.
    pub fn verify_archive(&self) -> Result<(), Error> {
        self.verified_archive().map(|_| ())
    }

    fn verified_archive(&self) -> Result<Simulation, Error> {
        self.ensure_writable()?;
        let bytes = read_snapshot(&self.dir.join("base.snap"))?;
        let mut state = save::decode(&bytes, None)?;
        let header = log_header(&state, &bytes);
        let mut history = History::from_base(&state, &header)?;
        history.scan(&self.dir, &state, &header)?;
        if history.tail != 0 || !history.matches_history(&self.history) {
            return Err(Error::ReplayMismatch {
                revision: history.head(),
            });
        }
        history.replay(&self.dir, &mut state)?;
        if save::hot::encode(&state)? != save::hot::encode(&self.sim)? {
            return Err(Error::ReplayMismatch {
                revision: state.revision(),
            });
        }
        Ok(state)
    }

    pub(crate) fn ensure_writable(&self) -> Result<(), Error> {
        if self.poisoned {
            Err(Error::RecoveryRequired)
        } else {
            Ok(())
        }
    }
}

fn acquire(dir: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dir.join("writer.lock"))
}

fn journal_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true).share_mode(1);
    options
}

fn archive_reader(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).share_mode(1 | 2).open(path)
}

fn publish(temp: &Path, final_path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, final_path)
}

fn read_snapshot(path: &Path) -> Result<Vec<u8>, Error> {
    read_bounded(path, save::MAX_PAYLOAD + 44)
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, Error> {
    let limit = limit as u64;
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(save::Error::Size.into());
    }
    Ok(bytes)
}

fn sim_revision(sim: &Simulation) -> u64 {
    sim.revision()
}

fn log_header(sim: &Simulation, base: &[u8]) -> [u8; LOG_HEADER] {
    let mut header = [0; LOG_HEADER];
    header[..8].copy_from_slice(LOG_MAGIC);
    header[8..16].copy_from_slice(&sim.key().raw().to_le_bytes());
    header[16..24].copy_from_slice(&sim_revision(sim).to_le_bytes());
    header[24..32].copy_from_slice(&save::checksum(&[], base).to_le_bytes());
    let digest = save::checksum(&header[..32], &[]);
    header[32..].copy_from_slice(&digest.to_le_bytes());
    header
}

fn frame_prefix(world: u64, revision: u64) -> [u8; 24] {
    let mut prefix = [0; 24];
    prefix[..8].copy_from_slice(FRAME_MAGIC);
    prefix[8..16].copy_from_slice(&world.to_le_bytes());
    prefix[16..].copy_from_slice(&revision.to_le_bytes());
    prefix
}

fn encode_frame(world: u64, record: &simulation::WalRecord) -> Result<Vec<u8>, Error> {
    let payload = save::encode_wal_record(record, MAX_FRAME_PAYLOAD)?;
    let len = u32::try_from(payload.len()).map_err(|_| save::Error::Size)?;
    let mut frame = Vec::with_capacity(FRAME_HEADER + payload.len() + FRAME_END.len());
    frame.extend_from_slice(&frame_prefix(world, record.entry.receipt.revision));
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&save::checksum(&[], &payload).to_le_bytes());
    let digest = save::checksum(&frame, &[]);
    frame.extend_from_slice(&digest.to_le_bytes());
    frame.extend_from_slice(&payload);
    frame.extend_from_slice(FRAME_END);
    Ok(frame)
}

fn read_frame(
    journal: &mut File,
    remaining: u64,
    offset: u64,
    world: u64,
    revision: u64,
) -> Result<Option<Vec<u8>>, Error> {
    let bad = || Error::Corrupt { offset };
    let mut header = [0; FRAME_HEADER];
    let read = remaining.min(FRAME_HEADER as u64) as usize;
    journal.read_exact(&mut header[..read])?;
    let prefix = frame_prefix(world, revision);
    let known = read.min(prefix.len());
    if header[..known] != prefix[..known] {
        return Err(bad());
    }
    if read < FRAME_HEADER {
        return Ok(None);
    }
    let digest = u64::from_le_bytes(header[36..44].try_into().unwrap());
    if save::checksum(&header[..36], &[]) != digest {
        return Err(bad());
    }
    let size = u32::from_le_bytes(header[24..28].try_into().unwrap()) as usize;
    if size == 0 || size > MAX_FRAME_PAYLOAD {
        return Err(bad());
    }
    let after_header = remaining - FRAME_HEADER as u64;
    if after_header < size as u64 {
        return Ok(None);
    }
    let mut payload = vec![0; size];
    journal.read_exact(&mut payload)?;
    let wanted = u64::from_le_bytes(header[28..36].try_into().unwrap());
    if save::checksum(&[], &payload) != wanted {
        return Err(bad());
    }
    let mut footer = [0; 8];
    let read = (after_header - size as u64).min(footer.len() as u64) as usize;
    journal.read_exact(&mut footer[..read])?;
    if footer[..read] != FRAME_END[..read] {
        return Err(bad());
    }
    Ok((read == footer.len()).then_some(payload))
}
