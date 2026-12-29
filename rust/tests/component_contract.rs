use darkworld_kernel_probe::components::{
    AccessPlan, Change, Classification, ComponentError as E, ComponentId as C, Durability,
    Mutation, Value, Vitality, CATALOG,
};
use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::origin::LegacyOrigin;
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::world::{Presence, World};

fn fixture() -> (World, [EntityId; 3], AccessPlan) {
    let mut w = World::new(WorldKey::new(1));
    let a = w
        .spawn(Kind::Character, "A", Presence::Unknown, Instant::new(0))
        .unwrap();
    let b = w
        .spawn(Kind::Creature, "B", Presence::Unknown, Instant::new(0))
        .unwrap();
    let i = w
        .spawn(Kind::Item, "I", Presence::Unknown, Instant::new(0))
        .unwrap();
    let cs = [C::Vitality, C::Durability, C::Classification];
    (w, [a, b, i], AccessPlan::new(&cs, &cs).unwrap())
}
fn vit(entity: EntityId, current: u64, maximum: u64) -> Mutation {
    Mutation {
        entity,
        change: Change::Set(Value::Vitality(Vitality { current, maximum })),
    }
}
fn class(entity: EntityId) -> Mutation {
    Mutation {
        entity,
        change: Change::Set(Value::Classification(Classification {
            definition: "beast:wolf".into(),
        })),
    }
}
fn populate(w: &mut World, [a, b, i]: [EntityId; 3], p: &AccessPlan) {
    let s = w.snapshot(p, None, &[]).unwrap();
    assert_eq!(
        w.commit_components(
            &s,
            &[
                vit(a, 5, 10),
                vit(b, 9, 9),
                class(b),
                Mutation {
                    entity: i,
                    change: Change::Set(Value::Durability(Durability { basis_points: 5000 }))
                }
            ]
        ),
        Ok(4)
    );
}
#[test]
fn catalogue_and_conflicts() {
    let keys = [
        "core.presence",
        "core.legacy_origin",
        "core.vitality",
        "core.durability",
        "core.classification",
    ];
    for (i, d) in CATALOG.iter().enumerate() {
        assert_eq!(C::from_code(i as u16 + 1), Some(d.id));
        assert_eq!(d.key, keys[i]);
        assert_eq!(d.schema, 1);
    }
    assert_eq!(C::from_code(0), None);
    assert_eq!(C::from_code(6), None);
    assert_eq!(AccessPlan::new(&[], &[C::Presence]), Err(E::AccessDenied));
    assert_eq!(
        AccessPlan::new(&[], &[C::LegacyOrigin]),
        Err(E::AccessDenied)
    );
    let a = AccessPlan::new(&[], &[C::Vitality]).unwrap();
    let b = AccessPlan::new(&[C::Vitality], &[]).unwrap();
    assert!(a.conflicts(&b));
    assert!(b.conflicts(&a));
    assert!(a.conflicts(&a));
    assert!(!b.conflicts(&b));
    assert!(!a.conflicts(&AccessPlan::new(&[], &[C::Durability]).unwrap()));
}
#[test]
fn join_projection_and_scope() {
    let (mut w, ids, p) = fixture();
    let [a, b, _] = ids;
    populate(&mut w, ids, &p);
    let s = w
        .snapshot(&p, None, &[C::Vitality, C::Classification])
        .unwrap();
    assert_eq!(s.rows().iter().map(|r| r.id).collect::<Vec<_>>(), vec![b]);
    assert_eq!(
        s.get(b, C::Vitality),
        Ok(Some(&Value::Vitality(Vitality {
            current: 9,
            maximum: 9
        })))
    );
    assert_eq!(s.get(b, C::Durability), Ok(None));
    assert_eq!(s.get(b, C::Presence), Err(E::AccessDenied));
    assert_eq!(s.get(a, C::Vitality), Err(E::OutsideScope));
    assert_eq!(
        w.commit_components(&s, &[vit(a, 2, 10)]),
        Err(E::OutsideScope)
    );
    assert!(matches!(
        w.snapshot(&p, None, &[C::Presence]),
        Err(E::AccessDenied)
    ));
    let write_only = AccessPlan::new(&[], &[C::Vitality]).unwrap();
    let s = w.snapshot(&write_only, Some(Kind::Character), &[]).unwrap();
    assert_eq!(s.get(a, C::Vitality), Err(E::AccessDenied));
    assert_eq!(w.commit_components(&s, &[vit(a, 3, 10)]), Ok(1));
    w.validate().unwrap();
}
#[test]
fn preflight_atomic_and_deterministic() {
    let (mut w, ids, p) = fixture();
    let [a, b, i] = ids;
    let s = w.snapshot(&p, None, &[]).unwrap();
    let rev = w.revision();
    for (bad, error) in [
        (vit(b, 11, 10), E::InvalidComponent),
        (vit(i, 1, 1), E::InvalidComponent),
        (vit(a, 2, 10), E::DuplicateMutation),
        (
            Mutation {
                entity: b,
                change: Change::Remove(C::Vitality),
            },
            E::MissingComponent,
        ),
        (
            Mutation {
                entity: b,
                change: Change::Remove(C::Presence),
            },
            E::AccessDenied,
        ),
        (
            Mutation {
                entity: i,
                change: Change::Set(Value::Durability(Durability {
                    basis_points: 10001,
                })),
            },
            E::InvalidComponent,
        ),
        (
            Mutation {
                entity: b,
                change: Change::Set(Value::Classification(Classification {
                    definition: "bad: Bad".into(),
                })),
            },
            E::InvalidComponent,
        ),
    ] {
        assert_eq!(w.commit_components(&s, &[vit(a, 1, 10), bad]), Err(error));
        assert_eq!(w.revision(), rev);
        assert_eq!(
            w.snapshot(&p, None, &[]).unwrap().get(a, C::Vitality),
            Ok(None)
        );
        w.validate().unwrap();
    }
    let (mut other, _, _) = fixture();
    let next = other.snapshot(&p, None, &[]).unwrap();
    let m = [vit(a, 1, 10), vit(b, 2, 10), class(b)];
    let mut reversed = m.clone();
    reversed.reverse();
    w.commit_components(&s, &m).unwrap();
    other.commit_components(&next, &reversed).unwrap();
    assert_eq!(
        w.snapshot(&p, None, &[]).unwrap().rows(),
        other.snapshot(&p, None, &[]).unwrap().rows()
    );
}
#[test]
fn stale_foreign_noop_and_lifecycle() {
    let (mut w, ids, p) = fixture();
    let [a, b, _] = ids;
    populate(&mut w, ids, &p);
    let s = w.snapshot(&p, None, &[]).unwrap();
    assert_eq!(w.commit_components(&s, &[]), Ok(0));
    assert_eq!(w.commit_components(&s, &[vit(a, 5, 10)]), Ok(0));
    assert_eq!(w.revision(), s.revision());
    assert_eq!(
        w.commit_components(
            &s,
            &[Mutation {
                entity: a,
                change: Change::Remove(C::Vitality)
            }]
        ),
        Ok(1)
    );
    assert_eq!(
        s.get(a, C::Vitality),
        Ok(Some(&Value::Vitality(Vitality {
            current: 5,
            maximum: 10
        })))
    );
    assert_eq!(w.commit_components(&s, &[]), Err(E::StaleSnapshot));
    let (mut other, _, _) = fixture();
    assert_eq!(other.commit_components(&s, &[]), Err(E::ForeignSnapshot));
    w.bind_origin(
        b,
        LegacyOrigin {
            source: "old".into(),
            schema: 1,
            kind: Kind::Creature,
            legacy_id: 17,
        },
    )
    .unwrap();
    let h = w.handle(b).unwrap();
    w.retire(b, Instant::new(1), "dead").unwrap();
    let n = w
        .spawn(Kind::Creature, "new", Presence::Unknown, Instant::new(1))
        .unwrap();
    assert_eq!(w.resolve(h), None);
    assert!(w.origin(b).is_some());
    let s = w.snapshot(&p, None, &[]).unwrap();
    assert_eq!(s.get(n, C::Vitality), Ok(None));
    assert_eq!(s.get(n, C::Classification), Ok(None));
    let q = AccessPlan::new(&[C::LegacyOrigin], &[]).unwrap();
    assert!(w
        .snapshot(&q, None, &[C::LegacyOrigin])
        .unwrap()
        .rows()
        .is_empty());
    w.validate().unwrap();
}

#[test]
fn detached_projection_shared_read() {
    let (mut w, ids, p) = fixture();
    let [a, b, _] = ids;
    populate(&mut w, ids, &p);
    let s = w.snapshot(&p, None, &[]).unwrap();
    std::thread::scope(|scope| {
        let view = &s;
        let worker = scope.spawn(move || view.vitality(a).unwrap().copied());
        w.commit_components(&s, &[vit(a, 1, 10)]).unwrap();
        assert_eq!(
            worker.join().unwrap(),
            Some(Vitality {
                current: 5,
                maximum: 10
            })
        );
    });
    assert_eq!(
        s.classification(b).unwrap().unwrap().definition,
        "beast:wolf"
    );
    assert_eq!(
        w.snapshot(&p, None, &[])
            .unwrap()
            .vitality(a)
            .unwrap()
            .copied(),
        Some(Vitality {
            current: 1,
            maximum: 10
        })
    );
}
