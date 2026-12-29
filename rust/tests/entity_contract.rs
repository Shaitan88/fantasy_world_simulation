use darkworld_kernel_probe::entity::{EntityId, Kind, WorldError, WorldKey};
use darkworld_kernel_probe::origin::LegacyOrigin;
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::units::{Money, People};
use darkworld_kernel_probe::world::{Presence::*, World};
#[test]
fn golden_lifecycle() {
    let mut w = World::new(WorldKey::new(42));
    let p = w
        .spawn(Kind::Province, "Ash", Anchor, Instant::new(0))
        .unwrap();
    let a = w
        .spawn(Kind::Settlement, "A", At(p), Instant::new(0))
        .unwrap();
    let b = w
        .spawn(Kind::Settlement, "B", At(p), Instant::new(0))
        .unwrap();
    let c = w
        .spawn(Kind::Character, "Mira", At(a), Instant::new(1))
        .unwrap();
    let old = w.handle(c).unwrap();
    let e = w
        .spawn(Kind::Enterprise, "Forge", At(b), Instant::new(1))
        .unwrap();
    let o = LegacyOrigin {
        source: "python-world-a".into(),
        schema: 46,
        kind: Kind::Character,
        legacy_id: 0,
    };
    w.bind_origin(c, o.clone()).unwrap();
    w.relocate(c, At(b)).unwrap();
    assert_eq!(w.residents(a).unwrap(), vec![]);
    assert_eq!(w.residents(b).unwrap(), vec![c, e]);
    assert_eq!(w.within_province(p).unwrap(), vec![a, b, c, e]);
    w.retire(c, Instant::new(2), "test archive").unwrap();
    let d = w
        .spawn(Kind::Character, "Mira", Unknown, Instant::new(2))
        .unwrap();
    assert_eq!(d.raw(), 6);
    assert_eq!(w.resolve(old), None);
    assert_eq!(w.presence(e).unwrap(), At(b));
    assert_eq!(w.find_origin(&o), Some(c));
    assert!(w
        .resolve_ref(w.reference(c).unwrap())
        .unwrap()
        .retirement
        .is_some());
    assert_eq!(w.of_kind(Kind::Character), vec![d]);
    assert_eq!(w.revision(), 9);
    w.validate().unwrap();
}
#[test]
fn invalid_operations_leave_state_unchanged() {
    let mut w = World::new(WorldKey::new(9));
    let p = w
        .spawn(Kind::Province, "P", Anchor, Instant::new(1))
        .unwrap();
    let s = w
        .spawn(Kind::Settlement, "S", At(p), Instant::new(1))
        .unwrap();
    let c = w
        .spawn(Kind::Character, "X", At(s), Instant::new(1))
        .unwrap();
    let r = w.revision();
    assert_eq!(
        w.retire(p, Instant::new(2), "occupied"),
        Err(WorldError::Occupied)
    );
    assert_eq!(
        w.retire(s, Instant::new(2), "occupied"),
        Err(WorldError::Occupied)
    );
    assert_eq!(w.relocate(c, At(c)), Err(WorldError::InvalidPresence));
    assert_eq!(w.relocate(c, NonSpatial), Err(WorldError::InvalidPresence));
    assert_eq!(w.relocate(s, At(s)), Err(WorldError::ImmutableAnchor));
    assert_eq!(
        w.spawn(Kind::Settlement, "wrong", At(s), Instant::new(1)),
        Err(WorldError::InvalidPresence)
    );
    assert_eq!(
        w.spawn(Kind::Character, "backdate", Unknown, Instant::new(0)),
        Err(WorldError::InvalidTime)
    );
    assert_eq!(
        w.spawn(
            Kind::Character,
            "unknown",
            At(EntityId::from_raw(999).unwrap()),
            Instant::new(1)
        ),
        Err(WorldError::UnknownEntity)
    );
    assert_eq!(
        w.retire(c, Instant::new(2), " "),
        Err(WorldError::EmptyReason)
    );
    w.relocate(c, At(s)).unwrap();
    assert_eq!(w.revision(), r);
    assert_eq!(w.residents(s).unwrap(), vec![c]);
    w.validate().unwrap();
    w.relocate(c, Unknown).unwrap();
    w.retire(s, Instant::new(2), "vacant").unwrap();
    assert_eq!(w.relocate(c, At(s)), Err(WorldError::Retired));
    assert_eq!(
        w.spawn(Kind::Character, "Y", Unknown, Instant::new(2))
            .unwrap()
            .raw(),
        4
    );
    w.validate().unwrap();
}
#[test]
fn instance_isolation() {
    let mut a = World::new(WorldKey::new(7));
    let mut b = World::new(WorldKey::new(7));
    let mut c = World::new(WorldKey::new(8));
    let id = a
        .spawn(Kind::Province, "A", Anchor, Instant::new(0))
        .unwrap();
    let h = a.handle(id).unwrap();
    b.spawn(Kind::Province, "A", Anchor, Instant::new(0))
        .unwrap();
    c.spawn(Kind::Province, "A", Anchor, Instant::new(0))
        .unwrap();
    assert!(c.resolve_ref(a.reference(id).unwrap()).is_none());
    assert_eq!(b.resolve(h), None);
    assert_eq!(c.resolve(h), None);
    assert_eq!(a.resolve(h), Some(id));
}
#[test]
fn provenance_not_identity() {
    let mut w = World::new(WorldKey::new(1));
    let a = w
        .spawn(Kind::Organization, "Guild", NonSpatial, Instant::new(0))
        .unwrap();
    let b = w
        .spawn(Kind::Organization, "Guild", Unknown, Instant::new(0))
        .unwrap();
    let o = LegacyOrigin {
        source: "one".into(),
        schema: 46,
        kind: Kind::Organization,
        legacy_id: 0,
    };
    w.bind_origin(a, o.clone()).unwrap();
    let rev = w.revision();
    assert_eq!(
        w.bind_origin(b, o.clone()),
        Err(WorldError::DuplicateOrigin)
    );
    assert_eq!(w.revision(), rev);
    w.retire(a, Instant::new(1), "closed").unwrap();
    assert_eq!(w.find_origin(&o), Some(a));
    assert_eq!(w.bind_origin(b, o), Err(WorldError::DuplicateOrigin));
    w.validate().unwrap();
}
#[test]
fn churn_and_index() {
    let mut w = World::new(WorldKey::new(11));
    let p = w
        .spawn(Kind::Province, "P", Anchor, Instant::new(0))
        .unwrap();
    let a = w
        .spawn(Kind::Settlement, "A", At(p), Instant::new(0))
        .unwrap();
    let b = w
        .spawn(Kind::Settlement, "B", At(p), Instant::new(0))
        .unwrap();
    let mut living = Vec::new();
    for i in 0..5000 {
        let id = w
            .spawn(
                Kind::Character,
                "C",
                At(if i % 2 == 0 { a } else { b }),
                Instant::new(i),
            )
            .unwrap();
        living.push(id);
        if i % 3 == 0 {
            let victim = living.remove(0);
            let h = w.handle(victim).unwrap();
            w.retire(victim, Instant::new(i), "test").unwrap();
            assert_eq!(w.resolve(h), None);
        }
        if i % 5 == 0 {
            if let Some(&v) = living.last() {
                w.relocate(v, At(b)).unwrap()
            }
        }
        if i % 100 == 0 {
            w.validate().unwrap();
        }
    }
    assert_eq!(w.of_kind(Kind::Character), living);
    let scanned: Vec<_> = w
        .records()
        .filter(|r| r.retirement.is_none() && w.presence(r.id) == Ok(At(b)))
        .map(|r| r.id)
        .collect();
    assert_eq!(w.residents(b).unwrap(), scanned);
    w.validate().unwrap();
}
#[test]
fn checked_units() {
    assert_eq!(Money::new(u64::MAX).checked_add(Money::new(1)), None);
    assert_eq!(People::new(0).checked_sub(People::new(1)), None);
    assert_eq!(Money::new(20).checked_sub(Money::new(5)).unwrap().raw(), 15);
}
#[test]
fn shared_read_queries() {
    let mut w = World::new(WorldKey::new(88));
    let p = w
        .spawn(Kind::Province, "P", Anchor, Instant::new(0))
        .unwrap();
    let places: Vec<_> = (0..4)
        .map(|_| {
            w.spawn(Kind::Settlement, "S", At(p), Instant::new(0))
                .unwrap()
        })
        .collect();
    for i in 0..4000 {
        w.spawn(
            Kind::Character,
            "C",
            At(places[i % places.len()]),
            Instant::new(0),
        )
        .unwrap();
    }
    let expected: Vec<_> = places.iter().map(|&s| w.residents(s).unwrap()).collect();
    let shared = &w;
    let actual = std::thread::scope(|scope| {
        let workers: Vec<_> = places
            .iter()
            .copied()
            .map(|s| scope.spawn(move || shared.residents(s).unwrap()))
            .collect();
        workers
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(expected, actual);
    w.validate().unwrap();
}
