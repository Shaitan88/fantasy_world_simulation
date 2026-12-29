import random
import unittest
from dataclasses import replace
from entities import MAX
from simtime import Calendar, Date, Month, Leap, Instant, Span, TimeError, DAY
from agenda import (Agenda, EventKey, EventKind, EventSpec, Event, Repeat, Schedule,
                    Cancel, Reschedule, QueueError, Disposition, Progress)

I = Instant
K = EventKey
CONT = Disposition.CONTINUE
STOP = Disposition.STOP


def spec(serial,at,phase=1,repeat=None,source=1,kind=EventKind.SIGNAL):
    return EventSpec(K(source,serial),I(at),phase,kind,repeat=repeat)


def noop(e):
    return CONT, ()


def calendar():
    return Calendar([Month('Frost',31),Month('Ash',28),Month('Thaw',31)],Leap(4,2,1))


class CalendarTests(unittest.TestCase):
    def test_epoch_boundaries_and_leap(self):
        c = calendar()
        self.assertEqual(c.from_instant(I(0)),Date(1,1,1))
        self.assertEqual(c.from_instant(I(31*DAY-1)),Date(1,1,31,DAY-1))
        self.assertEqual(c.from_instant(I(31*DAY)),Date(1,2,1))
        self.assertEqual(c.to_instant(Date(5,1,1)),I(361*DAY))
        self.assertEqual(c.days_in_month(4,2),29)
        self.assertEqual(c.days_in_month(5,2),28)
        with self.assertRaises(TimeError):
            c.to_instant(Date(3,2,29))

    def test_roundtrip_full_range(self):
        rng = random.Random(2026)
        c = calendar()
        for value in [0,1,DAY-1,DAY,MAX]+[rng.randrange(MAX+1) for _ in range(2500)]:
            i = I(value)
            self.assertEqual(c.to_instant(c.from_instant(i)),i)

    def test_anchor_does_not_drift(self):
        c = calendar()
        start = Date(3,1,31,23)
        b = c.add_months(start,1,31)
        self.assertEqual(b,Date(3,2,28,23))
        self.assertEqual(c.add_months(b,1,31),Date(3,3,31,23))
        self.assertEqual(c.add_months(start,4,31),Date(4,2,29,23))
        with self.assertRaises(TimeError):
            c.add_months(start,0,1)

    def test_invalid_calendar_and_overflow(self):
        for months,leap in [([],None),([Month('x',0)],None),([Month('x',1),Month('x',2)],None),
                            ([Month('x',1)],Leap(0,1,1)),([Month('x',65535)],Leap(4,1,1))]:
            with self.assertRaises(TimeError):
                Calendar(months,leap)
        c = calendar()
        for d in [Date(0,1,1),Date(1,0,1),Date(1,1,0),Date(1,1,1,DAY),Date(MAX,1,1)]:
            with self.assertRaises(TimeError):
                c.to_instant(d)
        with self.assertRaises(TimeError):
            I(MAX).add(Span(1))
        with self.assertRaises(TimeError):
            Span.days(MAX)
        self.assertEqual(I(30).elapsed_since(I(4)),Span(26))


class AgendaTests(unittest.TestCase):
    def test_stable_order_and_idle(self):
        events = [spec(3,20,1),spec(1,20,2),spec(2,20,1),spec(4,7,9)]
        traces = []
        for batch in (events,list(reversed(events))):
            a = Agenda()
            a.edit([Schedule(e) for e in batch])
            with self.assertRaisesRegex(QueueError,'due events'):
                a.advance_idle(I(20))
            self.assertEqual(a.now,I(0))
            trace = []
            def handler(e):
                trace.append(e.spec.key.serial)
                return noop(e)
            self.assertEqual(a.run_until(I(1000),4,handler),Progress(4,True))
            self.assertEqual(a.now,I(1000))
            a.validate()
            traces.append(trace)
        self.assertEqual(traces,[[4,2,3,1]]*2)

    def test_recurrence_and_stop(self):
        a = Agenda()
        a.edit([Schedule(spec(1,10,repeat=Repeat(Span(5),2))),
                Schedule(spec(2,12,repeat=Repeat(Span(7))))])
        out = []
        def handler(e):
            out.append((e.spec.at.seconds,e.spec.key.serial,e.occurrence))
            return (STOP if e.spec.key.serial==2 and e.occurrence==1 else CONT),()
        a.run_until(I(50),100,handler)
        self.assertEqual(out,[(10,1,0),(12,2,0),(15,1,1),(19,2,1),(20,1,2)])
        self.assertEqual(a.pending_count(),0)
        self.assertEqual(a.used_count(),2)
        with self.assertRaisesRegex(QueueError,'duplicate key'):
            a.edit([Schedule(spec(1,60))])

    def test_nested_causality_and_atomic_rejection(self):
        a = Agenda()
        a.edit([Schedule(spec(1,10,1)),Schedule(spec(2,10,1)),Schedule(spec(3,50))])
        t = a.peek_due(I(100))
        original = a.pending(),a.revision,a.now,a.used_count()
        for edits in ([Schedule(spec(4,9,2))],[Schedule(spec(4,10,1))],
                      [Schedule(spec(4,10,2)),Cancel(K(9,9))],
                      [Schedule(spec(4,20)),Schedule(spec(4,30))],
                      [Cancel(K(1,1))]):
            with self.assertRaises(QueueError):
                a.finish(t,CONT,edits)
            self.assertEqual((a.pending(),a.revision,a.now,a.used_count()),original)
        a.finish(t,CONT,[Schedule(spec(4,10,2)),Reschedule(K(1,3),I(12),1)])
        self.assertEqual(a.now,I(10))
        self.assertEqual([e.spec.key.serial for e in a.pending()],[2,4,3])
        with self.assertRaisesRegex(QueueError,'causal order'):
            a.edit([Schedule(spec(5,10,1))])
        a.run_until(I(20),100,noop)
        self.assertFalse(a.pending())
        a.validate()

    def test_ticket_and_handler_failure(self):
        a,b = Agenda(),Agenda()
        for q in (a,b):
            q.edit([Schedule(spec(1,1)),Schedule(spec(2,2))])
        t = a.peek_due(I(5))
        with self.assertRaisesRegex(QueueError,'foreign ticket'):
            b.finish(t)
        before = a.pending(),a.revision,a.now
        def fail(_):
            raise RuntimeError('handler failed')
        with self.assertRaises(RuntimeError):
            a.run_until(I(5),1,fail)
        self.assertEqual((a.pending(),a.revision,a.now),before)
        a.edit([Cancel(K(1,2))])
        with self.assertRaisesRegex(QueueError,'stale ticket'):
            a.finish(t)
        a.finish(a.peek_due(I(5)))

    def test_budget_and_same_instant_limit(self):
        a = Agenda(2)
        a.edit([Schedule(spec(i,10)) for i in range(1,4)])
        self.assertEqual(a.run_until(I(20),1,noop),Progress(1,False))
        self.assertEqual(a.now,I(10))
        self.assertEqual(a.run_until(I(20),1,noop),Progress(1,False))
        t = a.peek_due(I(20))
        with self.assertRaisesRegex(QueueError,'instant limit'):
            a.finish(t)
        self.assertEqual(a.pending_count(),1)
        a.edit([Reschedule(K(1,3),I(11),1)])
        self.assertEqual(a.run_until(I(20),1,noop),Progress(1,True))
        self.assertEqual(a.now,I(20))

    def test_noop_and_reschedule_back(self):
        a = Agenda()
        a.edit([Schedule(spec(1,10))])
        start = a.revision
        t = a.peek_due(I(30))
        self.assertEqual(a.edit([Reschedule(K(1,1),I(10),1)]),0)
        self.assertEqual(a.revision,start)
        for i in range(1000):
            a.edit([Reschedule(K(1,1),I(10+i%2),1)])
        with self.assertRaisesRegex(QueueError,'stale ticket'):
            a.finish(t)
        self.assertEqual(a.run_until(I(30),100,noop),Progress(1,True))
        a.validate()

    def test_overflow_and_invalid_batch(self):
        a = Agenda()
        for bad in [spec(0,10),spec(1,10,repeat=Repeat(Span(0))),spec(2,10,repeat=Repeat(Span(1),0))]:
            with self.assertRaises(QueueError):
                a.edit([Schedule(spec(3,10)),Schedule(bad)])
            self.assertEqual(a.pending_count(),0)
            self.assertEqual(a.used_count(),0)
        a.edit([Schedule(spec(1,MAX,repeat=Repeat(Span(1))))])
        t = a.peek_due(I(MAX))
        with self.assertRaisesRegex(QueueError,'overflow'):
            a.finish(t)
        self.assertEqual(a.now,I(0))
        a.finish(t,STOP)
        self.assertEqual(a.now,I(MAX))

    def test_randomized_reference(self):
        rng = random.Random(3181)
        a = Agenda()
        model = {}
        next_serial = 1
        for _ in range(2000):
            op = rng.randrange(4)
            if op==0 or not model:
                e = spec(next_serial,a.now.seconds+rng.randrange(1,100),rng.randrange(4))
                next_serial += 1
                a.edit([Schedule(e)])
                model[e.key] = Event(e)
            elif op==1:
                k = rng.choice(sorted(model))
                a.edit([Cancel(k)])
                del model[k]
            elif op==2:
                k = rng.choice(sorted(model))
                at = I(a.now.seconds+rng.randrange(1,100))
                phase = rng.randrange(4)
                a.edit([Reschedule(k,at,phase)])
                e = model[k]
                model[k] = replace(e,spec=replace(e.spec,at=at,phase=phase))
            else:
                expected = min(model.values(),key=lambda e:e.order)
                t = a.peek_due(I(MAX))
                self.assertEqual(t.event,expected)
                a.finish(t)
                del model[expected.spec.key]
            self.assertEqual(a.pending(),tuple(sorted(model.values(),key=lambda e:e.order)))
            a.validate()


if __name__ == '__main__':
    unittest.main()
