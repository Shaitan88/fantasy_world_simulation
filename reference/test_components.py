import unittest
from dataclasses import FrozenInstanceError
from entities import Kind, UNKNOWN, Origin, MAX
from components import (ComponentId as C, ComponentWorld, AccessPlan, Mutation, Vitality,
                        Durability, Classification, ComponentError, CATALOG)


class ComponentTests(unittest.TestCase):
    def setUp(self):
        self.w = ComponentWorld(1)
        self.a = self.w.spawn(Kind.CHARACTER, 'A', UNKNOWN)
        self.b = self.w.spawn(Kind.CREATURE, 'B', UNKNOWN)
        self.i = self.w.spawn(Kind.ITEM, 'I', UNKNOWN)
        self.p = AccessPlan([C.VITALITY, C.CLASSIFICATION, C.DURABILITY],
                            [C.VITALITY, C.CLASSIFICATION, C.DURABILITY])

    def populate(self):
        return self.w.commit_components(self.w.snapshot(self.p), [
            Mutation(self.a, C.VITALITY, Vitality(5, 10)),
            Mutation(self.b, C.VITALITY, Vitality(9, 9)),
            Mutation(self.b, C.CLASSIFICATION, Classification('beast:wolf')),
            Mutation(self.i, C.DURABILITY, Durability(5000)),
        ])

    def test_catalog(self):
        self.assertEqual([(int(c), d.key, d.schema) for c, d in CATALOG.items()],
                         [(1,'core.presence',1),(2,'core.legacy_origin',1),(3,'core.vitality',1),
                          (4,'core.durability',1),(5,'core.classification',1)])
        for c in (C.PRESENCE, C.LEGACY_ORIGIN):
            with self.assertRaisesRegex(ComponentError, 'access denied'):
                AccessPlan(writes=[c])

    def test_join_and_projection(self):
        self.assertEqual(self.populate(), 4)
        s = self.w.snapshot(self.p, required=[C.VITALITY, C.CLASSIFICATION])
        self.assertEqual([r.id for r in s.rows], [self.b])
        self.assertEqual(s.get(self.b, C.VITALITY), Vitality(9, 9))
        self.assertIsNone(s.get(self.b, C.DURABILITY))
        with self.assertRaisesRegex(ComponentError, 'access denied'):
            s.get(self.b, C.PRESENCE)
        with self.assertRaisesRegex(ComponentError, 'outside scope'):
            s.get(self.a, C.VITALITY)
        self.assertEqual([r.id for r in self.w.snapshot(self.p, Kind.CHARACTER).rows], [self.a])
        with self.assertRaisesRegex(ComponentError, 'access denied'):
            self.w.snapshot(self.p, required=[C.PRESENCE])

    def test_conflicts_and_write_only(self):
        a = AccessPlan(writes=[C.VITALITY])
        self.assertTrue(a.conflicts(AccessPlan(reads=[C.VITALITY])))
        self.assertTrue(a.conflicts(a))
        self.assertFalse(a.conflicts(AccessPlan(writes=[C.DURABILITY])))
        self.assertFalse(AccessPlan([C.VITALITY]).conflicts(AccessPlan([C.VITALITY])))
        s = self.w.snapshot(a)
        with self.assertRaisesRegex(ComponentError, 'access denied'):
            s.get(self.a, C.VITALITY)
        self.assertEqual(self.w.commit_components(s,[Mutation(self.a,C.VITALITY,Vitality(1,2))]), 1)

    def test_atomic_rejects_bad_batch(self):
        for bad in (
            Mutation(self.b,C.VITALITY,Vitality(11,10)),
            Mutation(self.i,C.VITALITY,Vitality(1,2)),
            Mutation(self.i,C.DURABILITY,Durability(-1)),
            Mutation(self.b,C.CLASSIFICATION,Classification('Bad: wolf')),
            Mutation(self.b,C.VITALITY,None),
            Mutation(self.i,C.DURABILITY,True),
            Mutation(999,C.DURABILITY,Durability(100)),
            Mutation(self.a,C.VITALITY,Vitality(1,2)),
            Mutation(self.b,C.PRESENCE,UNKNOWN),
        ):
            before = self.w.canonical(), self.w.revision
            with self.assertRaises(ComponentError):
                self.w.commit_components(self.w.snapshot(self.p),
                    [Mutation(self.a,C.VITALITY,Vitality(5,10)),bad])
            self.assertEqual((self.w.canonical(),self.w.revision),before)
            self.w.validate()

    def test_scoped_write_and_stale(self):
        self.populate()
        s = self.w.snapshot(self.p, Kind.CREATURE)
        with self.assertRaisesRegex(ComponentError,'outside scope'):
            self.w.commit_components(s,[Mutation(self.a,C.VITALITY,Vitality(2,10))])
        self.w.commit_components(s,[Mutation(self.b,C.VITALITY,Vitality(3,9))])
        self.assertEqual(s.get(self.b,C.VITALITY),Vitality(9,9))
        with self.assertRaises(FrozenInstanceError):
            s.rows[0].id = 0
        with self.assertRaisesRegex(ComponentError,'stale snapshot'):
            self.w.commit_components(s,[])
        x = ComponentWorld(1)
        with self.assertRaisesRegex(ComponentError,'foreign snapshot'):
            x.commit_components(s,[])

    def test_lifecycle_and_origin(self):
        self.populate()
        self.w.bind_origin(self.b,Origin('old',1,Kind.CREATURE,17))
        h = self.w.handle(self.b)
        self.w.retire(self.b,1,'dead')
        n = self.w.spawn(Kind.CREATURE,'New',UNKNOWN,1)
        self.assertEqual(self.w.handle(n).slot,h.slot)
        self.assertIsNone(self.w.resolve(h))
        self.assertIsNone(self.w.snapshot(self.p).get(n,C.VITALITY))
        self.assertIsNotNone(self.w.origin(self.b))
        self.assertFalse(self.w.snapshot(AccessPlan([C.LEGACY_ORIGIN]),required=[C.LEGACY_ORIGIN]).rows)
        self.w.validate()

    def test_noop_removal_and_revision(self):
        self.populate()
        s = self.w.snapshot(self.p)
        self.assertEqual(self.w.commit_components(s,[]),0)
        self.assertEqual(self.w.commit_components(s,[Mutation(self.a,C.VITALITY,Vitality(5,10))]),0)
        self.assertEqual(self.w.revision,s.revision)
        self.assertEqual(self.w.commit_components(s,[Mutation(self.a,C.VITALITY)]),1)
        self.assertEqual(self.w.revision,s.revision+1)
        self.assertIsNone(self.w.snapshot(self.p).get(self.a,C.VITALITY))
        self.w.validate()

    def test_revision_exhaustion(self):
        self.w.revision = MAX
        before = self.w.canonical()
        with self.assertRaisesRegex(ValueError,'revision exhausted'):
            self.w.commit_components(self.w.snapshot(self.p),[Mutation(self.a,C.VITALITY,Vitality(1,1))])
        self.assertEqual(self.w.canonical(),before)

    def test_random_churn_against_model(self):
        import random
        rng = random.Random(2026)
        model = {self.a: None, self.b: None}
        p = AccessPlan([C.VITALITY], [C.VITALITY])
        for step in range(500):
            op = rng.randrange(4)
            if op == 0 or not model:
                i = self.w.spawn(Kind.CREATURE, 'C', UNKNOWN, step)
                model[i] = None
            else:
                i = rng.choice(sorted(model))
                if op == 1:
                    self.w.retire(i, step, 'test')
                    del model[i]
                elif op == 2:
                    v = Vitality(rng.randrange(11), 10)
                    self.w.commit_components(self.w.snapshot(p), [Mutation(i, C.VITALITY, v)])
                    model[i] = v
                elif model[i] is not None:
                    self.w.commit_components(self.w.snapshot(p), [Mutation(i, C.VITALITY)])
                    model[i] = None
            s = self.w.snapshot(p, required=[C.VITALITY])
            self.assertEqual([(r.id, s.get(r.id, C.VITALITY)) for r in s.rows],
                             [(i, v) for i, v in sorted(model.items()) if v is not None])
            self.w.validate()

    def test_order_independent(self):
        other = ComponentWorld(2)
        for k,n in [(Kind.CHARACTER,'A'),(Kind.CREATURE,'B'),(Kind.ITEM,'I')]:
            other.spawn(k,n,UNKNOWN)
        m = [Mutation(self.a,C.VITALITY,Vitality(1,3)),Mutation(self.b,C.VITALITY,Vitality(2,4)),
             Mutation(self.b,C.CLASSIFICATION,Classification('beast:wolf'))]
        self.w.commit_components(self.w.snapshot(self.p),m)
        other.commit_components(other.snapshot(self.p),reversed(m))
        self.assertEqual(self.w.canonical(),other.canonical())


if __name__ == '__main__':
    unittest.main()
