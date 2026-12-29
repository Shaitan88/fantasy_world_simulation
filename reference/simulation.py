"""Single-writer reference for the owning coordinator. Do not mutate transferred
owners or objects returned by read accessors; Rust enforces this via borrowing.
"""
from dataclasses import dataclass, replace
from itertools import count
from entities import Kind,MAX
from simtime import Instant,Span
import components as w
import agenda as a
import ledger as l
import materials as m
import contracts as c
import exchange
import property as p

_instances=count(1)
class SimulationError(ValueError):pass
def uint(n):return type(n) is int and 1<=n<=MAX
def typed(k):return k in (a.EventKind.CONTRACT_DEADLINE,a.EventKind.CONTRACT_INSPECT)

@dataclass(frozen=True)
class DueProgress:
    processed:int
    no_due_work:bool
@dataclass(frozen=True)
class Basis:
    instance:int
    revision:int
@dataclass(frozen=True)
class Revisions:
    world:int
    agenda:int
    money:int
    goods:int
    contracts:int
@dataclass(frozen=True)
class Idle:at:Instant
@dataclass(frozen=True)
class EventMode:
    ticket:a.Ticket
    disposition:a.Disposition=a.Disposition.STOP
@dataclass(frozen=True)
class EventCause:
    event:a.Event
    disposition:a.Disposition
@dataclass(frozen=True)
class DeadlineWatch:
    obligation:int
    due:Instant
@dataclass(frozen=True)
class InspectWatch:obligation:int
@dataclass(frozen=True)
class Deadline:
    key:a.EventKey
    obligation:int
    phase:int=0
@dataclass(frozen=True)
class Inspect:
    key:a.EventKey
    obligation:int
    at:Instant
    phase:int=0
@dataclass(frozen=True)
class ComponentBatch:
    snapshot:w.Snapshot
    mutations:tuple
    def __post_init__(self):object.__setattr__(self,'mutations',tuple(self.mutations))
@dataclass(frozen=True)
class Direct:
    money:l.Authorized|None=None
    goods:m.Transaction|None=None
@dataclass(frozen=True)
class Plan:
    id:l.TxId
    actor:int
    memo:str
    structural:tuple=()
    components:tuple=()
    queue:tuple=()
    economy:Direct|c.Command|None=None
    def __post_init__(self):
        for field in ('structural','components','queue'):object.__setattr__(self,field,tuple(getattr(self,field)))
@dataclass(frozen=True)
class Receipt:
    revision:int
    at:Instant
    id:l.TxId
    cause:EventCause|None
    before:Revisions
    after:Revisions
    created:tuple
    watch:object|None
    automatic_action:bool
@dataclass(frozen=True)
class Entry:
    receipt:Receipt
    actor:int
    memo:str
    structural:tuple
    mutations:tuple
    queue:tuple
    added_watches:tuple
    removed_watches:tuple
    economy:object|None
@dataclass(frozen=True)
class Prepared:
    _basis:Basis
    _world:w.PreparedWorld
    _agenda:a.PreparedAgenda
    _money:l.Prepared|None
    _goods:m.Prepared|None
    _contract:c.Prepared|None
    _entry:Entry

def watch_kind(watch):
    return a.EventKind.CONTRACT_DEADLINE if type(watch) is DeadlineWatch else a.EventKind.CONTRACT_INSPECT

class Simulation:
    def __init__(self,world,agenda,money,goods,contracts):
        if world.key!=money.world or world.key!=goods.world or world.key!=contracts.world:raise SimulationError('world mismatch')
        if world.now!=agenda.now or any(x.at>world.now for x in (money,goods,contracts)):raise SimulationError('clock mismatch')
        if any(typed(e.spec.kind) for e in agenda.pending()):raise SimulationError('watch mismatch')
        self._world=world;self._agenda=agenda;self._money=money;self._goods=goods;self._contracts=contracts
        self._instance=next(_instances);self._revision=0;self._watches={};self._used=set();self._journal=[]
        self._baseline=self.revisions();self._baseline_at=self.now
        self._protected_places={d.place for definitions in (goods.container_definitions(),goods.source_definitions()) for d in definitions}
        self.audit()
    @property
    def world(self):return self._world
    @property
    def agenda(self):return self._agenda
    @property
    def money(self):return self._money
    @property
    def goods(self):return self._goods
    @property
    def contracts(self):return self._contracts
    @property
    def now(self):return self._world.now
    def basis(self):return Basis(self._instance,self._revision)
    def revisions(self):return Revisions(self.world.revision,self.agenda.revision,self.money.revision,self.goods.revision,self.contracts.revision)
    def journal(self):return tuple(self._journal)
    def watch(self,key):return self._watches.get(key)
    def snapshot(self):
        return (self.basis(),self.revisions(),self.now,self.world.canonical(),self.agenda.pending(),
                tuple(sorted(self._watches.items())),self.money.snapshot(),self.goods.snapshot(),self.contracts.snapshot(),self.journal(),
                self.money.journal(),self.goods.journal(),self.contracts.journal())
    def _check(self,b):
        if type(b) is not Basis or b.instance!=self._instance:raise SimulationError('foreign basis')
        if b.revision!=self._revision:raise SimulationError('stale basis')
    def _known(self,id):
        try:self.world.record(id)
        except ValueError as exc:raise SimulationError('unknown entity reference') from exc
    def _active(self,id):
        try:self.world.handle(id)
        except ValueError as exc:raise SimulationError('inactive entity reference') from exc
    def _intent(self,id,actor,approvers,plan):
        if id!=plan.id or actor!=plan.actor:raise SimulationError('intent mismatch')
        for person in approvers:self._active(person)
    def _due_for(self,id,economy):
        if type(economy) is c.Command:
            act=economy.action
            if type(act) is c.Open:
                for pr in act.promises:
                    if pr.id==id:return pr.due
            elif type(act) is c.OpenLoan and act.promise.id==id:return act.promise.due
            elif type(act) is c.Reschedule and act.obligation==id:return act.due
        row=self.contracts.obligation(id)
        return row.due if row else None
    def _auto_action(self,watch,at):
        row=self.contracts.obligation(watch.obligation)
        if row is None:raise SimulationError('watch mismatch')
        if type(watch) is DeadlineWatch:
            if row.remaining>0 and row.due==watch.due and at>row.due and not row.late_recorded:return c.ObserveDeadline(watch.obligation)
        elif row.security is not None:
            n=c.security_amount(self.money,self.goods,row,row.security.key)
            if n!=row.security.observed or (row.remaining>0 and at>row.due and not row.late_recorded):return c.Inspect(watch.obligation)
        return None
    def prepare(self,basis,mode,plan):
        self._check(basis)
        if type(plan) is not Plan or type(plan.id) is not l.TxId or not uint(plan.id.source) or not uint(plan.id.serial) or type(plan.memo) is not str or not plan.memo.strip() or len(plan.memo.encode())>256:raise SimulationError('invalid plan')
        if plan.id in self._used or any(x.has_transaction(plan.id) for x in (self.money,self.goods,self.contracts)):raise SimulationError('duplicate transaction')
        self._active(plan.actor)
        if type(mode) is Idle:at=mode.at;cause=watch=None
        elif type(mode) is EventMode:
            event=mode.ticket.event;at=event.spec.at;cause=EventCause(event,mode.disposition);watch=self.watch(event.spec.key)
            if typed(event.spec.kind)!=(watch is not None) or (watch is not None and watch_kind(watch)!=event.spec.kind):raise SimulationError('watch mismatch')
        else:raise SimulationError('invalid mode')
        if type(at) is not Instant or at<self.now or any(x.at>at for x in (self.money,self.goods,self.contracts)):raise SimulationError('clock mismatch')
        if self._revision==MAX:raise SimulationError('overflow')
        economy=plan.economy;automatic=False
        if watch is not None:
            if economy is not None:raise SimulationError('watch mismatch')
            action=self._auto_action(watch,at)
            if action is not None:
                economy=c.Command(plan.id,plan.actor,plan.memo,(),action);automatic=True
        retiring={s.entity for s in plan.structural if type(s) is w.Retire}
        if retiring & self._protected_places:raise SimulationError('protected economic place')
        queue=[];added=[];removed=[]
        if watch is not None:removed.append(cause.event.spec.key)
        for q in plan.queue:
            if type(q) is a.Schedule:
                if typed(q.spec.kind):raise SimulationError('watch mismatch')
                if q.spec.subject is not None:
                    self._active(q.spec.subject)
                    if q.spec.subject in retiring:raise SimulationError('retiring subject')
                queue.append(q)
            elif type(q) in (a.Cancel,a.Reschedule):
                if q.key in self._watches:
                    if type(q) is a.Reschedule:raise SimulationError('watch mismatch')
                    removed.append(q.key)
                queue.append(q)
            elif type(q) in (Deadline,Inspect):
                due=self._due_for(q.obligation,economy)
                if due is None:raise SimulationError('watch mismatch')
                if type(q) is Deadline:
                    when=due.add(Span(1));watch_new=DeadlineWatch(q.obligation,due)
                else:when=q.at;watch_new=InspectWatch(q.obligation)
                queue.append(a.Schedule(a.EventSpec(q.key,when,q.phase,watch_kind(watch_new))))
                added.append((q.key,watch_new))
            else:raise SimulationError('invalid queue intent')
        agenda=self.agenda._prepare_idle(at,queue) if type(mode) is Idle else self.agenda._prepare_finish(mode.ticket,mode.disposition,queue)
        world=self.world._prepare_event(at,tuple((b.snapshot,b.mutations) for b in plan.components),plan.structural)
        mp=gp=cp=None
        if type(economy) is Direct:
            if economy.money is None and economy.goods is None:raise SimulationError('invalid economy')
            if economy.money is not None:
                tx=economy.money;self._intent(tx.tx.id,tx.tx.actor,tx.approvers,plan)
                mp=self.money.prepare(self.money.basis(),at,[tx])
            if economy.goods is not None:
                tx=economy.goods;self._intent(tx.id,tx.actor,tx.approvers,plan)
                for op in tx.operations:
                    if type(op) is m.Property and type(op.action) is p.Register:self._active(op.action.entity)
                    elif type(op) is m.Individualize and op.maker is not None:self._known(op.maker)
                gp=self.goods.prepare(self.goods.basis(),at,[tx])
            if mp is not None and gp is not None:
                mp=replace(mp,batch=replace(mp.batch,joint=True));gp=replace(gp,batch=replace(gp.batch,joint=True))
        elif type(economy) is c.Command:
            self._intent(economy.id,economy.actor,economy.approvers,plan)
            cp=c.prepare(self.contracts,self.money,self.goods,self.contracts.basis(),self.money.basis(),self.goods.basis(),at,economy)
        elif economy is not None:raise SimulationError('invalid economy')
        before=self.revisions()
        receipt=Receipt(self._revision+1,at,plan.id,cause,before,before,world.created,watch,automatic)
        entry=Entry(receipt,plan.actor,plan.memo,plan.structural,tuple(m for b in plan.components for m in b.mutations),tuple(queue),tuple(added),tuple(removed),economy)
        return Prepared(basis,world,agenda,mp,gp,cp,entry)
    def commit(self,q):
        if type(q) is not Prepared:raise SimulationError('invalid prepared')
        self._check(q._basis)
        self.world._validate_event(q._world);self.agenda._validate_prepared(q._agenda)
        if q._money is not None:self.money._validate_prepared(q._money)
        if q._goods is not None:self.goods._validate_prepared(q._goods)
        if q._contract is not None:c.validate_prepared(self.contracts,self.money,self.goods,q._contract)
        # Expected-error checks are complete; trusted single writer only.
        self.world._apply_event(q._world);self.agenda._apply_prepared(q._agenda)
        if q._money is not None:self.money._apply_prepared(q._money)
        if q._goods is not None:self.goods._apply_prepared(q._goods)
        if q._contract is not None:c.apply_prepared(self.contracts,self.money,self.goods,q._contract)
        for key in q._entry.removed_watches:del self._watches[key]
        for key,watch in q._entry.added_watches:self._watches[key]=watch
        r=replace(q._entry.receipt,after=self.revisions());self._revision=r.revision;self._used.add(r.id)
        self._journal.append(replace(q._entry,receipt=r));return r
    def execute(self,basis,mode,plan):return self.commit(self.prepare(basis,mode,plan))
    def _audit_references(self):
        for acct in self.money.account_definitions():self._known(acct.owner);self._known(acct.controller)
        for currency in self.money.currency_definitions():self._known(currency.issuer)
        from itertools import chain
        for defn in chain(self.goods.container_definitions(),self.goods.source_definitions()):
            self._known(defn.controller);self._active(defn.place)
            if self.world.record(defn.place).kind not in (Kind.PROVINCE,Kind.SETTLEMENT):raise SimulationError('invalid economic place')
        for row in self.goods.assets():
            if row.id.kind==1:self._known(row.id.id)
            for person in (row.title.owner,row.title.holder,row.title.user,row.title.lien,row.item.maker if row.item else None):
                if person is not None:self._known(person)
        for ag in self.contracts.agreements():self._known(ag.a);self._known(ag.b)
        for event in self.agenda.pending():
            if event.spec.subject is not None:self._known(event.spec.subject)
    def run_due(self,until,budget,handler):
        """Bounded dispatcher; no implicit idle jump. Handler must not mutate owners."""
        if type(budget) is not int or budget<0:raise SimulationError('invalid budget')
        processed=0
        while True:
            ticket=self.agenda.peek_due(until)
            if ticket is None:return DueProgress(processed,True)
            if processed==budget:return DueProgress(processed,False)
            disposition,plan=handler(self,ticket.event)
            self.execute(self.basis(),EventMode(ticket,disposition),plan)
            processed+=1
    def _audit_watch(self,event,watch):
        spec=event.spec
        if event.occurrence!=0 or spec.kind!=watch_kind(watch) or spec.repeat is not None or spec.subject is not None or self.contracts.obligation(watch.obligation) is None:raise SimulationError('watch invariant')
        if type(watch) is DeadlineWatch and spec.at!=watch.due.add(Span(1)):raise SimulationError('watch invariant')
    def _audit_bootstrap(self):
        ids=set()
        def add(tx,approvers):
            ids.add(tx.id);self._known(tx.actor)
            for person in approvers:self._known(person)
        for b in self.money.journal():
            if b.revision>self._baseline.money:break
            for e in b.entries:add(e.authorization.tx,e.authorization.approvers)
        for b in self.goods.journal():
            if b.revision>self._baseline.goods:break
            for t in b.transactions:add(t,t.approvers)
        for e in self.contracts.journal():
            if e.revision>self._baseline.contracts:break
            add(e.command,e.command.approvers)
        return ids
    def audit(self):
        self.world.validate();self.agenda.validate();self.money.audit();self.goods.audit();self.contracts.audit()
        exchange.audit_links(self.money,self.goods);c.audit_links(self.contracts,self.money,self.goods);self._audit_references()
        if self.now!=self.agenda.now or any(x.at>self.now for x in (self.money,self.goods,self.contracts)):raise SimulationError('clock mismatch')
        bootstrap=self._audit_bootstrap();last_order=None;created=set()
        before=self._baseline;at=self._baseline_at;used=set();occurrences=set();watches={}
        mb=iter(b for b in self.money.journal() if b.revision>self._baseline.money);gb=iter(b for b in self.goods.journal() if b.revision>self._baseline.goods);cb=iter(b for b in self.contracts.journal() if b.revision>self._baseline.contracts)
        for i,e in enumerate(self._journal,1):
            r=e.receipt
            if r.revision!=i or r.before!=before or r.at<at or r.id in used or r.id in bootstrap:raise SimulationError('journal invariant')
            used.add(r.id)
            self._known(e.actor)
            if r.cause is not None:
                event=r.cause.event;k=(event.spec.key,event.occurrence)
                if typed(event.spec.kind)!=(r.watch is not None) or event.spec.at!=r.at or k in occurrences or watches.get(event.spec.key)!=r.watch:raise SimulationError('event invariant')
                if last_order is not None and event.order<=last_order:raise SimulationError('event order invariant')
                last_order=event.order
                if r.watch is not None:
                    self._audit_watch(event,r.watch)
                    if event.spec.key not in e.removed_watches:raise SimulationError('watch invariant')
                occurrences.add(k)
            elif r.watch is not None or r.automatic_action:raise SimulationError('watch invariant')
            if r.automatic_action:
                expected=c.ObserveDeadline(r.watch.obligation) if type(r.watch) is DeadlineWatch else c.Inspect(r.watch.obligation) if type(r.watch) is InspectWatch else None
                if expected is None or type(e.economy) is not c.Command or e.economy.action!=expected:raise SimulationError('automatic invariant')
            elif r.watch is not None and e.economy is not None:raise SimulationError('watch invariant')
            spawns={op.key:op for op in e.structural if type(op) is w.Spawn}
            for key,id in r.created:
                op=spawns.pop(key,None);record=self.world.record(id)
                if op is None or id in created or record.kind!=op.kind or record.name!=op.name or record.created!=r.at:raise SimulationError('creation invariant')
                created.add(id)
            if spawns:raise SimulationError('creation invariant')
            for op in e.structural:
                if type(op) is w.Retire:
                    end=self.world.record(op.entity).retirement
                    if end is None or end.at!=r.at or end.reason!=op.reason:raise SimulationError('retirement invariant')
            for k in e.removed_watches:
                if k not in watches:raise SimulationError('watch invariant')
                del watches[k]
            for k,v in e.added_watches:
                if k in watches:raise SimulationError('watch invariant')
                spec=next((q.spec for q in e.queue if type(q) is a.Schedule and q.key==k),None)
                if spec is None:raise SimulationError('watch invariant')
                self._audit_watch(a.Event(spec),v)
                watches[k]=v
            md=gd=cd=0
            if type(e.economy) is Direct:
                x=e.economy
                if x.money is not None:
                    j=next(mb,None)
                    if x.money.tx.id!=r.id or x.money.tx.actor!=e.actor or j is None or j.at!=r.at or j.revision!=r.after.money or tuple(v.authorization for v in j.entries)!=(x.money,) or j.contract or j.joint!=(x.goods is not None):raise SimulationError('money journal invariant')
                    md=1
                if x.goods is not None:
                    j=next(gb,None)
                    if x.goods.id!=r.id or x.goods.actor!=e.actor or j is None or j.at!=r.at or j.revision!=r.after.goods or j.transactions!=(x.goods,) or j.contract or j.joint!=(x.money is not None):raise SimulationError('goods journal invariant')
                    gd=1
            elif type(e.economy) is c.Command:
                j=next(cb,None)
                if e.economy.id!=r.id or e.economy.actor!=e.actor or j is None or j.money_basis_revision!=before.money or j.goods_basis_revision!=before.goods or j.at!=r.at or j.revision!=r.after.contracts or j.command!=e.economy:raise SimulationError('contract journal invariant')
                cd=1
                if j.evidence is not None:
                    if j.evidence.domain=='money':
                        z=next(mb,None)
                        if z is None or z.revision!=j.evidence.revision or z.revision!=r.after.money or not z.contract:raise SimulationError('payment evidence')
                        md=1
                    else:
                        z=next(gb,None)
                        if z is None or z.revision!=j.evidence.revision or z.revision!=r.after.goods or not z.contract:raise SimulationError('delivery evidence')
                        gd=1
            if (r.after.money-before.money,r.after.goods-before.goods,r.after.contracts-before.contracts)!=(md,gd,cd) or r.after.world-before.world not in (0,1) or r.after.agenda-before.agenda not in (0,1):raise SimulationError('revision invariant')
            before=r.after;at=r.at
        if any(next(it,None) is not None for it in (mb,gb,cb)) or before!=self.revisions() or at!=self.now or used!=self._used or watches!=self._watches or self._revision!=len(self._journal):raise SimulationError('journal invariant')
        actual={}
        for e in self.agenda.pending():
            watch=self._watches.get(e.spec.key)
            if typed(e.spec.kind)!=(watch is not None) or (watch is not None and (watch_kind(watch)!=e.spec.kind or e.spec.repeat is not None)):raise SimulationError('watch invariant')
            if watch is not None:self._audit_watch(e,watch);actual[e.spec.key]=watch
        if actual!=self._watches:raise SimulationError('watch invariant')
