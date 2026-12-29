use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::{Agenda, Disposition, Edit, EventKey, EventKind, EventSpec};
use std::time::Instant as Wall;
fn key(i: u64) -> EventKey {
    EventKey {
        source: 11,
        serial: i,
    }
}
fn main() {
    let n: u64 = std::env::args()
        .nth(1)
        .map(|v| v.parse().unwrap())
        .unwrap_or(100000);
    assert!((1..=1_000_000).contains(&n));
    let mut a = Agenda::new(100000).unwrap();
    let t = Wall::now();
    let initial: Vec<_> = (1..=n)
        .rev()
        .map(|i| {
            Edit::Schedule(EventSpec {
                key: key(i),
                at: Instant::new((i * 7919) % 1000003 + 1),
                phase: 1,
                kind: EventKind::Signal,
                subject: None,
                repeat: None,
            })
        })
        .collect();
    a.edit(&initial).unwrap();
    let insert = t.elapsed();
    let t = Wall::now();
    let mut changes: Vec<_> = (10..=n).step_by(10).map(|i| Edit::Cancel(key(i))).collect();
    changes.extend((5..=n).step_by(10).map(|i| Edit::Reschedule {
        key: key(i),
        at: Instant::new(2000000 + i),
        phase: 2,
    }));
    let count = a.edit(&changes).unwrap();
    let edit = t.elapsed();
    let mut expected: Vec<_> = (1..=n)
        .filter(|i| i % 10 != 0)
        .map(|i| {
            if i % 10 == 5 {
                (2000000 + i, 2, i)
            } else {
                ((i * 7919) % 1000003 + 1, 1, i)
            }
        })
        .collect();
    expected.sort_unstable();
    let mut actual = vec![];
    let t = Wall::now();
    let progress = a
        .run_until(Instant::new(2000000 + n), n as usize, |e| {
            actual.push((e.spec.at.seconds(), e.spec.phase, e.spec.key.serial));
            Ok((Disposition::Continue, vec![]))
        })
        .unwrap();
    let execute = t.elapsed();
    assert_eq!(actual, expected);
    assert!(progress.reached_target);
    assert_eq!(a.pending_count(), 0);
    a.validate().unwrap();
    println!("pending_initial={n} edits={count} processed={} insert_ms={:.3} edit_ms={:.3} execute_ms={:.3}",progress.processed,insert.as_secs_f64()*1000.0,edit.as_secs_f64()*1000.0,execute.as_secs_f64()*1000.0);
}
