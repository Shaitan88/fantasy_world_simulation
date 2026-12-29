use darkworld_kernel_probe::entity::{Kind, WorldKey};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::world::{Presence::*, World};
use std::time::Instant as WallClock;
fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .map(|x| x.parse().unwrap())
        .unwrap_or(100000);
    assert!((1..=1_000_000).contains(&n));
    let mut w = World::new(WorldKey::new(101));
    let start = WallClock::now();
    let mut settlements = Vec::new();
    for _ in 0..1000 {
        let p = w
            .spawn(Kind::Province, "Province", Anchor, Instant::new(0))
            .unwrap();
        for _ in 0..2 {
            settlements.push(
                w.spawn(Kind::Settlement, "Settlement", At(p), Instant::new(0))
                    .unwrap(),
            );
        }
    }
    let mut people: Vec<_> = (0..n)
        .map(|i| {
            w.spawn(
                Kind::Character,
                "Subject",
                At(settlements[i % settlements.len()]),
                Instant::new(0),
            )
            .unwrap()
        })
        .collect();
    let spawn = start.elapsed();
    let start = WallClock::now();
    for i in (0..n).step_by(5) {
        w.relocate(people[i], At(settlements[(i + 1) % settlements.len()]))
            .unwrap();
    }
    let movement = start.elapsed();
    let start = WallClock::now();
    for i in (0..n).step_by(10) {
        w.retire(people[i], Instant::new(1), "benchmark recycle")
            .unwrap();
        people[i] = w
            .spawn(
                Kind::Character,
                "Subject",
                At(settlements[(i + 7) % settlements.len()]),
                Instant::new(1),
            )
            .unwrap();
    }
    let churn = start.elapsed();
    let keys: Vec<_> = (0..100)
        .map(|i| settlements[(i * 19) % settlements.len()])
        .collect();
    let start = WallClock::now();
    let indexed: Vec<_> = keys.iter().map(|&key| w.residents(key).unwrap()).collect();
    let idx = start.elapsed();
    // Materialize the same logical hot data before timing scan (outside timed comparison).
    let snapshot: Vec<_> = w
        .records()
        .filter(|r| r.retirement.is_none())
        .map(|r| (r.id, w.presence(r.id).unwrap()))
        .collect();
    let start = WallClock::now();
    let scanned: Vec<Vec<_>> = keys
        .iter()
        .map(|&key| {
            let mut result: Vec<_> = snapshot
                .iter()
                .filter(|(_, p)| *p == At(key))
                .map(|(id, _)| *id)
                .collect();
            result.sort_unstable();
            result
        })
        .collect();
    let scan = start.elapsed();
    assert_eq!(indexed, scanned);
    let start = WallClock::now();
    w.validate().unwrap();
    let valid = start.elapsed();
    println!("subjects={n} records={} active={} hits={} revision={} spawn_ms={:.3} move_ms={:.3} churn_ms={:.3} index_ms={:.3} scan_ms={:.3} validation_ms={:.3}",
        w.records().count(),snapshot.len(),indexed.iter().map(Vec::len).sum::<usize>(),w.revision(),spawn.as_secs_f64()*1000.0,movement.as_secs_f64()*1000.0,churn.as_secs_f64()*1000.0,idx.as_secs_f64()*1000.0,scan.as_secs_f64()*1000.0,valid.as_secs_f64()*1000.0);
}
