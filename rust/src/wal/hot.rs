use super::*;
use history::{numbered_file, History, MAX_INDEX_BYTES};

const MAGIC: &[u8; 8] = b"DWE2HCP1";
const MARKER_BYTES: usize = 56;

pub(super) struct Generation {
    pub sim: Simulation,
    pub history: History,
    pub revision: u64,
    pub skipped_bytes: u64,
}

pub(super) fn publish_generation(
    dir: &Path,
    sim: &Simulation,
    history: &History,
) -> Result<PathBuf, Error> {
    let revision = sim_revision(sim);
    let state_path = generation_file(dir, revision, "state");
    let index_path = generation_file(dir, revision, "index");
    let marker_path = generation_file(dir, revision, "ref");
    let state = save::hot::encode(sim)?;
    let index = history.encode_prefix()?;
    let reference = marker(
        history.root,
        revision,
        history
            .chain_at(revision)
            .ok_or(Error::CheckpointConflict)?,
        &state,
        &index,
    );
    publish_exact(
        &dir.join("hot-state.tmp"),
        &state_path,
        &state,
        save::MAX_PAYLOAD + 44,
    )?;
    publish_exact(
        &dir.join("hot-index.tmp"),
        &index_path,
        &index,
        MAX_INDEX_BYTES,
    )?;
    publish_exact(
        &dir.join("hot-ref.tmp"),
        &marker_path,
        &reference,
        MARKER_BYTES,
    )?;
    Ok(state_path)
}

pub(super) fn recover(
    dir: &Path,
    root: &History,
    base_header: &[u8; LOG_HEADER],
    mut timings: Option<&mut OpenTimings>,
) -> Result<(Option<Generation>, u64), Error> {
    let mut revisions = marker_revisions(dir)?;
    revisions.sort_unstable_by(|a, b| b.cmp(a));
    let mut rejected = 0;
    for revision in revisions {
        let mut clock = timings.as_ref().map(|_| WallClock::now());
        let Some(reference) = read_marker(dir, root.root, revision) else {
            rejected += 1;
            continue;
        };
        let Ok(state) = read_snapshot(&generation_file(dir, revision, "state")) else {
            rejected += 1;
            continue;
        };
        let Ok(index) = read_bounded(&generation_file(dir, revision, "index"), MAX_INDEX_BYTES)
        else {
            rejected += 1;
            continue;
        };
        let Ok(history) = root.decode_prefix(&index, revision) else {
            rejected += 1;
            continue;
        };
        if marker(
            root.root,
            revision,
            history
                .chain_at(revision)
                .ok_or(Error::CheckpointConflict)?,
            &state,
            &index,
        ) != reference
        {
            rejected += 1;
            continue;
        }
        lap(
            &mut clock,
            timings
                .as_deref_mut()
                .map(|t| &mut t.hot_index_and_checksum),
        );
        let decoded = save::hot::decode(&state, crate::entity::WorldKey::new(root.world));
        lap(
            &mut clock,
            timings.as_deref_mut().map(|t| &mut t.hot_state_decode),
        );
        let Ok(sim) = decoded else {
            rejected += 1;
            continue;
        };
        if sim_revision(&sim) != revision || !history.all_transactions_known(&sim) {
            rejected += 1;
            continue;
        }
        let skipped_bytes = history.verify_prefix(dir, base_header)?;
        lap(
            &mut clock,
            timings
                .as_deref_mut()
                .map(|t| &mut t.hot_archive_boundaries),
        );
        return Ok((
            Some(Generation {
                sim,
                history,
                revision,
                skipped_bytes,
            }),
            rejected,
        ));
    }
    Ok((None, rejected))
}

pub(super) fn check_watermark(dir: &Path, history: &History) -> Result<(), Error> {
    for revision in marker_revisions(dir)? {
        if revision > history.head() && read_marker(dir, history.root, revision).is_some() {
            return Err(Error::MissingHistory {
                checkpoint_revision: revision,
            });
        }
    }
    Ok(())
}

fn marker_revisions(dir: &Path) -> Result<Vec<u64>, Error> {
    let mut revisions = Vec::new();
    for file in fs::read_dir(dir)? {
        if let Some(revision) = numbered_file(&file?.file_name().to_string_lossy(), "hot-", ".ref")
        {
            revisions.push(revision);
        }
    }
    Ok(revisions)
}

fn generation_file(dir: &Path, revision: u64, suffix: &str) -> PathBuf {
    dir.join(format!("hot-{revision:020}.{suffix}"))
}

fn publish_exact(temp: &Path, path: &Path, bytes: &[u8], limit: usize) -> Result<(), Error> {
    if path.exists() {
        if read_bounded(path, limit)? != bytes {
            return Err(Error::CheckpointConflict);
        }
    } else {
        publish(temp, path, bytes)?;
    }
    Ok(())
}

fn read_marker(dir: &Path, root: u64, revision: u64) -> Option<[u8; MARKER_BYTES]> {
    let bytes = read_bounded(&generation_file(dir, revision, "ref"), MARKER_BYTES).ok()?;
    let bytes: [u8; MARKER_BYTES] = bytes.try_into().ok()?;
    (&bytes[..8] == MAGIC
        && bytes[8..16] == root.to_le_bytes()
        && bytes[16..24] == revision.to_le_bytes()
        && bytes[48..] == save::checksum(&bytes[..48], &[]).to_le_bytes())
    .then_some(bytes)
}

fn marker(root: u64, revision: u64, chain: u64, state: &[u8], index: &[u8]) -> [u8; MARKER_BYTES] {
    let mut bytes = [0; MARKER_BYTES];
    bytes[..8].copy_from_slice(MAGIC);
    bytes[8..16].copy_from_slice(&root.to_le_bytes());
    bytes[16..24].copy_from_slice(&revision.to_le_bytes());
    bytes[24..32].copy_from_slice(&chain.to_le_bytes());
    bytes[32..40].copy_from_slice(&save::checksum(&[], state).to_le_bytes());
    bytes[40..48].copy_from_slice(&save::checksum(&[], index).to_le_bytes());
    let digest = save::checksum(&bytes[..48], &[]);
    bytes[48..].copy_from_slice(&digest.to_le_bytes());
    bytes
}
