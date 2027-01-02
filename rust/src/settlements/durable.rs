use super::*;
use crate::wal::DurableSimulation;

/// Finishes the day that began at a known committed boundary, with the original seed.
///
/// Each already committed frame must match the re-derived plan before any suffix
/// is written. Returning a complete day's report is safe after losing its acknowledgement.
pub fn resume_durable_day(
    store: &mut DurableSimulation,
    opening_revision: u64,
    seed: u64,
) -> Result<Day, Error> {
    let prefix = if opening_revision == store.simulation().revision_number() {
        None
    } else {
        Some(
            store
                .reconstruct_at(opening_revision)
                .map_err(Error::Durable)?,
        )
    };
    let mut engine = Resume { store, prefix };
    let report = day(&mut engine, seed)?;
    if engine.prefix.is_some() {
        return Err(Error::Invariant);
    }
    Ok(report)
}

struct Resume<'a> {
    store: &'a mut DurableSimulation,
    prefix: Option<Simulation>,
}

impl Engine for Resume<'_> {
    fn state(&self) -> &Simulation {
        self.prefix
            .as_ref()
            .unwrap_or_else(|| self.store.simulation())
    }

    fn execute(&mut self, mode: Mode, plan: Plan) -> Result<Receipt, Error> {
        let Some(sim) = &mut self.prefix else {
            return Engine::execute(self.store, mode, plan);
        };
        let prepared = sim.prepare(sim.basis(), mode, plan)?;
        self.store
            .verify_recorded(&prepared)
            .map_err(Error::Durable)?;
        let receipt = sim.commit(prepared)?;
        if receipt.revision == self.store.simulation().revision_number() {
            self.prefix = None;
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf, process::Command, time::SystemTime};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Err(error) = fs::remove_dir_all(&self.0) {
                eprintln!("could not remove S7 test directory: {error}");
            }
        }
    }

    struct ExitAfterCommit {
        store: DurableSimulation,
        remaining: usize,
    }

    impl Engine for ExitAfterCommit {
        fn state(&self) -> &Simulation {
            self.store.simulation()
        }

        fn execute(&mut self, mode: Mode, plan: Plan) -> Result<Receipt, Error> {
            let receipt = Engine::execute(&mut self.store, mode, plan)?;
            self.remaining -= 1;
            if self.remaining == 0 {
                std::process::exit(86);
            }
            Ok(receipt)
        }
    }

    #[test]
    #[ignore = "subprocess fixture for S7 interruption"]
    fn campaign_child() {
        let path = PathBuf::from(std::env::var_os("DWE_S7_TEST_DB").unwrap());
        let (store, _) = DurableSimulation::open(path).unwrap();
        let mut engine = ExitAfterCommit {
            store,
            remaining: 4,
        };
        day(&mut engine, 99).unwrap();
        panic!("child completed without interrupting the day");
    }

    #[test]
    fn resumes_after_process_exits_mid_day_without_committing_the_prefix_twice() {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = Scratch(
            std::env::temp_dir().join(format!("dwe-s7-resume-{}-{stamp}", std::process::id())),
        );
        let mut store = DurableSimulation::create(&path.0, opening().unwrap()).unwrap();
        play_durable_day(&mut store, 99).unwrap();
        let opening_revision = store.simulation().revision_number();
        store.publish_hot_checkpoint().unwrap();
        drop(store);

        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "settlements::durable::tests::campaign_child",
                "--ignored",
            ])
            .env("DWE_S7_TEST_DB", &path.0)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(86));

        let (mut store, recovery) = DurableSimulation::open(&path.0).unwrap();
        assert_eq!(recovery.replayed, 4);
        let before = store.export_snapshot().unwrap();
        assert!(matches!(
            resume_durable_day(&mut store, opening_revision, 1),
            Err(Error::Durable(crate::wal::Error::ReplayMismatch { .. }))
        ));
        assert_eq!(store.export_snapshot().unwrap(), before);

        let mut expected = opening().unwrap();
        play_day(&mut expected, 99).unwrap();
        let expected_day = play_day(&mut expected, 99).unwrap();
        let resumed = resume_durable_day(&mut store, opening_revision, 99).unwrap();
        assert_eq!(resumed, expected_day);
        assert_eq!(
            store.export_snapshot().unwrap(),
            crate::save::encode(&expected).unwrap()
        );
        assert_eq!(
            resume_durable_day(&mut store, opening_revision, 99).unwrap(),
            expected_day
        );
        assert_eq!(
            store.simulation().revision_number(),
            expected_day.last_revision
        );
    }
}
