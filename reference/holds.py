"""Shared sparse reservation staging; reservations are NOT additional assets."""
from dataclasses import dataclass
from collections import defaultdict
from entities import MAX
from simtime import Instant

MAX128=(1<<128)-1
class HoldError(ValueError): pass

def uint(n):return type(n) is int and 0<n<=MAX

@dataclass(frozen=True)
class Reservation:
    id:int
    target:int
    units:int
    created_at:Instant

# Same grammar in both domains: amount means minor units or physical quanta.
@dataclass(frozen=True)
class Hold:
    target:int
    id:int
    amount:int

@dataclass(frozen=True)
class Release:
    id:int
    amount:int

@dataclass(frozen=True)
class Claim:
    id:int
    amount:int

@dataclass(frozen=True)
class Delta:
    new:tuple
    reductions:tuple
    totals:tuple

class Stage:
    def __init__(self):
        self.new={};self.reductions=defaultdict(int)
        self.added=defaultdict(int);self.removed=defaultdict(int);self.claimed=defaultdict(int)

class Book:
    def __init__(self):self.active={};self.used=set();self.totals={}
    def get(self,id):return self.active.get(id)
    def total(self,target):return self.totals.get(target,0)
    def snapshot(self):return tuple(self.active[k] for k in sorted(self.active))
    def hold(self,s,id,target,units,at):
        if not uint(id) or not uint(units):raise HoldError('invalid reservation')
        if id in self.used or id in s.new:raise HoldError('duplicate reservation')
        s.new[id]=Reservation(id,target,units,at);s.added[target]+=units
    def reduce(self,s,id,units,claim):
        if not uint(id) or not uint(units):raise HoldError('invalid reservation')
        r=self.get(id)
        if r is None:raise HoldError('unknown reservation')
        s.reductions[id]+=units
        if s.reductions[id]>r.units:raise HoldError('reservation overdraw')
        s.removed[r.target]+=units
        if claim:s.claimed[r.target]+=units
        return r.target
    def finish(self,s,gross,opening):
        totals={}
        for k in sorted(s.added.keys()|s.removed.keys()|gross.keys()):
            old=self.total(k);amount=opening(k)
            if amount is None or old>amount:raise HoldError('reservation invariant')
            spend=gross.get(k,0)-s.claimed.get(k,0)
            if spend<0:raise HoldError('unmatched claim')
            if spend+s.added.get(k,0)>amount-old:raise HoldError('insufficient available')
            totals[k]=old-s.removed.get(k,0)+s.added.get(k,0)
            if not 0<=totals[k]<=MAX:raise HoldError('reservation invariant')
        return Delta(tuple(sorted(s.new.items())),tuple(sorted(s.reductions.items())),tuple(totals.items()))
    def apply(self,d):
        for id,n in d.reductions:
            r=self.active[id]
            if n==r.units:del self.active[id]
            else:self.active[id]=Reservation(id,r.target,r.units-n,r.created_at)
        for id,r in d.new:self.used.add(id);self.active[id]=r
        for k,n in d.totals:
            if n:self.totals[k]=n
            else:self.totals.pop(k,None)
    def audit(self,opening):
        totals=defaultdict(int)
        for id,r in self.active.items():
            if id!=r.id or id not in self.used or not uint(r.units):raise HoldError('reservation invariant')
            totals[r.target]+=r.units
        if totals!=self.totals or any(opening(k) is None or opening(k)<n for k,n in totals.items()):raise HoldError('reservation invariant')
    def __eq__(self,other):
        return type(other) is Book and (self.active,self.used,self.totals)==(other.active,other.used,other.totals)
