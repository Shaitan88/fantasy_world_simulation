"""Experimental reference contract: immutable input -> parallel intents -> atomic commit.
Not a port of the legacy economy. All quantities are integer base units.
"""
from dataclasses import dataclass
from concurrent.futures import ProcessPoolExecutor
from heapq import heappush, heappop
from functools import partial
from typing import Iterable

MASK=(1<<64)-1
def mix(x):
    x=(x+0x9E3779B97F4A7C15)&MASK
    x=((x^(x>>30))*0xBF58476D1CE4E5B9)&MASK
    x=((x^(x>>27))*0x94D049BB133111EB)&MASK
    return x^(x>>31)

def draw(seed,tick,entity,stream,ordinal=0):
    """Versioned local counter-based stream; no order/worker dependency."""
    x=seed&MASK
    for v in (tick,entity,stream,ordinal):x=mix(x^(v&MASK))
    return x

@dataclass(frozen=True)
class Buyer:
    id:int
    cash:int
    stock:int=0

@dataclass(frozen=True)
class Offer:
    seller:int
    quantity:int
    price:int

@dataclass(frozen=True)
class Intent:
    buyer:int
    quantity:int
    limit:int
    priority:int

@dataclass(frozen=True)
class Deal:
    buyer:int
    seller:int
    quantity:int
    payment:int

def proposal(b,seed,tick):
    # Synthetic decisions only; do not infer real consumer needs from this test.
    return Intent(b.id,1+draw(seed,tick,b.id,1)%12,
                  1+draw(seed,tick,b.id,2)%12,draw(seed,tick,b.id,3))

def prices(buyers,seed,tick,workers):
    if workers<1:raise ValueError('worker count')
    f=partial(proposal,seed=seed,tick=tick)
    if workers==1:return list(map(f,buyers))
    with ProcessPoolExecutor(max_workers=workers) as pool:
        return list(pool.map(f,buyers,chunksize=512))

def clear(buyers:Iterable[Buyer],offer:Offer,intents:Iterable[Intent],seller_cash=0):
    # Copy-on-commit reference. Validate before applying any transition.
    b=list(buyers); ins=list(intents)
    if (offer.quantity<0 or offer.price<=0 or seller_cash<0 or any(x.cash<0 or x.stock<0 for x in b)
        or len({x.id for x in b})!=len(b) or any(x.id==offer.seller for x in b)):
        raise ValueError('invalid snapshot')
    rows={x.id:x for x in b}
    if (len({i.buyer for i in ins})!=len(ins) or any(i.buyer not in rows or i.quantity<0 or i.limit<0 for i in ins)):
        raise ValueError('invalid intent batch')
    remaining=offer.quantity; received=seller_cash; deals=[]
    for i in sorted(ins,key=lambda i:(-i.limit,i.priority,i.buyer)):
        if i.limit<offer.price:continue
        row=rows[i.buyer]
        n=min(i.quantity,remaining,row.cash//offer.price)
        if not n:continue
        paid=n*offer.price
        rows[i.buyer]=Buyer(row.id,row.cash-paid,row.stock+n)
        remaining-=n;received+=paid;deals.append(Deal(i.buyer,offer.seller,n,paid))
    assert sum(x.cash for x in rows.values())+received==sum(x.cash for x in b)+seller_cash
    assert sum(x.stock for x in rows.values())+remaining==sum(x.stock for x in b)+offer.quantity
    return sorted(rows.values(),key=lambda x:x.id),remaining,received,deals

@dataclass(frozen=True,order=True)
class Event:
    minute:int
    phase:int
    entity:int
    seq:int

class Timeline:
    def __init__(self):self.now=0;self._queue=[];self._keys=set();self._last=None
    def schedule(self,event):
        if event.minute<self.now or event in self._keys or (self._last is not None and event<=self._last):
            raise ValueError('past or duplicate event')
        heappush(self._queue,event);self._keys.add(event)
    def advance(self,until):
        if until<self.now:raise ValueError('time reversal')
        while self._queue and self._queue[0].minute<=until:
            e=heappop(self._queue);self._keys.remove(e);self.now=e.minute;self._last=e
            yield e
        self.now=until

@dataclass(frozen=True)
class Task:
    name:str
    reads:frozenset
    writes:frozenset
    after:frozenset=frozenset()

def waves(tasks):
    """Stable topological batches; undeclared conflicting tasks serialized."""
    tasks=list(tasks); waiting={t.name:t for t in tasks};done=set()
    if len(waiting)!=len(tasks) or any(not t.after<=waiting.keys() for t in tasks):
        raise ValueError('bad task graph')
    while waiting:
        stage=[];reads=set();writes=set()
        for name,t in sorted(waiting.items()):
            if not t.after<=done or t.writes&(reads|writes) or t.reads&writes:continue
            stage.append(name);reads.update(t.reads);writes.update(t.writes)
        if not stage:raise ValueError('dependency cycle')
        for n in stage:del waiting[n]
        done.update(stage);yield stage
