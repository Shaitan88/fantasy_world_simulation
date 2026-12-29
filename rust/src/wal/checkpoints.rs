use super::*;
use history::{numbered_file, History};

const MARKER_MAGIC: &[u8; 8] = b"DWE2CKP1";
const MARKER_BYTES: usize = 48;

pub(super) fn publish_generation(
    dir: &Path,
    sim: &Simulation,
    history: &History,
) -> Result<PathBuf, Error> {
    let revision = sim_revision(sim);
    let snapshot = snapshot_path(dir, revision);
    let bytes = save::encode(sim)?;
    if snapshot.exists() {
        if read_snapshot(&snapshot)? != bytes {
            return Err(Error::CheckpointConflict);
        }
    } else {
        publish(&dir.join("checkpoint.tmp"), &snapshot, &bytes)?;
    }
    let marker = marker_path(dir, revision);
    let expected = reference(
        history.root,
        revision,
        history
            .chain_at(revision)
            .ok_or(Error::CheckpointConflict)?,
        save::checksum(&[], &bytes),
    );
    if marker.exists() {
        if read_ref(&marker).as_ref() != Some(&expected) {
            return Err(Error::CheckpointConflict);
        }
    } else {
        publish(&dir.join("checkpoint-ref.tmp"), &marker, &expected)?;
    }
    Ok(snapshot)
}

pub(super) fn recover_generation(
    dir: &Path,
    history: &History,
) -> Result<(Option<(u64, Simulation)>, u64), Error> {
    let mut generations = Vec::new();
    for file in fs::read_dir(dir)? {
        if let Some(revision) =
            numbered_file(&file?.file_name().to_string_lossy(), "checkpoint-", ".ref")
        {
            generations.push(revision);
        }
    }
    generations.sort_unstable_by(|a, b| b.cmp(a));
    let mut rejected = 0;
    for revision in generations {
        let marker = read_ref(&marker_path(dir, revision));
        let Some(marker) = marker.filter(|bytes| valid_identity(bytes, history.root, revision))
        else {
            rejected += 1;
            continue;
        };
        if revision > history.head() {
            return Err(Error::MissingHistory {
                checkpoint_revision: revision,
            });
        }
        let Some(chain) = history.chain_at(revision) else {
            rejected += 1;
            continue;
        };
        let Ok(bytes) = read_snapshot(&snapshot_path(dir, revision)) else {
            rejected += 1;
            continue;
        };
        if reference(history.root, revision, chain, save::checksum(&[], &bytes)) != marker {
            rejected += 1;
            continue;
        }
        let Ok(sim) = save::decode(&bytes, Some(crate::entity::WorldKey::new(history.world)))
        else {
            rejected += 1;
            continue;
        };
        if sim_revision(&sim) == revision {
            return Ok((Some((revision, sim)), rejected));
        }
        rejected += 1;
    }
    Ok((None, rejected))
}

pub(super) fn check_watermark(dir: &Path, history: &History) -> Result<(), Error> {
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let Some(revision) = numbered_file(&name.to_string_lossy(), "checkpoint-", ".ref") else {
            continue;
        };
        if revision > history.head()
            && read_ref(&marker_path(dir, revision))
                .is_some_and(|marker| valid_identity(&marker, history.root, revision))
        {
            return Err(Error::MissingHistory {
                checkpoint_revision: revision,
            });
        }
    }
    Ok(())
}

fn snapshot_path(dir: &Path, revision: u64) -> PathBuf {
    dir.join(format!("checkpoint-{revision:020}.snap"))
}

fn marker_path(dir: &Path, revision: u64) -> PathBuf {
    dir.join(format!("checkpoint-{revision:020}.ref"))
}

fn read_ref(path: &Path) -> Option<[u8; MARKER_BYTES]> {
    let mut file = File::open(path).ok()?;
    let mut marker = [0; MARKER_BYTES];
    file.read_exact(&mut marker).ok()?;
    (file.read(&mut [0]).ok()? == 0).then_some(marker)
}

fn reference(root: u64, revision: u64, chain: u64, snapshot_digest: u64) -> [u8; MARKER_BYTES] {
    let mut bytes = [0; MARKER_BYTES];
    bytes[..8].copy_from_slice(MARKER_MAGIC);
    bytes[8..16].copy_from_slice(&root.to_le_bytes());
    bytes[16..24].copy_from_slice(&revision.to_le_bytes());
    bytes[24..32].copy_from_slice(&chain.to_le_bytes());
    bytes[32..40].copy_from_slice(&snapshot_digest.to_le_bytes());
    let digest = save::checksum(&bytes[..40], &[]);
    bytes[40..].copy_from_slice(&digest.to_le_bytes());
    bytes
}

fn valid_identity(bytes: &[u8; MARKER_BYTES], root: u64, revision: u64) -> bool {
    &bytes[..8] == MARKER_MAGIC
        && bytes[8..16] == root.to_le_bytes()
        && bytes[16..24] == revision.to_le_bytes()
        && bytes[40..48] == save::checksum(&bytes[..40], &[]).to_le_bytes()
}
