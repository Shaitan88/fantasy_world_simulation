import unittest
from kernel import *
class Contracts(unittest.TestCase):
    def test_conflict_and_cash(self):
        rows=[Buyer(1,20),Buyer(2,30),Buyer(3,0)]
        a=[Intent(2,10,5,0),Intent(1,10,6,9),Intent(3,10,99,0)]
        result=clear(rows,Offer(0,7,3),a)
        self.assertEqual(result[1:3],(0,21))
        self.assertEqual([(x.buyer,x.quantity) for x in result[3]],[(1,6),(2,1)])
        self.assertEqual(rows,[Buyer(1,20),Buyer(2,30),Buyer(3,0)])
        self.assertEqual(result,clear(rows,Offer(0,7,3),reversed(a)))
    def test_invalid_is_atomic(self):
        rows=[Buyer(1,10)]
        for intents in ([Intent(2,1,1,0)],[Intent(1,-1,1,0)],[Intent(1,1,1,0)]*2):
            with self.assertRaises(ValueError):clear(rows,Offer(0,3,1),intents)
        self.assertEqual(rows,[Buyer(1,10)])
    def test_no_trade(self):
        self.assertEqual(clear([Buyer(1,10)],Offer(0,3,5),[Intent(1,3,4,0)])[1:3],(3,0))
    def test_workers(self):
        rows=[Buyer(i,100+i) for i in range(1,4001)]
        a=prices(rows,42,12,1)
        for n in (2,4):
            self.assertEqual(a,prices(rows,42,12,n))
        self.assertEqual(clear(rows,Offer(0,1000,7),a),clear(list(reversed(rows)),Offer(0,1000,7),reversed(a)))
    def test_rng_vectors(self):
        self.assertEqual([draw(42,12,i,2) for i in range(1,6)], [17112844412462867153,17139537981973002706,18269123618866444978,14335186954854203978,2442635910361537222])
        self.assertNotEqual(draw(42,12,1,2),draw(42,12,1,3))
    def test_timeline(self):
        t=Timeline();a=Event(60,1,1,0);b=Event(30,0,1,0);c=Event(60,0,1,0)
        for e in (a,b,c):t.schedule(e)
        self.assertEqual(list(t.advance(59)),[b]);self.assertEqual(list(t.advance(60)),[c,a])
        with self.assertRaises(ValueError):t.schedule(c)
        with self.assertRaises(ValueError):list(t.advance(59))
    def test_graph(self):
        f=frozenset
        tasks=[Task('weather',f(),f({'climate'})),Task('intent',f({'climate'}),f({'orders'}),f({'weather'})),Task('history',f(),f({'history'})),Task('commit',f({'orders'}),f({'cash'}),f({'intent'}))]
        self.assertEqual(list(waves(tasks)),[['history','weather'],['intent'],['commit']])
        conflict=[Task('a',f(),f({'cash'})),Task('b',f({'cash'}),f())]
        self.assertEqual(list(waves(conflict)),[['a'],['b']])
        with self.assertRaises(ValueError):list(waves([Task('a',f(),f(),f({'b'})),Task('b',f(),f(),f({'a'}))]))
if __name__=='__main__':unittest.main()
