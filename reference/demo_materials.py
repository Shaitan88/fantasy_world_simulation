"""Small physical chain demo; no money or market behavior."""
from materials import (Store, Resource, Unit, Container, Source, Recipe, Quantity, Transaction,
                       Extract, Move, Consume, Produce, Draw, Loss, MaterialError)
from ledger import TxId
from simtime import Instant


def example():
    s=Store(1)
    # Integer quanta. Illustrative abstract recipe, not actual metallurgical instructions.
    for r in [Resource(1,'ore',Unit.MASS,'kg',1000,250),Resource(2,'metal',Unit.MASS,'kg',1000,130),
              Resource(3,'slag',Unit.MASS,'kg',1000,500),Resource(4,'wood',Unit.MASS,'kg',1000,1800),
              Resource(5,'tool',Unit.COUNT,'piece',1500,1000)]:
        s.register_resource(r)
    for c in [Container(1,10,1,100000,100000),Container(2,10,2,100000,100000),
              Container(3,10,3,2000,2000),Container(4,20,3,100000,100000)]:
        s.register_container(c)
    s.register_source(Source(1,1,10,1,100,8000))
    s.register_source(Source(2,4,10,1,20,9000))
    s.register_recipe(Recipe(1,'refine',(Quantity(1,5),),(Quantity(2,3),Quantity(3,1)),1000,8500))
    s.register_recipe(Recipe(2,'assemble',(Quantity(2,1),Quantity(4,1)),(Quantity(5,1),),500,9000))
    def tx(i,ops,people):
        return Transaction(TxId(1,i),1,f'demo action {i}',tuple(ops),frozenset(people))
    def execute(i,txs):
        s.execute(s.basis(),Instant(i),txs)
    execute(1,[tx(1,[Extract(1,1,1,20),Extract(2,1,2,5)],{1})])
    execute(2,[tx(2,[Move(1,2,3,10),Move(2,2,4,2)],{1,2})])
    execute(3,[tx(3,[Produce(1,2,2,(Draw(3,10),),(5,6))],{2})])
    execute(4,[tx(4,[Produce(2,2,2,(Draw(5,2),Draw(4,2)),(7,))],{2})])
    before=s.snapshot(),s.journal()
    for op,expected in [(Move(7,3,8,2),'capacity'),(Move(7,4,8,1),'wrong location'),(Extract(1,1,8,81),'insufficient reserve')]:
        try:execute(5,[tx(5,[op],{1,2,3})])
        except MaterialError as e:
            assert str(e)==expected
            print('Rejected:',str(e))
        else:raise RuntimeError('invalid operation accepted')
        assert before==(s.snapshot(),s.journal())
    execute(6,[tx(6,[Move(7,3,8,1)],{2,3})])
    execute(7,[tx(7,[Consume(6,1,Loss.DESTROYED)],{2})])
    s.audit()
    view=s.snapshot()
    original_mass=120000
    reserve_mass=sum(n*dict(view.resources)[src.resource].mass_g for _,(src,n) in view.sources)
    stock_mass=sum(l.units*dict(view.resources)[l.resource].mass_g for _,l in view.lots)
    assert reserve_mass+stock_mass+s.lost_mass==original_mass
    print('Remaining reserves:',{i:n for i,(_,n) in view.sources})
    print('Active lots:',[(i,l.resource,l.container,l.units,l.quality,l.parent) for i,l in view.lots])
    print('Loads:',{i:(c.mass_g,c.volume_ml) for i,(_,c) in view.containers})
    print('Mass grams:',{'initial':original_mass,'reserves':reserve_mass,'stock':stock_mass,'explicit_losses':s.lost_mass})
    print('Committed batches:',len(s.journal()),'audit: OK')


if __name__=='__main__':example()
