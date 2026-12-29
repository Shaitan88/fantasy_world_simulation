"""Obligations do not create cash or inventory. Trusted single-writer reference."""
from dataclasses import dataclass, replace
from enum import Enum
from itertools import count
import ledger as l
import materials as m
import property as p
from holds import Claim
from simtime import Instant
from entities import MAX

_instances=count(1)
class ContractError(ValueError):pass
def uint(n,low=1):return type(n) is int and low<=n<=MAX
def checked(n):
    if not uint(n,0):raise ContractError('overflow')
    return n
def text(s,n):return type(s) is str and bool(s.strip()) and len(s.encode())<=n

@dataclass(frozen=True)
class MoneyTerms:currency:int
@dataclass(frozen=True)
class GoodsTerms:
    resource:int
    min_quality:int=0
@dataclass(frozen=True)
class Agreement:
    id:int
    a:int
    b:int
    label:str
@dataclass(frozen=True)
class Promise:
    id:int
    debtor:int
    creditor:int
    terms:object
    amount:int
    due:Instant

@dataclass(frozen=True)
class MoneyHold:id:int
@dataclass(frozen=True)
class GoodsHold:id:int
@dataclass(frozen=True)
class Lien:asset:p.AssetId
@dataclass(frozen=True)
class Pledge:
    key:object
    observed:int
class Status(Enum):
    PENDING='pending';OVERDUE='overdue';UNCOLLECTIBLE='uncollectible';FULFILLED='fulfilled';CLOSED_WAIVED='closed_waived'
@dataclass(frozen=True)
class Obligation:
    agreement:int
    promise:Promise
    due:Instant
    created:Instant
    paid:int=0
    waived:int=0
    uncollectible:bool=False
    late_count:int=0
    late_recorded:bool=False
    security:Pledge|None=None
    security_losses:int=0
    @property
    def remaining(self):return self.promise.amount-self.paid-self.waived
    def status(self,at):
        if not self.remaining:return Status.FULFILLED if not self.waived else Status.CLOSED_WAIVED
        if self.uncollectible:return Status.UNCOLLECTIBLE
        return Status.OVERDUE if at>self.due else Status.PENDING

@dataclass(frozen=True)
class Open:
    agreement:Agreement
    promises:tuple
    def __post_init__(self):object.__setattr__(self,'promises',tuple(self.promises))
@dataclass(frozen=True)
class OpenLoan:
    agreement:Agreement
    promise:Promise
    source:int
    target:int
    principal:int
@dataclass(frozen=True)
class Pay:
    obligation:int
    source:int
    target:int
    amount:int
    hold:int|None=None
@dataclass(frozen=True)
class Deliver:
    obligation:int
    source:int
    to:int
    new_lot:int
    units:int
    hold:int|None=None
@dataclass(frozen=True)
class ObserveDeadline:obligation:int
@dataclass(frozen=True)
class Reschedule:
    obligation:int
    due:Instant
@dataclass(frozen=True)
class Waive:
    obligation:int
    amount:int
@dataclass(frozen=True)
class SetUncollectible:
    obligation:int
    value:bool
@dataclass(frozen=True)
class Attach:
    obligation:int
    key:object
@dataclass(frozen=True)
class Inspect:obligation:int
@dataclass(frozen=True)
class Detach:obligation:int
@dataclass(frozen=True)
class Command:
    id:l.TxId
    actor:int
    memo:str
    approvers:frozenset
    action:object
    def __post_init__(self):object.__setattr__(self,'approvers',frozenset(self.approvers))
@dataclass(frozen=True)
class Evidence:
    domain:str
    revision:int
@dataclass(frozen=True)
class Entry:
    revision:int
    at:Instant
    command:Command
    evidence:Evidence|None
    observed:int|None
    money_basis_revision:int
    goods_basis_revision:int
@dataclass(frozen=True)
class Basis:
    _instance:int
    revision:int
@dataclass(frozen=True)
class Delta:
    agreement:Agreement|None
    rows:tuple
    entry:Entry
@dataclass(frozen=True)
class Prepared:
    _basis:Basis
    _money_basis:l.Basis
    _goods_basis:m.Basis
    _delta:Delta
    _money:l.Prepared|None
    _goods:m.Prepared|None

def approve(c,e):
    if e not in c.approvers:raise ContractError('unauthorized')
def take(row,n):
    if not uint(n):raise ContractError('invalid amount')
    if n>row.remaining:raise ContractError('overpayment')
def valid_terms(t):
    return (type(t) is MoneyTerms and uint(t.currency)) or (type(t) is GoodsTerms and uint(t.resource) and type(t.min_quality) is int and 0<=t.min_quality<=10000)
def observe(row,n,used):
    if row.security is None or not uint(n,0) or not uint(used,0) or used>n:raise ContractError('security mismatch')
    return replace(row,security=replace(row.security,observed=n-used),
                   security_losses=checked(row.security_losses+(n<row.security.observed)))

class Book:
    def __init__(self,world):
        if not uint(world,0):raise ContractError('invalid world')
        self.world=world;self._instance=next(_instances);self._revision=0;self._at=Instant(0)
        self._agreements={};self._obligations={};self._securities={};self._due=set();self._used=set();self._journal=[]
    @property
    def revision(self):return self._revision
    @property
    def at(self):return self._at
    def basis(self):return Basis(self._instance,self.revision)
    def agreement(self,id):return self._agreements.get(id)
    def obligation(self,id):return self._obligations.get(id)
    def has_transaction(self,id):return id in self._used
    def agreements(self):return iter(self._agreements.values())
    def journal(self):return tuple(self._journal)
    def overdue(self,at):return tuple(i for d,i in sorted(self._due) if d<at)
    def pledged_to(self,key):return self._securities.get(key)
    def snapshot(self):return (self.basis(),self.at,tuple(sorted(self._agreements.items())),tuple(sorted(self._obligations.items())))
    def _check(self,b):
        if type(b) is not Basis or b._instance!=self._instance:raise ContractError('foreign basis')
        if b.revision!=self.revision:raise ContractError('stale basis')
    def _stage(self,e):
        if type(e.at) is not Instant or e.at<self.at:raise ContractError('past')
        if e.revision!=checked(self.revision+1):raise ContractError('invariant')
        c=e.command;act=c.action
        if type(c.id) is not l.TxId or not uint(c.id.source) or not uint(c.id.serial) or not text(c.memo,256) or not uint(c.actor) or any(not uint(a) for a in c.approvers):raise ContractError('invalid command')
        if c.id in self._used:raise ContractError('duplicate command')
        needs=Evidence('money',checked(e.money_basis_revision+1)) if type(act) in (Pay,OpenLoan) else Evidence('goods',checked(e.goods_basis_revision+1)) if type(act) is Deliver else None
        if needs!=e.evidence:raise ContractError('invariant')
        if type(act) in (Open,OpenLoan):
            ag=act.agreement
            if type(act) is OpenLoan:
                if type(act.promise) is not Promise or not uint(act.principal) or act.principal>act.promise.amount or type(act.promise.terms) is not MoneyTerms:raise ContractError('invalid loan')
                promises=(act.promise,)
            else:promises=act.promises
            if e.observed is not None or type(ag) is not Agreement or not all(uint(n) for n in (ag.id,ag.a,ag.b)) or ag.a==ag.b or not text(ag.label,128) or not promises:raise ContractError('invalid agreement')
            if ag.id in self._agreements:raise ContractError('duplicate agreement')
            approve(c,ag.a);approve(c,ag.b)
            seen=set();rows=[]
            for pr in promises:
                if type(pr) is not Promise or not all(uint(n) for n in (pr.id,pr.amount,pr.debtor,pr.creditor)) or type(pr.due) is not Instant or pr.due<e.at or not valid_terms(pr.terms):raise ContractError('invalid promise')
                if pr.id in seen or pr.id in self._obligations:raise ContractError('duplicate obligation')
                if (pr.debtor,pr.creditor) not in ((ag.a,ag.b),(ag.b,ag.a)):raise ContractError('party mismatch')
                seen.add(pr.id);rows.append(Obligation(ag.id,pr,pr.due,e.at))
            return Delta(ag,tuple(sorted(rows,key=lambda r:r.promise.id)),e)
        if type(act) not in (Pay,Deliver,ObserveDeadline,Reschedule,Waive,SetUncollectible,Attach,Inspect,Detach):raise ContractError('invalid action')
        row=self.obligation(act.obligation) if uint(act.obligation) else None
        if row is None:raise ContractError('unknown obligation')
        pr=row.promise
        if row.remaining==0 and type(act) not in (Detach,Inspect):raise ContractError('closed')
        late=row.remaining>0 and e.at>row.due and not row.late_recorded
        if late:row=replace(row,late_recorded=True,late_count=checked(row.late_count+1))
        expected=type(act) in (Attach,Inspect) or (type(act) in (Pay,Deliver) and row.security is not None)
        if (e.observed is not None)!=expected:raise ContractError('invariant')
        if type(act) in (Pay,Deliver):
            monetary=type(act) is Pay
            if type(pr.terms) is not (MoneyTerms if monetary else GoodsTerms):raise ContractError('wrong terms')
            n=act.amount if monetary else act.units
            approve(c,pr.debtor);take(row,n)
            if act.hold is not None:
                key=MoneyHold(act.hold) if monetary else GoodsHold(act.hold)
                if row.security is None or row.security.key!=key:raise ContractError('security mismatch')
            if e.observed is not None:row=observe(row,e.observed,n if act.hold is not None else 0)
            row=replace(row,paid=row.paid+n)
        elif type(act) is ObserveDeadline:
            if not late:raise ContractError('no change')
        elif type(act) is Reschedule:
            approve(c,pr.debtor);approve(c,pr.creditor)
            if type(act.due) is not Instant or act.due<e.at or act.due==row.due:raise ContractError('invalid deadline')
            row=replace(row,due=act.due,late_recorded=False)
        elif type(act) is Waive:
            approve(c,pr.creditor);take(row,act.amount);row=replace(row,waived=row.waived+act.amount)
        elif type(act) is SetUncollectible:
            approve(c,pr.creditor)
            if type(act.value) is not bool or act.value==row.uncollectible:raise ContractError('no change')
            row=replace(row,uncollectible=act.value)
        elif type(act) is Attach:
            approve(c,pr.debtor);approve(c,pr.creditor)
            if row.security is not None or act.key in self._securities:raise ContractError('security in use')
            if not uint(e.observed):raise ContractError('security mismatch')
            row=replace(row,security=Pledge(act.key,e.observed))
        elif type(act) is Inspect:
            if row.security is None:raise ContractError('security mismatch')
            if row.security.observed==e.observed and not late:raise ContractError('no change')
            row=observe(row,e.observed,0)
        elif type(act) is Detach:
            approve(c,pr.creditor)
            if row.security is None:raise ContractError('no change')
            row=replace(row,security=None)
        return Delta(None,(row,),e)
    def _apply(self,d):return self._apply_state(d,True)
    def _apply_state(self,d,record):
        if d.agreement is not None:self._agreements[d.agreement.id]=d.agreement
        for row in d.rows:
            id=row.promise.id;old=self._obligations.get(id)
            if old is not None:
                self._due.discard((old.due,id))
                if old.security is not None:del self._securities[old.security.key]
            if row.remaining:self._due.add((row.due,id))
            if row.security is not None:self._securities[row.security.key]=id
            self._obligations[id]=row
        self._used.add(d.entry.command.id);self._revision=d.entry.revision;self._at=d.entry.at
        if record:self._journal.append(d.entry)
        return self.revision
    def audit(self):
        r=Book(self.world)
        for e in self._journal:r._apply_state(r._stage(e),False)
        if (r._agreements,r._obligations,r._securities,r._due,r._used,r.revision,r.at)!=(self._agreements,self._obligations,self._securities,self._due,self._used,self.revision,self.at):raise ContractError('invariant')

def security_amount(money,goods,row,key):
    pr=row.promise
    if type(key) is MoneyHold and type(pr.terms) is MoneyTerms and uint(key.id):
        r=money.reservation(key.id);a=money.account_definition(r.target) if r else None
        return r.units if a and a.owner==pr.debtor and a.currency==pr.terms.currency else 0
    if type(key) is GoodsHold and type(pr.terms) is GoodsTerms and uint(key.id):
        r=goods.reservation(key.id);lot=goods.lot(r.target) if r else None;c=goods.container_definition(lot.container) if lot else None
        return r.units if c and c.controller==pr.debtor and lot.resource==pr.terms.resource and lot.quality>=pr.terms.min_quality else 0
    if type(key) is Lien and type(key.asset) is p.AssetId:
        a=goods.asset(key.asset)
        return int(a is not None and a.retired is None and a.title.owner==pr.debtor and a.title.lien==pr.creditor)
    return 0
def money_intent(c):
    act=c.action
    if type(act) is OpenLoan:legs=[l.Transfer(act.source,act.target,act.principal)]
    elif type(act) is Pay:
        legs=[]
        if act.hold is not None:legs.append(Claim(act.hold,act.amount))
        legs.append(l.Transfer(act.source,act.target,act.amount))
    else:return None
    return l.Authorized(l.Transaction(c.id,l.Reason.OTHER,c.memo,c.actor,legs),c.approvers)
def goods_intent(c):
    act=c.action
    if type(act) is not Deliver:return None
    ops=[]
    if act.hold is not None:ops.append(Claim(act.hold,act.units))
    ops.append(m.Move(act.source,act.to,act.new_lot,act.units))
    return m.Transaction(c.id,c.actor,c.memo,ops,c.approvers)

def prepare(book,money,goods,basis,money_basis,goods_basis,at,c):
    if book.world!=money.world or book.world!=goods.world:raise ContractError('world mismatch')
    book._check(basis);money._check_basis(money_basis);goods._check_basis(goods_basis)
    if type(at) is not Instant or at<book.at or at<money.at or at<goods.at:raise ContractError('past')
    if type(c) is not Command:raise ContractError('invalid command')
    if c.id in book._used:raise ContractError("duplicate command")
    act=c.action;observed=evidence=mp=gp=None
    if type(act) is Open:
        for pr in act.promises:
            if type(pr) is not Promise or not valid_terms(pr.terms):raise ContractError('wrong terms')
            if not (money.currency_exists(pr.terms.currency) if type(pr.terms) is MoneyTerms else goods.resource_exists(pr.terms.resource)):raise ContractError('wrong terms')
    elif type(act) is OpenLoan:
        pr=act.promise
        if book.agreement(act.agreement.id) is not None or book.obligation(pr.id) is not None:raise ContractError("duplicate agreement or obligation")
        a=money.account_definition(act.source);b=money.account_definition(act.target)
        if a is None or b is None or a.owner!=pr.creditor or b.owner!=pr.debtor:raise ContractError('party mismatch')
        if pr.terms!=MoneyTerms(a.currency) or a.currency!=b.currency:raise ContractError('wrong terms')
        mp=money.prepare(money_basis,at,[money_intent(c)]);mp=replace(mp,batch=replace(mp.batch,contract=True));evidence=Evidence('money',mp.batch.revision)
    else:
        if type(act) not in (Pay,Deliver,ObserveDeadline,Reschedule,Waive,SetUncollectible,Attach,Inspect,Detach):raise ContractError('invalid action')
        row=book.obligation(act.obligation)
        if row is None:raise ContractError('unknown obligation')
        pr=row.promise
        if type(act) is Pay:
            a=money.account_definition(act.source);b=money.account_definition(act.target)
            if a is None or b is None or a.owner!=pr.debtor or b.owner!=pr.creditor:raise ContractError('party mismatch')
            if pr.terms!=MoneyTerms(a.currency) or a.currency!=b.currency:raise ContractError('wrong terms')
            mp=money.prepare(money_basis,at,[money_intent(c)]);mp=replace(mp,batch=replace(mp.batch,contract=True));evidence=Evidence('money',mp.batch.revision)
            if row.security is not None:observed=security_amount(money,goods,row,row.security.key)
        elif type(act) is Deliver:
            lot=goods.lot(act.source)
            if lot is None:raise ContractError('wrong terms')
            a=goods.container_definition(lot.container);b=goods.container_definition(act.to)
            if a is None or b is None or a.controller!=pr.debtor or b.controller!=pr.creditor:raise ContractError('party mismatch')
            if type(pr.terms) is not GoodsTerms or lot.resource!=pr.terms.resource or lot.quality<pr.terms.min_quality:raise ContractError('wrong terms')
            gp=goods.prepare(goods_basis,at,[goods_intent(c)]);gp=replace(gp,batch=replace(gp.batch,contract=True));evidence=Evidence('goods',gp.batch.revision)
            if row.security is not None:observed=security_amount(money,goods,row,row.security.key)
        elif type(act) is Attach:observed=security_amount(money,goods,row,act.key)
        elif type(act) is Inspect:
            if row.security is None:raise ContractError('security mismatch')
            observed=security_amount(money,goods,row,row.security.key)
    entry=Entry(checked(book.revision+1),at,c,evidence,observed,money_basis.revision,goods_basis.revision)
    return Prepared(basis,money_basis,goods_basis,book._stage(entry),mp,gp)

def commit(book,money,goods,q):
    validate_prepared(book,money,goods,q)
    return apply_prepared(book,money,goods,q)

def validate_prepared(book,money,goods,q):
    if type(q) is not Prepared:raise ContractError('invalid prepared')
    if book.world!=money.world or book.world!=goods.world:raise ContractError('world mismatch')
    book._check(q._basis);money._check_basis(q._money_basis);goods._check_basis(q._goods_basis)
    if q._money is not None:money._validate_prepared(q._money)
    if q._goods is not None:goods._validate_prepared(q._goods)

def apply_prepared(book,money,goods,q):
    if q._money is not None:money._apply_prepared(q._money)
    if q._goods is not None:goods._apply_prepared(q._goods)
    return book._apply(q._delta)

def audit_links(book,money,goods):
    if book.world!=money.world or book.world!=goods.world:raise ContractError('world mismatch')
    mb=iter(b for b in money.journal() if b.contract);gb=iter(b for b in goods.journal() if b.contract)
    for e in book.journal():
        if e.evidence is None:continue
        if e.evidence.domain=='money':
            b=next(mb,None)
            if b is None or b.joint or b.revision!=e.evidence.revision or b.at!=e.at or tuple(x.authorization for x in b.entries)!=(money_intent(e.command),):raise ContractError('invariant')
        elif e.evidence.domain=='goods':
            b=next(gb,None)
            if b is None or b.joint or b.revision!=e.evidence.revision or b.at!=e.at or b.transactions!=(goods_intent(e.command),):raise ContractError('invariant')
        else:raise ContractError('invariant')
    if next(mb,None) is not None or next(gb,None) is not None:raise ContractError('invariant')
