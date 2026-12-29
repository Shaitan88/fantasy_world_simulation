use darkworld_kernel_probe::components::{
    AccessPlan, Change, ComponentId as C, Mutation, Scope, Snapshot, Value, Vitality,
};
use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::profile::Profiler;
use darkworld_kernel_probe::scheduler::{Scheduler, Task, TaskId, WaveReport};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::world::{Presence, World};
use std::sync::Arc;
use std::time::Instant as Wall;
fn p() -> AccessPlan {
    AccessPlan::new(&[C::Vitality], &[C::Vitality]).unwrap()
}
fn vit(entity: EntityId, current: u64) -> Mutation {
    Mutation {
        entity,
        change: Change::Set(Value::Vitality(Vitality {
            current,
            maximum: 10000,
        })),
    }
}
fn work(s: &Snapshot, draws: u64) -> Result<Vec<Mutation>, String> {
    Ok(s.rows()
        .iter()
        .map(|r| {
            let mut x = s.vitality(r.id).unwrap().unwrap().current;
            for seq in 0..draws {
                x = darkworld_kernel_probe::draw(2026, s.at().seconds(), r.id.raw(), x, seq)
                    % 10000;
            }
            vit(r.id, x)
        })
        .collect())
}
fn audit(s: &Snapshot) -> Result<Vec<Mutation>, String> {
    assert!(s
        .rows()
        .iter()
        .all(|r| s.vitality(r.id).unwrap().unwrap().current <= 10000));
    Ok(vec![])
}
fn run(n: usize, workers: usize, draws: u64, profiled: bool) -> (Vec<u64>, Vec<WaveReport>, u64) {
    let mut w = World::new(WorldKey::new(1));
    let ids: Vec<_> = (0..n)
        .map(|_| {
            w.spawn(
                Kind::Character,
                "Subject",
                Presence::Unknown,
                Instant::new(0),
            )
            .unwrap()
        })
        .collect();
    let s = w.snapshot(&p(), None, &[]).unwrap();
    w.commit_components(&s, &ids.iter().map(|&id| vit(id, 0)).collect::<Vec<_>>())
        .unwrap();
    let shards = 16usize;
    let scopes: Vec<_> = (0..shards)
        .map(|k| Scope::entities(ids.iter().skip(k).step_by(shards).copied()))
        .collect();
    let mut tasks: Vec<_> = scopes
        .iter()
        .enumerate()
        .map(|(k, scope)| Task {
            id: TaskId(k as u64 + 1),
            after: vec![],
            plan: p(),
            scope: scope.clone(),
            kind: None,
            required: vec![],
            handler: Arc::new(move |s: &Snapshot| work(s, draws)),
        })
        .collect();
    tasks.extend(scopes.iter().enumerate().map(|(k, scope)| Task {
        id: TaskId((shards + k + 1) as u64),
        after: vec![TaskId(k as u64 + 1)],
        plan: p(),
        scope: scope.clone(),
        kind: None,
        required: vec![],
        handler: Arc::new(move |s: &Snapshot| work(s, draws)),
    }));
    tasks.push(Task {
        id: TaskId(2 * shards as u64 + 1),
        after: (shards + 1..=2 * shards)
            .map(|k| TaskId(k as u64))
            .collect(),
        plan: AccessPlan::new(&[C::Vitality], &[]).unwrap(),
        scope: Scope::All,
        kind: None,
        required: vec![],
        handler: Arc::new(audit),
    });
    if workers % 2 == 0 {
        tasks.reverse()
    }
    let mut scheduler = Scheduler::new(workers).unwrap();
    let mut reports = vec![];
    let mut profiler = Profiler::default();
    let t = Wall::now();
    for step in 1..=2 {
        w.advance_time(Instant::new(step)).unwrap();
        reports.extend(
            if profiled {
                scheduler.run_profiled(&mut w, &tasks, &mut profiler)
            } else {
                scheduler.run(&mut w, &tasks)
            }
            .unwrap(),
        );
    }
    let elapsed = t.elapsed();
    let s = w.snapshot(&p(), None, &[]).unwrap();
    let values = s
        .rows()
        .iter()
        .map(|r| s.vitality(r.id).unwrap().unwrap().current)
        .collect();
    w.validate().unwrap();
    println!(
        "workers={workers} entities={n} draws={draws} waves={} mutations={} elapsed_ms={:.3}",
        reports.len(),
        reports.iter().map(|r| r.changes).sum::<usize>(),
        elapsed.as_secs_f64() * 1000.0
    );
    if profiled {
        profiler.print();
    }
    (values, reports, w.revision())
}
fn main() {
    let mut n = 20000usize;
    let mut draws = 8u64;
    let mut profiled = false;
    let mut workers = vec![1, 2, 4, 8];
    for arg in std::env::args().skip(1) {
        if arg == "--profile" {
            profiled = true;
        } else if let Some(value) = arg.strip_prefix("--draws=") {
            draws = value.parse().unwrap();
        } else if let Some(value) = arg.strip_prefix("--workers=") {
            workers = value.split(',').map(|x| x.parse().unwrap()).collect();
        } else {
            n = arg.parse().unwrap();
        }
    }
    assert!((16..=1000000).contains(&n));
    assert!((1..=10000).contains(&draws));
    assert!(!workers.is_empty() && workers.iter().all(|w| (1..=64).contains(w)));
    workers.push(1);
    workers.sort_unstable();
    workers.dedup();
    let expected = run(n, 1, draws, profiled);
    for workers in workers.into_iter().skip(1) {
        assert_eq!(run(n, workers, draws, profiled), expected)
    }
}
