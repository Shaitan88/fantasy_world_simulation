import threading
import time
import unittest
from components import (ComponentWorld, ComponentId as C, Scope, AccessPlan, Mutation, Vitality, Classification, ComponentError)
from entities import Kind, UNKNOWN
from simtime import Instant
from scheduler import Task, Scheduler, plan_waves, RunFailure, ScheduleError

P = AccessPlan([C.VITALITY],[C.VITALITY])
Q = AccessPlan([C.CLASSIFICATION],[C.CLASSIFICATION])
RO = AccessPlan([C.VITALITY])


def noop(s):
    return ()


def increment(s):
    return [Mutation(r.id,C.VITALITY,Vitality(s.get(r.id,C.VITALITY).current+1,100)) for r in s.rows]


def fixture():
    w=ComponentWorld(1)
    ids=[w.spawn(Kind.CHARACTER,f'C{i}',UNKNOWN) for i in range(6)]
    w.commit_components(w.snapshot(P),[Mutation(i,C.VITALITY,Vitality(0,100)) for i in ids])
    return w,ids


class SchedulerTests(unittest.TestCase):
    def test_scopes_and_dag(self):
        w,ids=fixture()
        tasks=[Task(1,P,noop,Scope(ids[:3])),Task(2,P,noop,Scope(ids[3:])),
               Task(3,RO,noop,Scope(ids[:3])),Task(4,Q,noop,after=(1,2)),
               Task(5,P,noop,after=(3,4))]
        expected=((1,2),(3,4),(5,))
        self.assertEqual(plan_waves(tasks),expected)
        self.assertEqual(plan_waves(reversed(tasks)),expected)
        self.assertTrue(Scope().overlaps(Scope(ids)))
        self.assertFalse(Scope().overlaps(Scope([])))

    def test_invalid_graph_and_scope_before_commit(self):
        w,ids=fixture()
        before=w.canonical(),w.revision
        invalid=[
            [Task(1,P,increment),Task(2,Q,noop,after=(3,)),Task(3,Q,noop,after=(2,))],
            [Task(1,P,increment),Task(1,Q,noop)],
            [Task(1,P,increment),Task(2,Q,noop,after=(99,))],
            [Task(1,P,increment),Task(2,Q,noop,required=(C.VITALITY,))],
            [Task(1,P,increment),Task(2,Q,noop,Scope([999]),after=(1,))],
        ]
        with Scheduler(2) as scheduler:
            for tasks in invalid:
                with self.assertRaises(RunFailure) as ctx:
                    scheduler.run(w,tasks)
                self.assertIsNone(ctx.exception.failed_wave)
                self.assertEqual((w.canonical(),w.revision),before)

    def test_worker_count_independence_and_pool_reuse(self):
        canonical=[]
        for workers in [1,2,4,8]:
            w,ids=fixture()
            tasks=[Task(1,P,increment,Scope(ids[:3])),Task(2,P,increment,Scope(ids[3:])),
                   Task(3,P,increment,after=(1,2))]
            with Scheduler(workers) as scheduler:
                for _ in range(4):
                    report=scheduler.run(w,reversed(tasks) if workers%2==0 else tasks)
                    self.assertEqual([x.tasks for x in report],[(1,2),(3,)])
                    self.assertEqual([x.changes for x in report],[6,6])
                    self.assertEqual([x.revision_after-x.revision_before for x in report],[1,1])
            self.assertTrue(all(w.snapshot(RO).get(i,C.VITALITY).current==8 for i in ids))
            canonical.append((w.canonical(),w.revision))
            w.validate()
        self.assertTrue(all(x==canonical[0] for x in canonical))

    def test_actual_threads_overlap(self):
        w,ids=fixture()
        barrier=threading.Barrier(2,timeout=5)
        names=set();lock=threading.Lock()
        def handler(s):
            with lock:names.add(threading.current_thread().name)
            barrier.wait()
            return increment(s)
        with Scheduler(2) as scheduler:
            report=scheduler.run(w,[Task(1,P,handler,Scope(ids[:3])),Task(2,P,handler,Scope(ids[3:]))])
        self.assertEqual(len(names),2)
        self.assertEqual(len(report),1)

    def test_sibling_merge_atomicity_and_scope(self):
        w,ids=fixture();a,b=ids[:2]
        s1=w.snapshot(P,scope=Scope([a]));s2=w.snapshot(P,scope=Scope([b]))
        before=w.canonical(),w.revision
        for bad in [Mutation(b,C.VITALITY,Vitality(101,100)),Mutation(a,C.VITALITY,Vitality(2,100)),
                    Mutation(b,C.CLASSIFICATION,Classification('a:b'))]:
            with self.assertRaises(ComponentError):
                w.commit_wave([(s1,[Mutation(a,C.VITALITY,Vitality(1,100))]),(s2,[bad])])
            self.assertEqual((w.canonical(),w.revision),before)
        count=w.commit_wave([(s1,[Mutation(a,C.VITALITY,Vitality(1,100))]),(s2,[Mutation(b,C.VITALITY,Vitality(2,100))])])
        self.assertEqual(count,2);self.assertEqual(w.revision,before[1]+1)
        with self.assertRaisesRegex(ComponentError,'stale snapshot'):
            w.commit_wave([(s1,[])])
        w.validate()

    def test_conflict_even_if_query_empty(self):
        w,ids=fixture()
        empty=w.snapshot(AccessPlan([C.CLASSIFICATION],[C.VITALITY]),required=[C.CLASSIFICATION],scope=Scope([ids[0]]))
        self.assertFalse(empty.rows)
        s=w.snapshot(P,scope=Scope([ids[0]]))
        with self.assertRaisesRegex(ComponentError,'conflicting plans'):
            w.commit_wave([(empty,[]),(s,[])])
        foreign=ComponentWorld(1);foreign.spawn(Kind.CHARACTER,'foreign',UNKNOWN)
        t=foreign.snapshot(P)
        with self.assertRaisesRegex(ComponentError,'foreign snapshot'):
            w.commit_wave([(t,[])])

    def test_handler_failure_drains_siblings_and_preserves_prior_wave(self):
        w,ids=fixture()
        completed=threading.Event()
        def bad(s):raise ValueError('bad')
        def delayed(s):
            time.sleep(.02);completed.set();return increment(s)
        tasks=[Task(1,P,increment),Task(2,P,bad,Scope(ids[:3]),after=(1,)),
               Task(3,P,delayed,Scope(ids[3:]),after=(1,))]
        rev=w.revision
        with Scheduler(2) as scheduler:
            with self.assertRaises(RunFailure) as ctx:scheduler.run(w,tasks)
            self.assertEqual(ctx.exception.task,2)
            self.assertEqual(ctx.exception.failed_wave,1)
            self.assertEqual(len(ctx.exception.completed),1)
            self.assertTrue(completed.is_set())
            self.assertEqual(w.revision,rev+1)
            self.assertTrue(all(w.snapshot(RO).get(i,C.VITALITY).current==1 for i in ids))
            scheduler.run(w,[Task(1,P,increment)])
            self.assertTrue(all(w.snapshot(RO).get(i,C.VITALITY).current==2 for i in ids))

    def test_stable_error_and_invalid_mutation(self):
        w,ids=fixture()
        def fail(s):
            time.sleep(.01)
            raise ValueError('lower id')
        def fast(s):raise ValueError('higher id')
        before=w.canonical(),w.revision
        with Scheduler(2) as scheduler:
            with self.assertRaises(RunFailure) as ctx:scheduler.run(w,[Task(2,P,fast,Scope(ids[:3])),Task(1,P,fail,Scope(ids[3:]))])
            self.assertEqual(ctx.exception.task,1)
            def invalid(s):return [Mutation(ids[0],C.VITALITY,Vitality(101,100))]
            with self.assertRaises(RunFailure):scheduler.run(w,[Task(1,P,invalid,Scope(ids[:3])),Task(2,P,increment,Scope(ids[3:]))])
            self.assertEqual((w.canonical(),w.revision),before)

    def test_typed_clock_and_snapshot_invalidated(self):
        w,ids=fixture();old=w.snapshot(P)
        w.advance_time(Instant(1))
        self.assertEqual(w.now,Instant(1))
        with self.assertRaisesRegex(ComponentError,'stale snapshot'):
            w.commit_wave([(old,[])])
        with self.assertRaises(ValueError):w.advance_time(Instant(0))
        i=w.spawn(Kind.CREATURE,'C',UNKNOWN,Instant(2))
        w.retire(i,Instant(3),'done')
        self.assertEqual(w.record(i).created,Instant(2))
        self.assertEqual(w.record(i).retirement.at,Instant(3))
        self.assertEqual(w.snapshot(P).at,Instant(3))
        w.validate()

    def test_closed_pool(self):
        w,ids=fixture()
        for workers in (0,257,True):
            with self.assertRaises(ScheduleError):Scheduler(workers)
        s=Scheduler(1);s.close();s.close()
        with self.assertRaisesRegex(ScheduleError,'closed pool'):s.run(w,[])


if __name__=='__main__':unittest.main()
