"""Integrated event/owner example, not a native acceptance or performance suite."""
from dataclasses import replace
from entities import Kind,ANCHOR,at
from simtime import Instant
import components as w
import agenda as a
import ledger as l
import materials as m
import contracts as c
from holds import Hold
import simulation as s

def example(checkpoint_hook=None):
    world=w.ComponentWorld(1);province=world.spawn(Kind.PROVINCE,'Ash March',ANCHOR)
    town=world.spawn(Kind.SETTLEMENT,'Blackhaven',at(province));other=world.spawn(Kind.SETTLEMENT,'Eastwatch',at(province))
    steward=world.spawn(Kind.CHARACTER,'Steward',at(town));debtor=world.spawn(Kind.CHARACTER,'Debtor',at(town))
    creditor=world.spawn(Kind.CHARACTER,'Creditor',at(town));guard=world.spawn(Kind.CHARACTER,'Guard',at(town))
    empty=world.spawn(Kind.SETTLEMENT,'Empty Quarry',at(province))
    money=l.Ledger(1);goods=m.Store(1);book=c.Book(1);agenda=a.Agenda()
    money.register_currency(l.Currency(1,'silver',0,creditor))
    for n,owner in ((1,debtor),(2,creditor)):money.open_account(l.Account(n,1,owner,owner))
    money.execute(money.basis(),Instant(0),[l.Authorized(l.Transaction(l.TxId(2,1),l.Reason.ISSUE,'initial issue',steward,(l.Issue(1,10),l.Issue(2,100))),{creditor})])
    goods.register_resource(m.Resource(1,'grain',m.Unit.MASS,'kg',1000,1500))
    goods.register_source(m.Source(1,1,town,debtor,20,9000))
    goods.register_container(m.Container(1,town,debtor,100000,100000))
    goods.register_container(m.Container(2,town,creditor,100000,100000))
    goods.register_container(m.Container(3,empty,creditor,1000,1000))
    goods.execute(goods.basis(),Instant(0),[m.Transaction(l.TxId(2,1),steward,'opening grain',(m.Extract(1,1,1,20),),{debtor})])
    key=lambda n:a.EventKey(10,n)
    def spec(n,when,phase=0):return a.EventSpec(key(n),Instant(when),phase,a.EventKind.ECONOMIC_CYCLE,steward)
    agenda.edit([a.Schedule(spec(n,when,phase)) for n,when,phase in ((1,1,0),(2,2,0),(3,3,0),(4,3,1),(5,4,0),(6,6,0),(7,8,0),(8,9,0))])
    sim=s.Simulation(world,agenda,money,goods,book)
    def plan(n,**kw):return s.Plan(l.TxId(1,n),steward,f'world action {n}',**kw)
    def contract(n,action,people):return c.Command(l.TxId(1,n),steward,f'contract {n}',people,action)
    def ticket():return sim.agenda.peek_due(Instant(100))
    def event(n,**kw):return sim.execute(sim.basis(),s.EventMode(ticket()),plan(n,**kw))
    def reject(label,fn):
        before=sim.snapshot()
        try:fn()
        except ValueError as e:print('Rejected',label+':',e)
        else:raise RuntimeError('invalid action accepted: '+label)
        assert before==sim.snapshot()
    reject('skip due event',lambda:sim.execute(sim.basis(),s.Idle(Instant(1)),plan(90)))
    loan=c.OpenLoan(c.Agreement(1,debtor,creditor,'Loan'),c.Promise(1,debtor,creditor,c.MoneyTerms(1),44,Instant(4)),2,1,40)
    ap=w.AccessPlan([w.ComponentId.VITALITY],[w.ComponentId.VITALITY])
    projection=sim.world.snapshot(ap,scope=w.Scope([debtor]))
    batch=s.ComponentBatch(projection,(w.Mutation(debtor,w.ComponentId.VITALITY,w.Vitality(90,100)),))
    structures=(w.Spawn(2,Kind.CHARACTER,'Courier',at(town)),w.Spawn(1,Kind.CHARACTER,'Scribe',at(town)),w.Relocate(debtor,at(other)))
    queue=(s.Deadline(key(11),1,0),)
    reject('unfunded loan leaves world and queue intact',lambda:event(1,structural=structures,components=(batch,),queue=queue,economy=contract(1,replace(loan,principal=101,promise=replace(loan.promise,amount=110)),{debtor,creditor})))
    reject('same-phase child',lambda:event(1,queue=(a.Schedule(spec(99,1,0)),)))
    reject('occupied anchor',lambda:event(1,structural=(w.Retire(province,'abandoned'),)))
    reject('economic place protected',lambda:event(1,structural=(w.Retire(empty,'abandoned'),)))
    r=event(1,structural=structures,components=(batch,),queue=queue,economy=contract(1,loan,{debtor,creditor}))
    print('Loan event',r,'debt',sim.contracts.obligation(1).remaining,'debtor cash',sim.money.balance(1))
    assert r.created==((1,9),(2,10)) and sim.world.presence(debtor)==at(other) and sim.now==Instant(1)
    good_contract=c.Open(c.Agreement(2,debtor,creditor,'Grain'),(c.Promise(2,debtor,creditor,c.GoodsTerms(1,8000),10,Instant(6)),))
    q=(s.Deadline(key(12),2,0),s.Inspect(key(13),2,Instant(5),1))
    prepared=sim.prepare(sim.basis(),s.EventMode(ticket()),plan(2,queue=q,economy=contract(2,good_contract,{debtor,creditor})))
    # Idle at opening instant is permitted while no event is due there.
    sim.execute(sim.basis(),s.Idle(Instant(1)),plan(91))
    reject('stale prepared all-owner event',lambda:sim.commit(prepared))
    reject('old component snapshot',lambda:event(2,components=(batch,),queue=q,economy=contract(2,good_contract,{debtor,creditor})))
    event(2,queue=q,economy=contract(2,good_contract,{debtor,creditor}))
    payment=l.Authorized(l.Transaction(l.TxId(1,3),l.Reason.TRADE,'purchase one kg',steward,(l.Transfer(1,2,5),)),{debtor})
    delivery=m.Transaction(l.TxId(1,3),steward,'grain purchase and reservation',(m.Move(1,2,2,1),Hold(1,1,8)),{debtor,creditor})
    event(3,economy=s.Direct(payment,delivery))
    event(4,economy=contract(4,c.Attach(2,c.GoodsHold(1)),{debtor,creditor}))
    loss=m.Transaction(l.TxId(1,5),steward,'fire broke reservation',(m.ForcedLoss(1,3,m.Loss.DESTROYED,(m.BrokenHold(1,3),)),),{debtor})
    reject('retire and mutate same entity',lambda:event(5,structural=(w.Retire(guard,'fire'),),components=(s.ComponentBatch(sim.world.snapshot(ap,scope=w.Scope([guard])),(w.Mutation(guard,w.ComponentId.VITALITY,w.Vitality(0,100)),)),),economy=s.Direct(goods=loss)))
    event(5,structural=(w.Retire(guard,'fire'),),economy=s.Direct(goods=loss))
    assert sim.contracts.obligation(2).security.observed==8 # actual observation is scheduled
    if checkpoint_hook is not None:sim=checkpoint_hook(sim)
    # Automatic deadline and security inspection at the same instant, in different phases.
    r=event(11);assert r.automatic_action and sim.contracts.obligation(1).late_count==1
    r=event(13);assert r.automatic_action and sim.contracts.obligation(2).security.observed==5
    print('Automatic deadline and loss inspection: late',sim.contracts.obligation(1).late_count,'security',sim.contracts.obligation(2).security.observed,'debt kg',sim.contracts.obligation(2).remaining)
    event(6,economy=contract(6,c.Pay(1,1,2,20),{debtor}))
    event(12)
    assert sim.contracts.obligation(2).late_count==1
    event(7,economy=contract(7,c.Deliver(2,1,2,3,5,1),{debtor,creditor}))
    event(8,economy=contract(8,c.Deliver(2,1,2,4,5),{debtor,creditor}))
    assert sim.agenda.pending_count()==0 and sim.now==Instant(9)
    sim.execute(sim.basis(),s.Idle(Instant(20)),plan(20))
    assert sim.world.now==sim.agenda.now==Instant(20)
    assert sim.contracts.obligation(1).remaining==24 and sim.contracts.obligation(2).remaining==0
    assert (sim.money.balance(1),sim.money.balance(2),sim.money.supply(1))==(25,85,110)
    assert (sim.goods.lot(1).units,sum(sim.goods.lot(i).units for i in (2,3,4)),sim.goods.lost_mass)==(6,11,3000)
    assert sim.world.record(guard).retirement is not None
    sim.audit()
    print('Final: at',sim.now.seconds,'revisions',sim.revisions(),'events committed',len(sim.journal()),'cash debtor/creditor/supply',25,85,110)
    print('Grain seller/buyer/lost kg',6,11,3,'money debt',24,'goods debt',0,'audits OK')
    return sim
if __name__=='__main__':example()
