use darkworld_kernel_probe::components::{
    AccessPlan, Change, Classification, ComponentId as C, Mutation, Value, Vitality,
};
use darkworld_kernel_probe::entity::{Kind, WorldKey};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::world::{Presence, World};
use std::time::Instant as WallClock;

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .map(|s| s.parse().unwrap())
        .unwrap_or(100000);
    assert!((1..=1_000_000).contains(&n));
    let mut w = World::new(WorldKey::new(1));
    let t = WallClock::now();
    let ids: Vec<_> = (0..n)
        .map(|_| {
            w.spawn(
                Kind::Creature,
                "Creature",
                Presence::Unknown,
                Instant::new(0),
            )
            .unwrap()
        })
        .collect();
    let spawn = t.elapsed();
    let cs = [C::Vitality, C::Classification];
    let p = AccessPlan::new(&cs, &cs).unwrap();
    let mut m: Vec<_> = ids
        .iter()
        .step_by(2)
        .map(|&entity| Mutation {
            entity,
            change: Change::Set(Value::Vitality(Vitality {
                current: 4,
                maximum: 5,
            })),
        })
        .collect();
    m.extend(ids.iter().step_by(20).map(|&entity| Mutation {
        entity,
        change: Change::Set(Value::Classification(Classification {
            definition: "beast:wolf".into(),
        })),
    }));
    let s = w.snapshot(&p, None, &[]).unwrap();
    let t = WallClock::now();
    let count = w.commit_components(&s, &m).unwrap();
    let commit = t.elapsed();
    let expected: Vec<_> = ids.iter().step_by(20).copied().collect();
    let mut scans = Vec::new();
    let mut joins = Vec::new();
    for _ in 0..5 {
        let t = WallClock::now();
        let full = w.snapshot(&p, None, &[]).unwrap();
        let actual: Vec<_> = full
            .rows()
            .iter()
            .filter(|r| r.projected_count() == 2)
            .map(|r| r.id)
            .collect();
        scans.push(t.elapsed());
        let t = WallClock::now();
        let joined = w.snapshot(&p, None, &cs).unwrap();
        joins.push(t.elapsed());
        assert_eq!(actual, expected);
        assert_eq!(
            joined.rows().iter().map(|r| r.id).collect::<Vec<_>>(),
            expected
        );
    }
    scans.sort();
    joins.sort();
    w.validate().unwrap();
    println!("entities={n} mutations={count} matched={} spawn_ms={:.3} commit_ms={:.3} full_projection_filter_median_ms={:.3} selective_projection_median_ms={:.3}",
        expected.len(),spawn.as_secs_f64()*1000.0,commit.as_secs_f64()*1000.0,scans[2].as_secs_f64()*1000.0,joins[2].as_secs_f64()*1000.0);
}
