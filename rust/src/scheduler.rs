//! Deterministic phase DAG, bounded persistent workers, all-or-none expected-error sibling merge.
//! Trusted handlers must be pure: no external effects, shared randomness, or mutable World capture.
use crate::components::{AccessPlan, ComponentError, ComponentId, Mutation, Scope, Snapshot};
use crate::entity::Kind;
use crate::profile::{self, Phase, Profiler};
use crate::world::World;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant as WallClock};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct TaskId(pub u64);
pub type Handler = Arc<dyn Fn(&Snapshot) -> Result<Vec<Mutation>, String> + Send + Sync + 'static>;
pub struct Task {
    pub id: TaskId,
    pub after: Vec<TaskId>,
    pub plan: AccessPlan,
    pub scope: Scope,
    pub kind: Option<Kind>,
    pub required: Vec<ComponentId>,
    pub handler: Handler,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScheduleError {
    WorkerCount,
    WorkerStart,
    WorkerLost,
    InvalidTask(TaskId),
    DuplicateTask(TaskId),
    MissingDependency(TaskId, TaskId),
    Cycle,
    Component(ComponentError),
    Handler(TaskId, String),
    Panic(TaskId),
}
impl From<ComponentError> for ScheduleError {
    fn from(e: ComponentError) -> Self {
        Self::Component(e)
    }
}

/// Greedy stable topological waves; worker count does not affect phase boundaries.
pub fn plan_waves(tasks: &[Task]) -> Result<Vec<Vec<TaskId>>, ScheduleError> {
    let mut waiting = BTreeMap::new();
    for task in tasks {
        if task.id.0 == 0 || task.required.iter().any(|c| !task.plan.reads.contains(c)) {
            return Err(ScheduleError::InvalidTask(task.id));
        }
        if waiting.insert(task.id, task).is_some() {
            return Err(ScheduleError::DuplicateTask(task.id));
        }
    }
    for task in waiting.values() {
        for &dep in &task.after {
            if !waiting.contains_key(&dep) {
                return Err(ScheduleError::MissingDependency(task.id, dep));
            }
        }
    }
    let mut done = BTreeSet::new();
    let mut waves = Vec::new();
    while !waiting.is_empty() {
        let mut wave: Vec<&Task> = Vec::new();
        for task in waiting.values().copied() {
            if !task.after.iter().all(|d| done.contains(d)) {
                continue;
            }
            if wave
                .iter()
                .any(|t| t.scope.overlaps(&task.scope) && t.plan.conflicts(&task.plan))
            {
                continue;
            }
            wave.push(task);
        }
        if wave.is_empty() {
            return Err(ScheduleError::Cycle);
        }
        let ids: Vec<_> = wave.iter().map(|t| t.id).collect();
        for id in &ids {
            waiting.remove(id);
            done.insert(*id);
        }
        waves.push(ids);
    }
    Ok(waves)
}

type Reply<T> = Result<T, ScheduleError>;
pub(crate) type Worker<I, O> = Arc<dyn Fn(&I) -> Result<O, String> + Send + Sync>;
type Dispatch<I, O> = (TaskId, Arc<I>, Worker<I, O>);
type Timing = Option<(Duration, Duration)>;
struct Job<I, O> {
    id: TaskId,
    snapshot: Arc<I>,
    handler: Worker<I, O>,
    queued: Option<WallClock>,
    reply: mpsc::Sender<(TaskId, Reply<O>, Timing)>,
}
pub(crate) struct Pool<I, O> {
    send: Option<mpsc::SyncSender<Job<I, O>>>,
    threads: Vec<JoinHandle<()>>,
}
impl<I: Send + Sync + 'static, O: Send + 'static> Pool<I, O> {
    pub(crate) fn new(workers: usize) -> Result<Self, ScheduleError> {
        if workers == 0 || workers > 256 {
            return Err(ScheduleError::WorkerCount);
        }
        let (send, recv) = mpsc::sync_channel::<Job<I, O>>(workers * 2);
        let recv = Arc::new(Mutex::new(recv));
        let mut pool = Self {
            send: Some(send),
            threads: Vec::new(),
        };
        for _ in 0..workers {
            let recv = Arc::clone(&recv);
            let worker = thread::Builder::new()
                .spawn(move || loop {
                    // Lock only the receiver, not the handler. No shared World or mutable snapshot.
                    let message = match recv.lock() {
                        Ok(r) => r.recv(),
                        Err(_) => return,
                    };
                    let Ok(job) = message else { return };
                    let started = job.queued.map(|q| (q.elapsed(), WallClock::now()));
                    let result =
                        match catch_unwind(AssertUnwindSafe(|| (job.handler)(&job.snapshot))) {
                            Ok(Ok(m)) => Ok(m),
                            Ok(Err(e)) => Err(ScheduleError::Handler(job.id, e)),
                            Err(_) => Err(ScheduleError::Panic(job.id)),
                        };
                    let timing = started.map(|(delay, start)| (delay, start.elapsed()));
                    let _ = job.reply.send((job.id, result, timing));
                })
                .map_err(|_| ScheduleError::WorkerStart)?;
            pool.threads.push(worker);
        }
        Ok(pool)
    }
    pub(crate) fn execute(
        &mut self,
        jobs: &[Dispatch<I, O>],
        count: impl Fn(&O) -> usize,
        mut meter: Option<&mut Profiler>,
    ) -> Result<BTreeMap<TaskId, O>, ScheduleError> {
        let (tx, rx) = mpsc::channel();
        let enabled = meter.is_some();
        profile::measure(
            &mut meter,
            Phase::Dispatch,
            || -> Result<(), ScheduleError> {
                for (id, snapshot, handler) in jobs {
                    self.send
                        .as_ref()
                        .ok_or(ScheduleError::WorkerLost)?
                        .send(Job {
                            id: *id,
                            snapshot: Arc::clone(snapshot),
                            handler: Arc::clone(handler),
                            queued: enabled.then(WallClock::now),
                            reply: tx.clone(),
                        })
                        .map_err(|_| ScheduleError::WorkerLost)?;
                }
                Ok(())
            },
        )?;
        drop(tx);
        let mut replies = BTreeMap::new();
        // Drain all results, then select errors in stable TaskId order (not arrival order).
        // WaitReplies includes collection; HandlerWork/QueueDelay are sums across workers.
        let started = enabled.then(WallClock::now);
        for _ in 0..jobs.len() {
            let (id, reply, timing) = rx.recv().map_err(|_| ScheduleError::WorkerLost)?;
            if let (Some(p), Some((delay, work))) = (meter.as_deref_mut(), timing) {
                p.record(Phase::QueueDelay, delay);
                p.record(Phase::HandlerWork, work);
                if let Ok(ref mutations) = reply {
                    p.proposed_mutations =
                        p.proposed_mutations.saturating_add(count(mutations) as u64);
                }
            }
            if replies.insert(id, reply).is_some() {
                return Err(ScheduleError::WorkerLost);
            }
        }
        if let (Some(p), Some(start)) = (meter.as_deref_mut(), started) {
            p.record(Phase::WaitReplies, start.elapsed());
        }
        profile::measure(&mut meter, Phase::MergeReplies, || {
            replies
                .into_iter()
                .map(|(id, r)| r.map(|m| (id, m)))
                .collect()
        })
    }
}
impl<I, O> Drop for Pool<I, O> {
    fn drop(&mut self) {
        self.send.take();
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WaveReport {
    pub tasks: Vec<TaskId>,
    pub revision_before: u64,
    pub revision_after: u64,
    pub changes: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunFailure {
    pub completed: Vec<WaveReport>,
    pub failed_wave: Option<usize>,
    pub error: ScheduleError,
}
pub struct Scheduler {
    pool: Pool<Snapshot, Vec<Mutation>>,
}
impl Scheduler {
    pub fn new(workers: usize) -> Result<Self, ScheduleError> {
        Ok(Self {
            pool: Pool::new(workers)?,
        })
    }
    pub fn workers(&self) -> usize {
        self.pool.threads.len()
    }
    /// World is exclusively borrowed for the full run. Earlier committed waves are not rolled back.
    pub fn run(
        &mut self,
        world: &mut World,
        tasks: &[Task],
    ) -> Result<Vec<WaveReport>, RunFailure> {
        self.run_inner(world, tasks, None)
    }
    pub fn run_profiled(
        &mut self,
        world: &mut World,
        tasks: &[Task],
        meter: &mut Profiler,
    ) -> Result<Vec<WaveReport>, RunFailure> {
        self.run_inner(world, tasks, Some(meter))
    }
    fn run_inner(
        &mut self,
        world: &mut World,
        tasks: &[Task],
        mut meter: Option<&mut Profiler>,
    ) -> Result<Vec<WaveReport>, RunFailure> {
        let early = |error| RunFailure {
            completed: vec![],
            failed_wave: None,
            error,
        };
        let waves =
            profile::measure(&mut meter, Phase::PlanWaves, || plan_waves(tasks)).map_err(early)?;
        let by_id: BTreeMap<_, _> = tasks.iter().map(|t| (t.id, t)).collect();
        profile::measure(
            &mut meter,
            Phase::ValidateScopes,
            || -> Result<(), RunFailure> {
                for task in by_id.values() {
                    world
                        .validate_scope(&task.scope)
                        .map_err(|e| early(e.into()))?;
                }
                Ok(())
            },
        )?;
        let mut completed = Vec::new();
        for (i, wave) in waves.into_iter().enumerate() {
            let run_wave = (|| -> Result<WaveReport, ScheduleError> {
                let revision_before = world.revision();
                let mut jobs = Vec::new();
                for id in &wave {
                    let t = by_id[id];
                    let s = profile::measure(&mut meter, Phase::Projection, || {
                        world.snapshot_scoped(&t.plan, &t.scope, t.kind, &t.required)
                    })?;
                    if let Some(p) = meter.as_deref_mut() {
                        p.projected_rows = p.projected_rows.saturating_add(s.rows().len() as u64);
                        p.jobs = p.jobs.saturating_add(1);
                    }
                    jobs.push((*id, Arc::new(s), Arc::clone(&t.handler)));
                }
                let results = self.pool.execute(&jobs, Vec::len, meter.as_deref_mut())?;
                let batches: Vec<_> = jobs
                    .iter()
                    .map(|(id, s, _)| (&**s, results[id].as_slice()))
                    .collect();
                let changes = profile::measure(&mut meter, Phase::CommitWave, || {
                    world.commit_wave(&batches)
                })?;
                if let Some(p) = meter.as_deref_mut() {
                    p.committed_changes = p.committed_changes.saturating_add(changes as u64);
                }
                Ok(WaveReport {
                    tasks: wave,
                    revision_before,
                    revision_after: world.revision(),
                    changes,
                })
            })();
            match run_wave {
                Ok(report) => completed.push(report),
                Err(error) => {
                    return Err(RunFailure {
                        completed,
                        failed_wave: Some(i),
                        error,
                    })
                }
            }
        }
        Ok(completed)
    }
}
