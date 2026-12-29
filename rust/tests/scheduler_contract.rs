use darkworld_kernel_probe::components::{
    AccessPlan, Change, ComponentError, ComponentId as C, Mutation, Scope, Snapshot, Value,
    Vitality,
};
use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::scheduler::{
    plan_waves, Handler, ScheduleError, Scheduler, Task, TaskId,
};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::world::{Presence, World};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant as Wall};

fn p() -> AccessPlan {
    AccessPlan::new(&[C::Vitality], &[C::Vitality]).unwrap()
}
fn vit(entity: EntityId, current: u64) -> Mutation {
    Mutation {
        entity,
        change: Change::Set(Value::Vitality(Vitality {
            current,
            maximum: 100,
        })),
    }
}
fn fixture() -> (World, Vec<EntityId>) {
    let mut w = World::new(WorldKey::new(1));
    let ids: Vec<_> = (0..6)
        .map(|_| {
            w.spawn(Kind::Character, "C", Presence::Unknown, Instant::new(0))
                .unwrap()
        })
        .collect();
    let s = w.snapshot(&p(), None, &[]).unwrap();
    w.commit_components(&s, &ids.iter().map(|&id| vit(id, 0)).collect::<Vec<_>>())
        .unwrap();
    (w, ids)
}
fn increment(s: &Snapshot) -> Result<Vec<Mutation>, String> {
    Ok(s.rows()
        .iter()
        .map(|r| vit(r.id, s.vitality(r.id).unwrap().unwrap().current + 1))
        .collect())
}
fn task(id: u64, plan: AccessPlan, scope: Scope, after: &[u64], handler: Handler) -> Task {
    Task {
        id: TaskId(id),
        after: after.iter().map(|&d| TaskId(d)).collect(),
        plan,
        scope,
        kind: None,
        required: vec![],
        handler,
    }
}
fn ids(xs: &[EntityId]) -> Scope {
    Scope::entities(xs.iter().copied())
}
fn noop(_: &Snapshot) -> Result<Vec<Mutation>, String> {
    Ok(vec![])
}
#[test]
fn graph_stable_and_disjoint() {
    let (_, xs) = fixture();
    let ro = AccessPlan::new(&[C::Vitality], &[]).unwrap();
    let q = AccessPlan::new(&[C::Classification], &[C::Classification]).unwrap();
    let mut tasks = vec![
        task(1, p(), ids(&xs[..3]), &[], Arc::new(noop)),
        task(2, p(), ids(&xs[3..]), &[], Arc::new(noop)),
        task(3, ro, ids(&xs[..3]), &[], Arc::new(noop)),
        task(4, q, Scope::All, &[1, 2], Arc::new(noop)),
        task(5, p(), Scope::All, &[3, 4], Arc::new(noop)),
    ];
    let expected = vec![
        vec![TaskId(1), TaskId(2)],
        vec![TaskId(3), TaskId(4)],
        vec![TaskId(5)],
    ];
    assert_eq!(plan_waves(&tasks), Ok(expected.clone()));
    tasks.reverse();
    assert_eq!(plan_waves(&tasks), Ok(expected));
}
#[test]
fn worker_independent_and_reusable() {
    let mut previous = None;
    for workers in [1, 2, 4, 8] {
        let (mut w, xs) = fixture();
        let mut tasks = vec![
            task(1, p(), ids(&xs[..3]), &[], Arc::new(increment)),
            task(2, p(), ids(&xs[3..]), &[], Arc::new(increment)),
            task(3, p(), Scope::All, &[1, 2], Arc::new(increment)),
        ];
        if workers % 2 == 0 {
            tasks.reverse()
        }
        let mut scheduler = Scheduler::new(workers).unwrap();
        for _ in 0..4 {
            let report = scheduler.run(&mut w, &tasks).unwrap();
            assert_eq!(
                report.iter().map(|r| r.tasks.clone()).collect::<Vec<_>>(),
                vec![vec![TaskId(1), TaskId(2)], vec![TaskId(3)]]
            );
            assert!(report
                .iter()
                .all(|r| r.changes == 6 && r.revision_after - r.revision_before == 1));
        }
        let s = w.snapshot(&p(), None, &[]).unwrap();
        assert!(xs
            .iter()
            .all(|&id| s.vitality(id).unwrap().unwrap().current == 8));
        w.validate().unwrap();
        let actual = (s.rows().to_vec(), w.revision());
        if let Some(expected) = &previous {
            assert_eq!(&actual, expected)
        } else {
            previous = Some(actual)
        }
    }
}
#[test]
fn no_partial_wave_and_foreign_stale() {
    let (mut w, xs) = fixture();
    let a = xs[0];
    let b = xs[1];
    let s1 = w.snapshot_scoped(&p(), &ids(&[a]), None, &[]).unwrap();
    let s2 = w.snapshot_scoped(&p(), &ids(&[b]), None, &[]).unwrap();
    let before = w.revision();
    assert_eq!(
        w.commit_wave(&[(&s1, &[vit(a, 1)]), (&s2, &[vit(b, 101)])]),
        Err(ComponentError::InvalidComponent)
    );
    assert_eq!(
        w.commit_wave(&[(&s1, &[vit(a, 1)]), (&s2, &[vit(a, 2)])]),
        Err(ComponentError::OutsideScope)
    );
    assert_eq!(w.revision(), before);
    assert_eq!(
        w.snapshot(&p(), None, &[])
            .unwrap()
            .vitality(a)
            .unwrap()
            .unwrap()
            .current,
        0
    );
    assert_eq!(
        w.commit_wave(&[(&s1, &[vit(a, 1)]), (&s2, &[vit(b, 2)])]),
        Ok(2)
    );
    assert_eq!(w.revision(), before + 1);
    assert_eq!(
        w.commit_wave(&[(&s1, &[])]),
        Err(ComponentError::StaleSnapshot)
    );
    let (other, _) = fixture();
    let foreign = other.snapshot(&p(), None, &[]).unwrap();
    assert_eq!(
        w.commit_wave(&[(&foreign, &[])]),
        Err(ComponentError::ForeignSnapshot)
    );
    w.validate().unwrap();
}
#[test]
fn empty_projection_is_not_empty_domain() {
    let (mut w, xs) = fixture();
    let domain = ids(&xs[..1]);
    let plan = AccessPlan::new(&[C::Classification], &[C::Vitality]).unwrap();
    let empty = w
        .snapshot_scoped(&plan, &domain, None, &[C::Classification])
        .unwrap();
    assert!(empty.rows().is_empty());
    let full = w.snapshot_scoped(&p(), &domain, None, &[]).unwrap();
    assert_eq!(
        w.commit_wave(&[(&empty, &[]), (&full, &[])]),
        Err(ComponentError::ConflictingPlans)
    );
}
#[test]
fn invalid_graph_preflight() {
    let (mut w, xs) = fixture();
    let rev = w.revision();
    let mut scheduler = Scheduler::new(2).unwrap();
    let cycle = vec![
        task(1, p(), Scope::All, &[], Arc::new(increment)),
        task(2, p(), Scope::All, &[3], Arc::new(noop)),
        task(3, p(), Scope::All, &[2], Arc::new(noop)),
    ];
    assert_eq!(
        scheduler.run(&mut w, &cycle).unwrap_err().error,
        ScheduleError::Cycle
    );
    let unknown = vec![
        task(1, p(), Scope::All, &[], Arc::new(increment)),
        task(
            2,
            p(),
            ids(&[EntityId::from_raw(999).unwrap()]),
            &[1],
            Arc::new(noop),
        ),
    ];
    assert!(scheduler
        .run(&mut w, &unknown)
        .unwrap_err()
        .failed_wave
        .is_none());
    let duplicate = vec![
        task(1, p(), ids(&xs[..1]), &[], Arc::new(noop)),
        task(1, p(), Scope::All, &[], Arc::new(noop)),
    ];
    assert_eq!(
        plan_waves(&duplicate),
        Err(ScheduleError::DuplicateTask(TaskId(1)))
    );
    let missing = vec![task(1, p(), Scope::All, &[9], Arc::new(noop))];
    assert_eq!(
        plan_waves(&missing),
        Err(ScheduleError::MissingDependency(TaskId(1), TaskId(9)))
    );
    assert_eq!(w.revision(), rev);
}
#[test]
fn actual_worker_overlap() {
    let (mut w, xs) = fixture();
    let started = Arc::new(AtomicUsize::new(0));
    let handler: Handler = Arc::new(move |s| {
        started.fetch_add(1, Ordering::SeqCst);
        let deadline = Wall::now() + Duration::from_secs(5);
        while started.load(Ordering::SeqCst) < 2 {
            if Wall::now() > deadline {
                return Err("workers did not overlap".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        increment(s)
    });
    let tasks = vec![
        task(1, p(), ids(&xs[..3]), &[], Arc::clone(&handler)),
        task(2, p(), ids(&xs[3..]), &[], handler),
    ];
    let report = Scheduler::new(2).unwrap().run(&mut w, &tasks).unwrap();
    assert_eq!(report.len(), 1);
}
#[test]
fn panic_error_and_previous_wave_preserved() {
    let (mut w, xs) = fixture();
    let rev = w.revision();
    let bad: Handler = Arc::new(|_| panic!("test failure"));
    let sibling: Handler = Arc::new(|_| Err("sibling error".into()));
    let tasks = vec![
        task(1, p(), Scope::All, &[], Arc::new(increment)),
        task(2, p(), ids(&xs[..3]), &[1], bad),
        task(3, p(), ids(&xs[3..]), &[1], sibling),
    ];
    let mut scheduler = Scheduler::new(2).unwrap();
    let failure = scheduler.run(&mut w, &tasks).unwrap_err();
    assert_eq!(failure.error, ScheduleError::Panic(TaskId(2)));
    assert_eq!(failure.failed_wave, Some(1));
    assert_eq!(failure.completed.len(), 1);
    assert_eq!(w.revision(), rev + 1);
    assert!(xs.iter().all(|&id| w
        .snapshot(&p(), None, &[])
        .unwrap()
        .vitality(id)
        .unwrap()
        .unwrap()
        .current
        == 1));
    scheduler
        .run(
            &mut w,
            &[task(1, p(), Scope::All, &[], Arc::new(increment))],
        )
        .unwrap();
    assert!(xs.iter().all(|&id| w
        .snapshot(&p(), None, &[])
        .unwrap()
        .vitality(id)
        .unwrap()
        .unwrap()
        .current
        == 2));
}
#[test]
fn clock_and_revision() {
    let (mut w, _) = fixture();
    let old = w.snapshot(&p(), None, &[]).unwrap();
    w.advance_time(Instant::new(1)).unwrap();
    assert_eq!(w.now(), Instant::new(1));
    assert_eq!(
        w.commit_wave(&[(&old, &[])]),
        Err(ComponentError::StaleSnapshot)
    );
    assert!(w.advance_time(Instant::new(0)).is_err());
    let id = w
        .spawn(Kind::Creature, "New", Presence::Unknown, Instant::new(2))
        .unwrap();
    w.retire(id, Instant::new(3), "done").unwrap();
    assert_eq!(w.record(id).unwrap().created_at, Instant::new(2));
    assert_eq!(
        w.record(id).unwrap().retirement.as_ref().unwrap().at,
        Instant::new(3)
    );
    assert_eq!(w.snapshot(&p(), None, &[]).unwrap().at(), Instant::new(3));
    w.validate().unwrap();
}

#[test]
fn profiling_preserves_state_and_trace() {
    use darkworld_kernel_probe::profile::{Phase, Profiler};
    let (mut a, xs) = fixture();
    let (mut b, _) = fixture();
    let tasks = vec![
        task(1, p(), ids(&xs[..3]), &[], Arc::new(increment)),
        task(2, p(), ids(&xs[3..]), &[], Arc::new(increment)),
        task(3, p(), Scope::All, &[1, 2], Arc::new(increment)),
    ];
    let mut meter = Profiler::default();
    let ra = Scheduler::new(1).unwrap().run(&mut a, &tasks).unwrap();
    let rb = Scheduler::new(4)
        .unwrap()
        .run_profiled(&mut b, &tasks, &mut meter)
        .unwrap();
    assert_eq!(ra, rb);
    assert_eq!(
        a.snapshot(&p(), None, &[]).unwrap().rows(),
        b.snapshot(&p(), None, &[]).unwrap().rows()
    );
    assert_eq!(
        (
            meter.jobs,
            meter.projected_rows,
            meter.proposed_mutations,
            meter.committed_changes
        ),
        (3, 12, 12, 12)
    );
    assert_eq!(meter.stats(Phase::HandlerWork).count, 3);
    assert_eq!(meter.stats(Phase::CommitWave).count, 2);
}
