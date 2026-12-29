use darkworld_kernel_probe::time::{
    Calendar, Date, Instant as I, Leap, Month, Span, TimeError, SECONDS_PER_DAY as DAY,
};
use darkworld_kernel_probe::timeline::{
    Agenda, Disposition as D, Edit, EventKey as K, EventKind, EventSpec, Progress, QueueError as E,
    Repeat,
};
fn date(year: u64, month: u16, day: u16, second_of_day: u32) -> Date {
    Date {
        year,
        month,
        day,
        second_of_day,
    }
}
fn cal() -> Calendar {
    Calendar::new(
        vec![
            Month {
                name: "Frost".into(),
                days: 31,
            },
            Month {
                name: "Ash".into(),
                days: 28,
            },
            Month {
                name: "Thaw".into(),
                days: 31,
            },
        ],
        Some(Leap {
            every: 4,
            month: 2,
            extra: 1,
        }),
    )
    .unwrap()
}
fn key(serial: u64) -> K {
    K { source: 1, serial }
}
fn spec(serial: u64, at: u64, phase: u16) -> EventSpec {
    EventSpec {
        key: key(serial),
        at: I::new(at),
        phase,
        kind: EventKind::Signal,
        subject: None,
        repeat: None,
    }
}
#[test]
fn calendar_boundaries_and_full_range() {
    let c = cal();
    assert_eq!(c.from_instant(I::new(0)), date(1, 1, 1, 0));
    assert_eq!(
        c.from_instant(I::new(31 * DAY - 1)),
        date(1, 1, 31, DAY as u32 - 1)
    );
    assert_eq!(c.to_instant(date(5, 1, 1, 0)), Ok(I::new(361 * DAY)));
    assert_eq!(c.days_in_month(4, 2), Ok(29));
    assert_eq!(c.days_in_month(5, 2), Ok(28));
    assert_eq!(c.to_instant(date(3, 2, 29, 0)), Err(TimeError::InvalidDate));
    let mut x = 2026u64;
    for raw in [0, 1, DAY - 1, DAY, u64::MAX]
        .into_iter()
        .chain((0..2500).map(|_| {
            x = darkworld_kernel_probe::mix(x);
            x
        }))
    {
        let at = I::new(raw);
        assert_eq!(c.to_instant(c.from_instant(at)), Ok(at));
    }
    assert_eq!(I::new(u64::MAX).checked_add(Span::new(1)), None);
    assert_eq!(Span::days(u64::MAX), None);
    assert_eq!(
        c.to_instant(date(u64::MAX, 1, 1, 0)),
        Err(TimeError::Overflow)
    );
}
#[test]
fn calendar_anchor_and_invalid() {
    let c = cal();
    let a = date(3, 1, 31, 23);
    let b = c.add_months(a, 1, 31).unwrap();
    assert_eq!(b, date(3, 2, 28, 23));
    assert_eq!(c.add_months(b, 1, 31), Ok(date(3, 3, 31, 23)));
    assert_eq!(c.add_months(a, 4, 31), Ok(date(4, 2, 29, 23)));
    assert_eq!(c.add_months(a, 0, 1), Err(TimeError::InvalidDate));
    assert!(matches!(
        Calendar::new(vec![], None),
        Err(TimeError::InvalidCalendar)
    ));
    assert!(matches!(
        Calendar::new(
            vec![Month {
                name: "x".into(),
                days: 65535
            }],
            Some(Leap {
                every: 4,
                month: 1,
                extra: 1
            })
        ),
        Err(TimeError::InvalidCalendar)
    ));
}
#[test]
fn stable_order_and_idle() {
    let m = [
        spec(3, 20, 1),
        spec(1, 20, 2),
        spec(2, 20, 1),
        spec(4, 7, 9),
    ];
    let mut reverse = m;
    reverse.reverse();
    for batch in [m, reverse] {
        let mut a = Agenda::new(100).unwrap();
        a.edit(&batch.map(Edit::Schedule)).unwrap();
        assert_eq!(a.advance_idle(I::new(20)), Err(E::DueEvents));
        let mut trace = vec![];
        assert_eq!(
            a.run_until(I::new(1000), 4, |e| {
                trace.push(e.spec.key.serial);
                Ok((D::Continue, vec![]))
            }),
            Ok(Progress {
                processed: 4,
                reached_target: true
            })
        );
        assert_eq!(trace, vec![4, 2, 3, 1]);
        assert_eq!(a.now(), I::new(1000));
        a.validate().unwrap();
    }
}
#[test]
fn recurrence_and_no_key_reuse() {
    let mut a = Agenda::new(100).unwrap();
    let mut b = spec(1, 10, 1);
    let mut c = spec(2, 12, 1);
    b.repeat = Some(Repeat {
        every: Span::new(5),
        remaining: Some(2),
    });
    c.repeat = Some(Repeat {
        every: Span::new(7),
        remaining: None,
    });
    a.edit(&[Edit::Schedule(b), Edit::Schedule(c)]).unwrap();
    let mut trace = vec![];
    a.run_until(I::new(50), 100, |e| {
        trace.push((e.spec.at.seconds(), e.spec.key.serial, e.occurrence));
        Ok((
            if e.spec.key == key(2) && e.occurrence == 1 {
                D::Stop
            } else {
                D::Continue
            },
            vec![],
        ))
    })
    .unwrap();
    assert_eq!(
        trace,
        vec![(10, 1, 0), (12, 2, 0), (15, 1, 1), (19, 2, 1), (20, 1, 2)]
    );
    assert_eq!(a.pending_count(), 0);
    assert_eq!(a.used_count(), 2);
    assert_eq!(
        a.edit(&[Edit::Schedule(spec(1, 60, 1))]),
        Err(E::DuplicateKey)
    );
}
#[test]
fn atomic_effects_and_causal_order() {
    let mut a = Agenda::new(100).unwrap();
    a.edit(&[
        Edit::Schedule(spec(1, 10, 1)),
        Edit::Schedule(spec(2, 10, 1)),
        Edit::Schedule(spec(3, 50, 1)),
    ])
    .unwrap();
    let t = a.peek_due(I::new(100)).unwrap().unwrap();
    let before = a.pending().copied().collect::<Vec<_>>();
    let rev = a.revision();
    for (edits, error) in [
        (vec![Edit::Schedule(spec(4, 9, 2))], E::Past),
        (vec![Edit::Schedule(spec(4, 10, 1))], E::CausalOrder),
        (
            vec![Edit::Schedule(spec(4, 10, 2)), Edit::Cancel(key(99))],
            E::MissingEvent,
        ),
        (
            vec![
                Edit::Schedule(spec(4, 20, 1)),
                Edit::Schedule(spec(4, 30, 1)),
            ],
            E::DuplicateEdit,
        ),
        (vec![Edit::Cancel(key(1))], E::CurrentEvent),
    ] {
        assert_eq!(a.finish(&t, D::Continue, &edits), Err(error));
        assert_eq!(a.revision(), rev);
        assert_eq!(a.pending().copied().collect::<Vec<_>>(), before);
        assert_eq!(a.now(), I::new(0));
    }
    a.finish(
        &t,
        D::Continue,
        &[
            Edit::Schedule(spec(4, 10, 2)),
            Edit::Reschedule {
                key: key(3),
                at: I::new(12),
                phase: 1,
            },
        ],
    )
    .unwrap();
    assert_eq!(
        a.pending().map(|e| e.spec.key.serial).collect::<Vec<_>>(),
        vec![2, 4, 3]
    );
    a.validate().unwrap();
}
#[test]
fn stale_foreign_handler_failure_and_budget() {
    let mut a = Agenda::new(2).unwrap();
    let mut b = Agenda::new(2).unwrap();
    let edits = [
        Edit::Schedule(spec(1, 10, 1)),
        Edit::Schedule(spec(2, 10, 1)),
        Edit::Schedule(spec(3, 10, 1)),
    ];
    a.edit(&edits).unwrap();
    b.edit(&edits).unwrap();
    let t = a.peek_due(I::new(20)).unwrap().unwrap();
    assert_eq!(b.finish(&t, D::Continue, &[]), Err(E::ForeignTicket));
    assert_eq!(
        a.run_until(I::new(20), 1, |_| Err(E::InvalidKey)),
        Err(E::InvalidKey)
    );
    assert_eq!(a.now(), I::new(0));
    assert_eq!(
        a.edit(&[Edit::Reschedule {
            key: key(1),
            at: I::new(10),
            phase: 1
        }]),
        Ok(0)
    );
    assert_eq!(
        a.run_until(I::new(20), 1, |_| Ok((D::Continue, vec![]))),
        Ok(Progress {
            processed: 1,
            reached_target: false
        })
    );
    assert_eq!(a.finish(&t, D::Continue, &[]), Err(E::StaleTicket));
    a.run_until(I::new(20), 1, |_| Ok((D::Continue, vec![])))
        .unwrap();
    let t = a.peek_due(I::new(20)).unwrap().unwrap();
    assert_eq!(a.finish(&t, D::Continue, &[]), Err(E::InstantLimit));
    a.edit(&[Edit::Reschedule {
        key: key(3),
        at: I::new(11),
        phase: 1,
    }])
    .unwrap();
    assert_eq!(
        a.run_until(I::new(20), 1, |_| Ok((D::Continue, vec![]))),
        Ok(Progress {
            processed: 1,
            reached_target: true
        })
    );
    a.validate().unwrap();
}
#[test]
fn overflow_no_partial_commit() {
    let mut a = Agenda::new(100).unwrap();
    let mut e = spec(1, 10, 1);
    e.repeat = Some(Repeat {
        every: Span::new(0),
        remaining: None,
    });
    assert_eq!(
        a.edit(&[Edit::Schedule(spec(2, 3, 1)), Edit::Schedule(e)]),
        Err(E::InvalidRepeat)
    );
    assert_eq!(a.pending_count(), 0);
    assert_eq!(a.used_count(), 0);
    e.at = I::new(u64::MAX);
    e.repeat = Some(Repeat {
        every: Span::new(1),
        remaining: None,
    });
    a.edit(&[Edit::Schedule(e)]).unwrap();
    let t = a.peek_due(I::new(u64::MAX)).unwrap().unwrap();
    assert_eq!(a.finish(&t, D::Continue, &[]), Err(E::Overflow));
    assert_eq!(a.now(), I::new(0));
    a.finish(&t, D::Stop, &[]).unwrap();
    assert_eq!(a.now(), I::new(u64::MAX));
}
