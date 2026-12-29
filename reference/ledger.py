"""Financial ledger reference, integer minor units. No authentication; paired commit in exchange.py.
Python is a trusted reference API, not a sandbox.
"""
from dataclasses import dataclass, replace
from enum import Enum
from itertools import count
from collections import defaultdict
import re
from entities import MAX
from simtime import Instant
from holds import Book, Stage as HoldStage, Hold, Release, Claim, HoldError

MAX128 = (1 << 128)-1
_instances = count(1)


class LedgerError(ValueError):
    pass


def uint(x, low=0, high=MAX):
    return type(x) is int and low <= x <= high


@dataclass(frozen=True)
class Currency:
    id: int
    code: str
    decimals: int
    issuer: int


@dataclass(frozen=True)
class Account:
    id: int
    currency: int
    owner: int
    controller: int


@dataclass(frozen=True, order=True)
class TxId:
    source: int
    serial: int


class Reason(Enum):
    TRADE = 'trade'
    WAGE = 'wage'
    TAX = 'tax'
    GIFT = 'gift'
    EXCHANGE = 'exchange'
    ISSUE = 'issue'
    DESTROY = 'destroy'
    OTHER = 'other'


@dataclass(frozen=True)
class Transfer:
    source: int
    target: int
    amount: int


@dataclass(frozen=True)
class Issue:
    target: int
    amount: int


@dataclass(frozen=True)
class Destroy:
    source: int
    amount: int


@dataclass(frozen=True)
class Transaction:
    id: TxId
    reason: Reason
    memo: str
    actor: int
    legs: tuple

    def __post_init__(self):
        object.__setattr__(self,'legs',tuple(self.legs))


@dataclass(frozen=True)
class Authorized:
    tx: Transaction
    approvers: frozenset

    def __post_init__(self):
        object.__setattr__(self,'approvers',frozenset(self.approvers))


class Side(Enum):
    DEBIT = 'debit'
    CREDIT = 'credit'


@dataclass(frozen=True)
class Posting:
    currency: int
    endpoint: str   # account or circulation (virtual contra account)
    id: int
    side: Side
    amount: int


@dataclass(frozen=True)
class JournalTransaction:
    authorization: Authorized
    postings: tuple


@dataclass(frozen=True)
class JournalBatch:
    revision: int
    at: Instant
    entries: tuple
    joint: bool=False
    contract: bool=False


@dataclass(frozen=True)
class Basis:
    _instance: int
    revision: int


@dataclass(frozen=True)
class LedgerView:
    basis: Basis
    world: int
    at: Instant
    accounts: tuple
    currencies: tuple
    reservations: tuple


@dataclass(frozen=True)
class Prepared:
    _basis: Basis
    batch: JournalBatch
    _balances: tuple
    _supplies: tuple
    _holds: object


class Ledger:
    def __init__(self, world):
        if not uint(world):
            raise LedgerError('invalid id')
        self.world=world
        self._instance=next(_instances)
        self._revision=0
        self._at=Instant(0)
        self._accounts={}
        self._currencies={}
        self._codes=set()
        self._used=set()
        self._journal=[];self._holds=Book()

    @property
    def revision(self):
        return self._revision

    @property
    def at(self):
        return self._at

    def basis(self):
        return Basis(self._instance,self.revision)

    def account_definitions(self):return (a for a,_ in self._accounts.values())
    def currency_definitions(self):return (c for c,_ in self._currencies.values())
    def has_transaction(self,id):return id in self._used
    def snapshot(self):
        return LedgerView(self.basis(),self.world,self.at,tuple(sorted(self._accounts.items())),tuple(sorted(self._currencies.items())),self._holds.snapshot())

    def reservation(self,id):return self._holds.get(id)

    def available(self,id):
        b=self.balance(id)
        return None if b is None else b-self._holds.total(id)

    def account_definition(self,id):
        row=self._accounts.get(id)
        return None if row is None else row[0]

    def balance(self,id):
        row=self._accounts.get(id)
        return row[1] if row is not None else None

    def currency_exists(self,id):return id in self._currencies

    def supply(self,id):
        row=self._currencies.get(id)
        return row[1] if row is not None else None

    def journal(self):
        return tuple(self._journal)

    def _next_revision(self):
        if self.revision==MAX:
            raise LedgerError('overflow')
        return self.revision+1

    def _check_basis(self,basis):
        if type(basis) is not Basis or basis._instance!=self._instance:
            raise LedgerError('foreign basis')
        if basis.revision!=self.revision:
            raise LedgerError('stale basis')

    def register_currency(self,c):
        if type(c) is not Currency or not uint(c.id,1) or not uint(c.issuer,1):
            raise LedgerError('invalid id')
        if type(c.code) is not str or not re.fullmatch(r'[a-z0-9_-]{1,32}',c.code) or not uint(c.decimals,0,9):
            raise LedgerError('invalid currency')
        if c.id in self._currencies or c.code in self._codes:
            raise LedgerError('duplicate currency')
        rev=self._next_revision()
        self._currencies[c.id]=(c,0);self._codes.add(c.code);self._revision=rev

    def open_account(self,a):
        if type(a) is not Account or any(not uint(x,1) for x in (a.id,a.currency,a.owner,a.controller)):
            raise LedgerError('invalid id')
        if a.currency not in self._currencies:
            raise LedgerError('unknown currency')
        if a.id in self._accounts:
            raise LedgerError('duplicate account')
        rev=self._next_revision()
        self._accounts[a.id]=(a,0);self._revision=rev

    def _account(self,id):
        if not uint(id,1) or id not in self._accounts:
            raise LedgerError('unknown account')
        return self._accounts[id][0]

    @staticmethod
    def _id(a):
        if type(a) is not Authorized or type(a.tx) is not Transaction or type(a.tx.id) is not TxId or not uint(a.tx.id.source,1) or not uint(a.tx.id.serial,1):
            raise LedgerError('invalid id')
        return a.tx.id

    def _postings(self,a):
        self._id(a)
        tx=a.tx
        if type(tx.reason) is not Reason or type(tx.memo) is not str or not tx.memo.strip() or len(tx.memo.encode('utf-8'))>256 or not tx.legs or not uint(tx.actor,1) or any(not uint(x,1) for x in a.approvers):
            raise LedgerError('invalid transaction')
        out=[]
        for leg in tx.legs:
            if type(leg) in (Hold,Release,Claim):continue
            if type(leg) not in (Transfer,Issue,Destroy):
                raise LedgerError('invalid transaction')
            if not uint(leg.amount,1):
                raise LedgerError('zero amount' if leg.amount==0 else 'invalid amount')
            if type(leg) is Transfer:
                if leg.source==leg.target:
                    raise LedgerError('self transfer')
                x,y=self._account(leg.source),self._account(leg.target)
                if x.currency!=y.currency:
                    raise LedgerError('currency mismatch')
                if x.controller not in a.approvers:
                    raise LedgerError('unauthorized debit')
                currency,debit,credit=x.currency,('account',y.id),('account',x.id)
            elif type(leg) is Issue:
                x=self._account(leg.target)
                if self._currencies[x.currency][0].issuer not in a.approvers:
                    raise LedgerError('unauthorized issue')
                currency,debit,credit=x.currency,('account',x.id),('circulation',x.currency)
            else:
                x=self._account(leg.source)
                if x.controller not in a.approvers:
                    raise LedgerError('unauthorized debit')
                currency,debit,credit=x.currency,('circulation',x.currency),('account',x.id)
            out.append(Posting(currency,*debit,Side.DEBIT,leg.amount))
            out.append(Posting(currency,*credit,Side.CREDIT,leg.amount))
        return tuple(out)

    def prepare(self,basis,at,transactions):
        self._check_basis(basis)
        if type(at) is not Instant or at<self.at:
            raise LedgerError('past')
        transactions=tuple(transactions)
        if not transactions:
            raise LedgerError('empty batch')
        entries=[];seen=set();hs=HoldStage()
        accounts=defaultdict(lambda:[0,0]);supplies=defaultdict(lambda:[0,0])
        for a in sorted(transactions,key=self._id):
            id=a.tx.id
            if id in self._used or id in seen:
                raise LedgerError('duplicate transaction')
            seen.add(id)
            postings=self._postings(a)
            claims=defaultdict(int);debits=defaultdict(int)
            try:
                for leg in a.tx.legs:
                    if type(leg) is Hold:
                        if self._account(leg.target).controller not in a.approvers:raise LedgerError('unauthorized debit')
                        self._holds.hold(hs,leg.id,leg.target,leg.amount,at)
                    elif type(leg) in (Release,Claim):
                        r=self._holds.get(leg.id) if uint(leg.id,1) else None
                        if r is None:raise HoldError('unknown reservation')
                        if self._account(r.target).controller not in a.approvers:raise LedgerError('unauthorized debit')
                        self._holds.reduce(hs,leg.id,leg.amount,type(leg) is Claim)
                        if type(leg) is Claim:claims[r.target]+=leg.amount
            except HoldError as e:raise LedgerError(str(e)) from e
            for p in postings:
                if p.endpoint=='account' and p.side is Side.CREDIT:debits[p.id]+=p.amount
                if p.endpoint=='account':
                    flow=accounts[p.id];side=0 if p.side is Side.DEBIT else 1
                else:
                    flow=supplies[p.id];side=0 if p.side is Side.CREDIT else 1
                flow[side]+=p.amount
                if flow[side]>MAX128:
                    raise LedgerError('overflow')
            if any(n>debits[k] for k,n in claims.items()):raise LedgerError("unmatched claim")
            entries.append(JournalTransaction(a,postings))
        def final(flow,opening,limit):
            incoming,outgoing=flow
            if outgoing>opening:
                raise LedgerError('insufficient funds')
            n=opening-outgoing+incoming
            if n>limit:
                raise LedgerError('overflow')
            return n
        balances=tuple((id,final(f,self.balance(id),MAX)) for id,f in sorted(accounts.items()))
        supplies=tuple((id,final(f,self.supply(id),MAX128)) for id,f in sorted(supplies.items()))
        try:holds=self._holds.finish(hs,{k:f[1] for k,f in accounts.items()},self.balance)
        except HoldError as e:raise LedgerError(str(e)) from e
        rev=self._next_revision()
        return Prepared(basis,JournalBatch(rev,at,tuple(entries)),balances,supplies,holds)

    def _validate_prepared(self,p):
        if type(p) is not Prepared:
            raise LedgerError('invalid prepared')
        self._check_basis(p._basis)
    def commit(self,p):
        self._validate_prepared(p)
        return self._apply_prepared(p)

    def _apply_prepared(self,p):return self._apply_state(p,True)

    def _apply_state(self,p,record):
        self._holds.apply(p._holds)
        for id,value in p._balances:
            self._accounts[id]=(self._accounts[id][0],value)
        for id,value in p._supplies:
            self._currencies[id]=(self._currencies[id][0],value)
        for e in p.batch.entries:
            self._used.add(e.authorization.tx.id)
        self._revision=p.batch.revision;self._at=p.batch.at
        if record:self._journal.append(p.batch)
        return self.revision

    def execute(self,basis,at,transactions):
        return self.commit(self.prepare(basis,at,transactions))

    def audit(self):
        replay=Ledger(self.world)
        for c,_ in self._currencies.values():
            replay.register_currency(c)
        for a,_ in self._accounts.values():
            replay.open_account(a)
        last=0
        for batch in self._journal:
            if not last<batch.revision<=self.revision:
                raise LedgerError('invariant')
            try:
                p=replay.prepare(replay.basis(),batch.at,[e.authorization for e in batch.entries])
            except LedgerError as exc:
                raise LedgerError('invariant') from exc
            if p.batch.entries!=batch.entries:
                raise LedgerError('invariant')
            replay._validate_prepared(p);replay._apply_state(p,False);last=batch.revision
        if (replay._accounts!=self._accounts or replay._currencies!=self._currencies or
            replay._holds!=self._holds or replay._used!=self._used or replay._codes!=self._codes or replay.at!=self.at or replay.revision!=self.revision):
            raise LedgerError('invariant')
        try:self._holds.audit(self.balance)
        except HoldError as e:raise LedgerError(str(e)) from e
        totals=defaultdict(int)
        for a,b in self._accounts.values():
            totals[a.currency]+=b
        if any(totals[id]!=s for id,(_,s) in self._currencies.items()):
            raise LedgerError('invariant')
