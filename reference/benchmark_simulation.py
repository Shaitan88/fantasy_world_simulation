"""Deterministic synthetic workload; not a fantasy world or native performance claim."""
import argparse, hashlib, json, time, tracemalloc
from entities import Kind,ANCHOR,at
from simtime import Instant
import agenda as a, components as w, ledger as l, materials as m, contracts as c, simulation as s

def run(cycles,trace_memory=False,checkpoint_hook=None):
    if trace_memory:tracemalloc.start()
    start=time.perf_counter()
    world=w.ComponentWorld(1);province=world.spawn(Kind.PROVINCE,'March',ANCHOR)
    town=world.spawn(Kind.SETTLEMENT,'Town',at(province))
    steward=world.spawn(Kind.CHARACTER,'Steward',at(town))
    debtor=world.spawn(Kind.CHARACTER,'Debtor',at(town))
    creditor=world.spawn(Kind.CHARACTER,'Creditor',at(town))
    money=l.Ledger(1);goods=m.Store(1);book=c.Book(1);agenda=a.Agenda()
    money.register_currency(l.Currency(1,'silver',0,creditor))
    for n,owner in ((1,debtor),(2,creditor)):money.open_account(l.Account(n,1,owner,owner))
    money.execute(money.basis(),Instant(0),[l.Authorized(l.Transaction(l.TxId(2,1),l.Reason.ISSUE,'opening',steward,(l.Issue(1,cycles*3+100),l.Issue(2,100))),{creditor})])
    goods.register_resource(m.Resource(1,'grain',m.Unit.MASS,'kg',1000,1000))
    goods.register_source(m.Source(1,1,town,debtor,cycles,9000))
    for n,owner in ((1,debtor),(2,creditor)):goods.register_container(m.Container(n,town,owner,cycles*1000,cycles*1000))
    goods.execute(goods.basis(),Instant(0),[m.Transaction(l.TxId(2,2),steward,'opening',(m.Extract(1,1,1,cycles),),{debtor})])
    def key(i,offset):return a.EventKey(10,8*i+offset)
    agenda.edit([a.Schedule(a.EventSpec(key(i,offset),Instant(10*i+offset),0,a.EventKind.ECONOMIC_CYCLE,steward))
                 for i in range(cycles) for offset in (1,2,3,7,8)])
    sim=s.Simulation(world,agenda,money,goods,book)
    setup=time.perf_counter()-start;start=time.perf_counter()
    digest=hashlib.sha256();last=None;auto=noop=0;processed=0
    while (ticket:=sim.agenda.peek_due(Instant(10*cycles))) is not None:
        e=ticket.event;sec=e.spec.at.seconds;i=sec//10;offset=sec%10;num=i+1
        tx=l.TxId(1,8*i+offset);queue=();econ=None;structural=()
        def command(action,approvers):return c.Command(tx,steward,'economic step',approvers,action)
        if offset==1:
            econ=command(c.OpenLoan(c.Agreement(num,debtor,creditor,'Loan'),c.Promise(num,debtor,creditor,c.MoneyTerms(1),11,Instant(10*i+3)),2,1,10),{debtor,creditor})
            queue=(s.Deadline(key(i,4),num),)
        elif offset==2:
            econ=command(c.Reschedule(num,Instant(10*i+5)),{debtor,creditor})
            queue=(s.Deadline(key(i,6),num),)
        elif offset==3:
            pay=l.Authorized(l.Transaction(tx,l.Reason.TRADE,'purchase',steward,(l.Transfer(1,2,1),)),{debtor})
            move=m.Transaction(tx,steward,'grain',(m.Move(1,2,num+1,1),),{debtor,creditor})
            econ=s.Direct(pay,move)
        elif offset==7:econ=command(c.Pay(num,1,2,11),{debtor})
        elif offset==8:
            structural=(w.Spawn(1,Kind.CHARACTER,'Courier',at(town)),)
            if last is not None:structural+=(w.Retire(last,'cycle ended'),)
        r=sim.execute(sim.basis(),s.EventMode(ticket),s.Plan(tx,steward,'cycle',structural=structural,queue=queue,economy=econ))
        if r.created:last=r.created[0][1]
        if r.watch is not None:
            auto+=int(r.automatic_action);noop+=int(not r.automatic_action)
        digest.update(repr(r).encode());processed+=1
    elapsed=time.perf_counter()-start
    start=time.perf_counter();sim.audit();audit=time.perf_counter()-start
    assert processed==7*cycles and auto==noop==cycles
    assert money.balance(1)==cycles+100 and money.balance(2)==2*cycles+100
    assert money.supply(1)==3*cycles+200
    assert goods.load(2).mass_g==cycles*1000 and goods.load(1).mass_g==0
    assert all(book.obligation(i).remaining==0 and book.obligation(i).late_count==1 for i in range(1,cycles+1))
    result=dict(cycles=cycles,commits=processed,automatic=auto,stale_watch_noop=noop,setup_s=setup,commit_s=elapsed,audit_s=audit,commits_per_s=processed/elapsed,digest=digest.hexdigest(),cash=money.supply(1),grain_kg=cycles,retired=cycles-1)
    if checkpoint_hook is not None:checkpoint_hook(sim)
    if trace_memory:
        current,peak=tracemalloc.get_traced_memory();tracemalloc.stop()
        result.update(traced_current_bytes=current,traced_peak_bytes=peak)
    return result
if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--cycles',type=int,default=1000);parser.add_argument('--memory',action='store_true');args=parser.parse_args()
    if not 1<=args.cycles<=100000:parser.error('cycles must be 1..100000')
    print(json.dumps(run(args.cycles,args.memory),sort_keys=True))
