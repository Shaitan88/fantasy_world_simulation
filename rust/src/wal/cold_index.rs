use super::*;

const MAGIC: &[u8; 8] = b"DWE2IDX1";
pub(in crate::wal) const MAX_INDEX_BYTES: usize = 128 * 1024 * 1024;
const HEADER: usize = 56;
const FRAME_BYTES: usize = 48;
const TX_BYTES: usize = 24;

impl History {
    pub fn encode_prefix(&self) -> Result<Vec<u8>, Error> {
        let written = index_len(self.frames.len(), self.transactions.len())?;
        let cut = self.head();
        if cut.checked_add(1) != Some(self.active) {
            return Err(Error::CheckpointConflict);
        }
        let mut bytes = Vec::with_capacity(written);
        bytes.extend_from_slice(MAGIC);
        for n in [
            self.root,
            self.base,
            cut,
            self.active,
            self.frames.len() as u64,
            self.transactions.len() as u64,
        ] {
            bytes.extend_from_slice(&n.to_le_bytes());
        }
        for (&revision, row) in &self.frames {
            for n in [
                revision,
                row.location.segment_start,
                row.location.offset,
                row.encoded_len,
                row.payload_digest,
                row.chain,
            ] {
                bytes.extend_from_slice(&n.to_le_bytes());
            }
        }
        for (&id, &revision) in &self.transactions {
            for n in [id.source, id.serial, revision] {
                bytes.extend_from_slice(&n.to_le_bytes());
            }
        }
        Ok(bytes)
    }

    pub fn decode_prefix(&self, bytes: &[u8], cut: u64) -> Result<Self, Error> {
        if bytes.len() < HEADER || bytes.len() > MAX_INDEX_BYTES || &bytes[..8] != MAGIC {
            return Err(Error::CheckpointConflict);
        }
        let mut words = bytes[8..].chunks_exact(8);
        let mut word = || {
            words
                .next()
                .map(|x| u64::from_le_bytes(x.try_into().expect("fixed word")))
                .ok_or(Error::CheckpointConflict)
        };
        let root = word()?;
        let base = word()?;
        let stored_cut = word()?;
        let active = word()?;
        let frames = usize::try_from(word()?).map_err(|_| Error::CheckpointConflict)?;
        let ids = usize::try_from(word()?).map_err(|_| Error::CheckpointConflict)?;
        if root != self.root
            || base != self.base
            || stored_cut != cut
            || cut.checked_sub(base) != Some(frames as u64)
            || cut.checked_add(1) != Some(active)
            || index_len(frames, ids)? != bytes.len()
        {
            return Err(Error::CheckpointConflict);
        }
        let mut index = Self {
            root,
            base,
            world: self.world,
            active,
            end: 0,
            tail: 0,
            frames: BTreeMap::new(),
            transactions: BTreeMap::new(),
            base_receipts: OnceLock::new(),
        };
        for revision in 0..frames {
            if Some(word()?) != base.checked_add(revision as u64 + 1) {
                return Err(Error::CheckpointConflict);
            }
            let row = Frame {
                location: WalLocation {
                    segment_start: word()?,
                    offset: word()?,
                },
                encoded_len: word()?,
                payload_digest: word()?,
                chain: word()?,
                receipt: OnceLock::new(),
            };
            if row.encoded_len <= encoded_len(&[])
                || row.encoded_len > encoded_len(&[]) + MAX_FRAME_PAYLOAD as u64
            {
                return Err(Error::CheckpointConflict);
            }
            index.frames.insert(base + revision as u64 + 1, row);
        }
        let mut previous = None;
        for _ in 0..ids {
            let id = TxId {
                source: word()?,
                serial: word()?,
            };
            let revision = word()?;
            if id.source == 0
                || id.serial == 0
                || revision == 0
                || revision > cut
                || previous.is_some_and(|p| p >= id)
            {
                return Err(Error::CheckpointConflict);
            }
            index.transactions.insert(id, revision);
            previous = Some(id);
        }
        if self
            .transactions
            .iter()
            .any(|(id, rev)| index.transactions.get(id) != Some(rev))
        {
            return Err(Error::CheckpointConflict);
        }
        Ok(index)
    }

    /// Check the sealed boundaries against file headers and lengths, without reading payloads.
    pub fn verify_prefix(&self, dir: &Path, base_header: &[u8; LOG_HEADER]) -> Result<u64, Error> {
        let first = self.base + 1;
        let starts = self.segment_starts(dir)?;
        if !starts.contains(&self.active) {
            return Err(Error::InvalidSegment {
                first_revision: self.active,
            });
        }
        let mut archived = starts.into_iter().take_while(|&s| s < self.active);
        let mut current = None::<(u64, u64, u64)>;
        let mut skipped = 0u64;
        for (&revision, frame) in &self.frames {
            let start = frame.location.segment_start;
            if !matches!(current, Some((s, _, _)) if s == start) {
                check_boundary(current)?;
                if Some(start) != archived.next() || start != revision {
                    return Err(Error::InvalidSegment {
                        first_revision: start,
                    });
                }
                let mut file = archive_reader(&self.path(dir, start))?;
                let header_bytes = if start == first {
                    require_header(&mut file, base_header, Error::IncompatibleJournal)?;
                    LOG_HEADER
                } else {
                    let prior = self.chain_at(start - 1).ok_or(Error::CheckpointConflict)?;
                    require_header(
                        &mut file,
                        &segment_header_at(self, start, prior),
                        Error::InvalidSegment {
                            first_revision: start,
                        },
                    )?;
                    SEG_HEADER
                };
                current = Some((start, header_bytes as u64, file.metadata()?.len()));
            }
            let (_, end, _) = current.as_mut().expect("verified segment header");
            if frame.location.offset != *end {
                return Err(Error::InvalidSegment {
                    first_revision: start,
                });
            }
            *end = end
                .checked_add(frame.encoded_len)
                .ok_or(Error::CheckpointConflict)?;
            skipped = skipped
                .checked_add(frame.encoded_len)
                .ok_or(Error::CheckpointConflict)?;
        }
        check_boundary(current)?;
        if let Some(start) = archived.next() {
            return Err(Error::InvalidSegment {
                first_revision: start,
            });
        }
        Ok(skipped)
    }
}

fn check_boundary(current: Option<(u64, u64, u64)>) -> Result<(), Error> {
    if let Some((start, end, len)) = current {
        if end != len {
            return Err(Error::InvalidSegment {
                first_revision: start,
            });
        }
    }
    Ok(())
}

fn index_len(frames: usize, ids: usize) -> Result<usize, Error> {
    frames
        .checked_mul(FRAME_BYTES)
        .and_then(|frames| frames.checked_add(ids.checked_mul(TX_BYTES)?))
        .and_then(|body| body.checked_add(HEADER))
        .filter(|&len| len <= MAX_INDEX_BYTES)
        .ok_or(Error::CheckpointConflict)
}
