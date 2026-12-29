import unittest,random
from entities import *
class EntityTests(unittest.TestCase):
    def setUp(self):
        self.w=World(42);self.p=self.w.spawn(Kind.PROVINCE,'Ash',ANCHOR)
        self.a=self.w.spawn(Kind.SETTLEMENT,'A',at(self.p));self.b=self.w.spawn(Kind.SETTLEMENT,'B',at(self.p))
    def snapshot(self):return self.w.canonical(),self.w.revision,self.w.now,self.w._next
    def rejects(self,func,*args):
        old=self.snapshot()
        with self.assertRaises(ValueError):func(*args)
        self.assertEqual(self.snapshot(),old);self.w.validate()
    def test_golden(self):
        w=self.w;c=w.spawn(Kind.CHARACTER,'Mira',at(self.a),1);h=w.handle(c);e=w.spawn(Kind.ENTERPRISE,'Forge',at(self.b),1)
        o=Origin('python-world-a',46,Kind.CHARACTER,0);w.bind_origin(c,o)
        w.relocate(c,at(self.b));self.assertEqual(w.residents(self.a),())
        self.assertEqual(w.residents(self.b),(c,e));self.assertEqual(w.within_province(self.p),(self.a,self.b,c,e))
        w.retire(c,2,'test archive');d=w.spawn(Kind.CHARACTER,'Mira',UNKNOWN,2)
        self.assertEqual(d,6);self.assertEqual(w.handle(d).slot,h.slot);self.assertNotEqual(w.handle(d).generation,h.generation)
        self.assertIsNone(w.resolve(h));self.assertEqual(w.presence(e),at(self.b));self.assertEqual(w.find_origin(o),c);self.assertIsNotNone(w.resolve_ref(w.reference(c)).retirement)
        self.assertEqual(w.kind_ids(Kind.CHARACTER),(d,));self.assertEqual(w.revision,9);w.validate()
    def test_invalid_is_atomic(self):
        w=self.w;c=w.spawn(Kind.CHARACTER,'x',at(self.a),1)
        for f,args in [(w.retire,(self.p,2,'occupied')),(w.retire,(self.a,2,'occupied')),(w.relocate,(c,at(c))),(w.relocate,(c,NONSPATIAL)),(w.relocate,(self.a,at(self.b))),(w.spawn,(Kind.SETTLEMENT,'x',at(self.a),1)),(w.spawn,(Kind.CHARACTER,'X',UNKNOWN,0)),(w.spawn,(Kind.ITEM,'X',at(999),1)),(w.retire,(c,2,' ')),(w.spawn,(Kind.ITEM,' ',UNKNOWN,1))]:self.rejects(f,*args)
        rev=w.revision;w.relocate(c,at(self.a));self.assertEqual(w.revision,rev)
        w.relocate(c,UNKNOWN);w.retire(self.a,2,'vacant')
        self.rejects(w.relocate,c,at(self.a));self.rejects(w.retire,self.a,2,'again')
        self.assertEqual(w.spawn(Kind.ITEM,'X',UNKNOWN,2),5)
    def test_cross_world(self):
        h=self.w.handle(self.p)
        for k in [42,43]:
            other=World(k);other.spawn(Kind.PROVINCE,'Ash',ANCHOR)
            self.assertIsNone(other.resolve(h))
            if k!=42:self.assertIsNone(other.resolve_ref(self.w.reference(self.p)))
    def test_origin(self):
        w=self.w;a=w.spawn(Kind.ORGANIZATION,'Guild',NONSPATIAL);b=w.spawn(Kind.ORGANIZATION,'Guild',UNKNOWN)
        o=Origin('source',46,Kind.ORGANIZATION,0);w.bind_origin(a,o)
        self.rejects(w.bind_origin,b,o);self.rejects(w.bind_origin,a,Origin('source',46,Kind.ORGANIZATION,1))
        self.rejects(w.bind_origin,b,Origin('source',46,Kind.POLITY,0))
        w.retire(a,1,'closed');self.assertEqual(w.find_origin(o),a);self.rejects(w.bind_origin,b,o)
    def test_presence_meaning(self):
        a=self.w.spawn(Kind.POLITY,'kingdom',NONSPATIAL);b=self.w.spawn(Kind.POLITY,'unknown',UNKNOWN)
        self.assertNotEqual(self.w.presence(a),self.w.presence(b))
        self.assertEqual(self.w.residents(self.p),(self.a,self.b))
    def test_churn_randomized(self):
        w=self.w;r=random.Random(44);active=set()
        for i in range(5000):
            if active and r.randrange(3)==0:
                x=r.choice(sorted(active));h=w.handle(x);w.retire(x,i,'test');active.remove(x);self.assertIsNone(w.resolve(h))
            else:
                x=w.spawn(Kind.CHARACTER,'x',at(r.choice([self.p,self.a,self.b])),i);active.add(x)
            if active and r.randrange(3)==0:w.relocate(r.choice(sorted(active)),r.choice([UNKNOWN,at(self.a),at(self.b)]))
            if i%100==0:w.validate()
        self.assertEqual(w.kind_ids(Kind.CHARACTER),tuple(sorted(active)))
        for place in [self.p,self.a,self.b]:
            expected=tuple(x.id for x in w.records() if x.retirement is None and w.presence(x.id)==at(place))
            self.assertEqual(expected,w.residents(place))
        w.validate()
    def test_generation_burn(self):
        w=self.w;c=w.spawn(Kind.ITEM,'I',UNKNOWN);h=w.handle(c)
        # Controlled near-overflow injection for a boundary test.
        from dataclasses import replace
        final=replace(h,generation=MAX_SLOT);w._slots[h.slot]=(MAX_SLOT,c);w._records[c]=replace(w.record(c),handle=final)
        w._column.handles[w._column.row(h)]=final
        w.retire(c,1,'burn');d=w.spawn(Kind.ITEM,'new',UNKNOWN,1)
        self.assertNotEqual(w.handle(d).slot,h.slot);self.assertIsNone(w.resolve(final));w.validate()
    def test_exhaustion(self):
        w=self.w;w._next=MAX;self.rejects(w.spawn,Kind.ITEM,'I',UNKNOWN,0)
        w.revision=MAX;self.rejects(w.spawn,Kind.ITEM,'I',UNKNOWN,0)
if __name__=='__main__':unittest.main()
