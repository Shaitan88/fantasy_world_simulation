"""Small adversarial demonstration for the audit stage, not a native test suite."""
from dataclasses import replace
from entities import Kind,ANCHOR,at
from simtime import Instant
import agenda as a, components as w, ledger as l, materials as m, contracts as c, simulation as s

def create(with_bad_actor=False):
    world=w.ComponentWorld(1);province=world.spawn(Kind.PROVINCE,'March',ANCHOR)
    town=world.spawn(Kind.SETTLEMENT,'Town',at(province))
    steward=world.spawn(Kind.CHARACTER,'Steward',at(town))
    debtor=world.spawn(Kind.CHARACTER,'Debtor',at(town))
    creditor=world.spawn(Kind.CHARACTER,'Creditor',at(town))
    money=l.Ledger(1);goods=m.Store(1);book=c.Book(1);agenda=a.Agenda()
    money.register_currency(l.Currency(1,'silver',0,creditor))
    for n,owner in ((1,debtor),(2,creditor)):money.open_account(l.Account(n,1,owner,owner))
    money.execute(money.basis(),Instant(0),[l.Authorized(l.Transaction(l.TxId(2,1),l.Reason.ISSUE,'opening',99 if with_bad_actor else steward,(l.Issue(1,10),l.Issue(2,100))),{creditor})])
    agenda.edit([a.Schedule(a.EventSpec(a.EventKey(10,i),Instant(i),0,a.EventKind.ECONOMIC_CYCLE,steward)) for i in range(1,4)])
    return s.Simulation(world,agenda,money,goods,book),steward,debtor,creditor

def main():
    sim,actor,debtor,creditor=create()
    other,_,_,_=create()
    def reject(label,fn):
        before=sim.snapshot()
        try:fn()
        except ValueError as exc:print('Rejected',label,':',exc)
        else:raise RuntimeError('invalid action accepted: '+label)
        assert before==sim.snapshot()
    def plan(n,**kw):return s.Plan(l.TxId(1,n),actor,'audit scenario',**kw)
    def mode():return s.EventMode(sim.agenda.peek_due(Instant(10)))
    reject('reused bootstrap transaction ID',lambda:sim.execute(sim.basis(),mode(),replace(plan(1),id=l.TxId(2,1))))
    reject('foreign global basis',lambda:sim.execute(other.basis(),mode(),plan(1)))
    reject('bootstrap history with nonexistent actor',lambda:create(True))
    # A bounded dispatcher cannot skip due work when budget is spent.
    def handler(engine,event):return a.Disposition.STOP,plan(event.spec.key.serial,structural=(w.Retire(debtor,'death'),) if event.spec.key.serial==1 else ())
    result=sim.run_due(Instant(10),1,handler)
    assert (result.processed,result.no_due_work,sim.now.seconds)==(1,False,1)
    assert sim.world.record(debtor).retirement is not None
    payment=l.Authorized(l.Transaction(l.TxId(1,2),l.Reason.TRADE,'unauthorized debit after death',actor,(l.Transfer(1,2,1),)),{debtor})
    reject('retired approver',lambda:sim.execute(sim.basis(),mode(),plan(2,economy=s.Direct(money=payment))))
    # Observer may stop due work with an error; no implicit skip or idle jump.
    def failing(engine,event):raise s.SimulationError('handler rejected event')
    reject('dispatcher handler failure',lambda:sim.run_due(Instant(10),20,failing))
    result=sim.run_due(Instant(10),20,handler)
    assert (result.processed,result.no_due_work,sim.now.seconds)==(2,True,3)
    assert sim.money.balance(1)==10 # deceased wealth remains; succession not invented
    sim.audit()
    print('Bounded dispatch: 3 committed, current time 3 not target 10; deceased cash 10; audit OK')
    # Deliberately tamper with a separate throwaway reference state to show new audit rejects broken metadata.
    invalid,act,_,_=create()
    r=invalid.execute(invalid.basis(),s.EventMode(invalid.agenda.peek_due(Instant(10))),s.Plan(l.TxId(1,1),act,'spawn',structural=(w.Spawn(1,Kind.CHARACTER,'Courier',at(2)),)))
    entry=invalid._journal[-1];invalid._journal[-1]=replace(entry,receipt=replace(r,created=((1,act),)))
    try:invalid.audit()
    except ValueError as exc:print('Rejected corrupted creation receipt:',exc)
    else:raise RuntimeError('corruption undetected')
if __name__=='__main__':main()
