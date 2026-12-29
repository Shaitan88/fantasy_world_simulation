"""Executable lifecycle contract, independent of legacy gameplay.
Python private fields by convention; the Rust API is the intended boundary.
"""
from dataclasses import dataclass, replace
from enum import Enum
from collections import defaultdict
from itertools import count
from simtime import Instant
_instances=count(1)
MAX=(1<<64)-1
MAX_SLOT=(1<<32)-1
class Kind(str,Enum):
    PROVINCE='Province'; SETTLEMENT='Settlement'; CHARACTER='Character'; HOUSEHOLD='Household'; COHORT='Cohort'; POLITY='Polity'; ORGANIZATION='Organization'; ENTERPRISE='Enterprise'; ARMY='Army'; ITEM='Item'; CREATURE='Creature'
@dataclass(frozen=True)
class EntityRef:
    world:int
    id:int
@dataclass(frozen=True)
class Handle:
    world:int
    instance:int
    slot:int
    generation:int
@dataclass(frozen=True)
class Presence:
    mode:str
    target:int|None=None
    def __post_init__(self):
        if self.mode not in ('anchor','at','unknown','nonspatial') or (self.mode=='at')!=(self.target is not None):raise ValueError('invalid presence')
        if self.target is not None and (type(self.target) is not int or not 1<=self.target<=MAX):raise ValueError('invalid target')
ANCHOR=Presence('anchor'); UNKNOWN=Presence('unknown'); NONSPATIAL=Presence('nonspatial')
def at(i):return Presence('at',i)
@dataclass(frozen=True)
class Retirement:
    at:Instant
    reason:str
@dataclass(frozen=True)
class Record:
    id:int; kind:Kind; name:str; created:Instant; handle:Handle|None; retirement:Retirement|None=None
@dataclass(frozen=True)
class Origin:
    source:str; schema:int; kind:Kind; legacy_id:int

class Column:
    """Sparse slot -> dense row. Exact generation match. Internal use."""
    def __init__(self):self.sparse=[];self.handles=[];self.values=[]
    def row(self,h):
        i=self.sparse[h.slot] if 0<=h.slot<len(self.sparse) else None
        return i if i is not None and self.handles[i]==h else None
    def get(self,h):
        i=self.row(h)
        if i is None:raise ValueError('stale handle')
        return self.values[i]
    def insert(self,h,value):
        if h.slot>=len(self.sparse):self.sparse.extend([None]*(h.slot+1-len(self.sparse)))
        if self.sparse[h.slot] is not None:raise ValueError('occupied slot')
        self.sparse[h.slot]=len(self.values);self.handles.append(h);self.values.append(value)
    def replace(self,h,value):
        i=self.row(h)
        if i is None:raise ValueError('stale handle')
        self.values[i]=value
    def remove(self,h):
        i=self.row(h)
        if i is None:raise ValueError('stale handle')
        self.sparse[h.slot]=None
        last_h=self.handles.pop();last_v=self.values.pop()
        if i<len(self.values):
            self.handles[i]=last_h;self.values[i]=last_v;self.sparse[last_h.slot]=i
    def validate(self):
        assert len(self.handles)==len(self.values)
        assert all(self.row(h)==i for i,h in enumerate(self.handles))
        assert all(i is None or self.handles[i].slot==s for s,i in enumerate(self.sparse))

class World:
    def __init__(self,key):
        if type(key) is not int or not 0<=key<=MAX:raise ValueError('invalid key')
        self.key=key;self._instance=next(_instances);self.revision=0;self.now=Instant(0);self._next=1;self._records={};self._slots=[];self._free=[];self._kinds={};self._places={};self._column=Column();self._origins={};self._by_origin={}
    def record(self,i):
        if type(i) is not int or i not in self._records:raise ValueError('unknown entity')
        return self._records[i]
    def reference(self,i):self.record(i);return EntityRef(self.key,i)
    def resolve_ref(self,r):return self._records.get(r.id) if r.world==self.key else None
    def records(self):return tuple(self._records[i] for i in sorted(self._records))
    def handle(self,i):
        h=self.record(i).handle
        if h is None:raise ValueError('retired')
        return h
    def resolve(self,h):
        if h.world!=self.key or h.instance!=self._instance or not 0<=h.slot<len(self._slots):return None
        g,i=self._slots[h.slot];return i if g==h.generation else None
    def presence(self,i):return self._column.get(self.handle(i))
    def kind_ids(self,k):return tuple(sorted(self._kinds.get(k,())))
    def _active_place(self,i):
        self.handle(i);k=self.record(i).kind
        if k not in (Kind.PROVINCE,Kind.SETTLEMENT):raise ValueError('not place')
        return k
    def residents(self,i):self._active_place(i);return tuple(sorted(self._places.get(i,())))
    def within_province(self,i):
        if self._active_place(i)!=Kind.PROVINCE:raise ValueError('not province')
        result=set(self.residents(i))
        for x in tuple(result):
            if self.record(x).kind==Kind.SETTLEMENT:result.update(self.residents(x))
        return tuple(sorted(result))
    def _check(self,k,p,i=None):
        if not isinstance(p,Presence) or not isinstance(k,Kind):raise ValueError('invalid type')
        if k==Kind.PROVINCE:
            if p==ANCHOR:return
        elif k==Kind.SETTLEMENT:
            if p.mode=='at' and p.target!=i and self._active_place(p.target)==Kind.PROVINCE:return
        elif p.mode=='at' and p.target!=i:self._active_place(p.target);return
        elif p==UNKNOWN or p==NONSPATIAL and k in (Kind.POLITY,Kind.ORGANIZATION):return
        raise ValueError('invalid presence')
    def _time(self,t):
        if type(t) is int:t=Instant(t)  # reference convenience: seconds, not old minutes
        if type(t) is not Instant or t<self.now:raise ValueError('invalid time')
        return t
    def advance_time(self,t):
        t=self._time(t)
        if t!=self.now:self._revision();self.now=t;self.revision+=1
    def _revision(self):
        if self.revision==MAX:raise ValueError('revision exhausted')
    def _add(self,i,p):
        if p.mode=='at':self._places.setdefault(p.target,set()).add(i)
    def _remove(self,i,p):
        if p.mode=='at':
            s=self._places[p.target];s.remove(i)
            if not s:del self._places[p.target]
    def spawn(self,k,name,p,when=None):
        if not isinstance(name,str) or not name.strip():raise ValueError('invalid name')
        when=self._time(self.now if when is None else when);self._check(k,p);self._revision()
        if self._next==MAX or not self._free and len(self._slots)>MAX_SLOT:raise ValueError('id exhausted')
        i=self._next;self._next+=1
        if self._free:
            slot=self._free.pop();g,_=self._slots[slot];self._slots[slot]=(g,i)
        else:
            slot=len(self._slots);g=0;self._slots.append((g,i))
        h=Handle(self.key,self._instance,slot,g)
        self._records[i]=Record(i,k,name,when,h)
        self._column.insert(h,p);self._kinds.setdefault(k,set()).add(i);self._add(i,p)
        self.revision+=1;self.now=when;return i
    def relocate(self,i,p):
        h=self.handle(i);k=self.record(i).kind;old=self.presence(i)
        if old==p:return
        if k in (Kind.PROVINCE,Kind.SETTLEMENT):raise ValueError('immutable anchor')
        self._check(k,p,i);self._revision()
        self._remove(i,old);self._column.replace(h,p);self._add(i,p);self.revision+=1
    def retire(self,i,when,reason):
        h=self.handle(i);old=self.presence(i);r=self.record(i)
        if not isinstance(reason,str) or not reason.strip():raise ValueError('empty reason')
        when=self._time(when)
        if self._places.get(i):raise ValueError('occupied')
        self._revision()
        self._remove(i,old);self._column.remove(h)
        s=self._kinds[r.kind];s.remove(i)
        if not s:del self._kinds[r.kind]
        self._records[i]=replace(r,handle=None,retirement=Retirement(when,reason))
        g=h.generation
        if g<MAX_SLOT:g+=1;self._free.append(h.slot)
        self._slots[h.slot]=(g,None);self.revision+=1;self.now=when
    def bind_origin(self,i,o):
        self.handle(i)
        if not isinstance(o,Origin) or not isinstance(o.source,str) or not o.source.strip() or type(o.schema) is not int or not 1<=o.schema<=MAX_SLOT or o.kind!=self.record(i).kind or type(o.legacy_id) is not int or not 0<=o.legacy_id<=MAX:raise ValueError('invalid origin')
        if i in self._origins or o in self._by_origin:raise ValueError('duplicate origin')
        self._revision();self._origins[i]=o;self._by_origin[o]=i;self.revision+=1
    def origin(self,i):return self._origins.get(i)
    def find_origin(self,o):return self._by_origin.get(o)
    def validate(self):
        self._column.validate();kinds=defaultdict(set);places=defaultdict(set);seen=set()
        free=set(self._free);assert len(free)==len(self._free)
        assert all(0<=s<len(self._slots) and self._slots[s][1] is None for s in free)
        for h,p in zip(self._column.handles,self._column.values):
            i=self.resolve(h);assert i is not None and i not in seen;seen.add(i)
            r=self.record(i);self._check(r.kind,p,i);kinds[r.kind].add(i)
            if p.mode=='at':places[p.target].add(i)
        for i,r in self._records.items():
            assert i==r.id and 0<i<self._next and r.created<=self.now
            if r.retirement is None:assert i in seen and self.resolve(r.handle)==i
            else:assert i not in seen and r.handle is None and r.created<=r.retirement.at<=self.now and r.retirement.reason.strip()
        for s,(g,i) in enumerate(self._slots):
            if i is None:assert s in free or g==MAX_SLOT
            else:assert self.record(i).handle==Handle(self.key,self._instance,s,g)
        assert kinds==self._kinds and places==self._places
        assert len(self._origins)==len(self._by_origin)
        for i,o in self._origins.items():assert self.record(i).kind==o.kind and self._by_origin[o]==i
    def canonical(self):
        return tuple((r.id,r.kind.value,r.name,r.created,r.retirement,self.presence(r.id) if r.handle else None,self.origin(r.id)) for r in self.records())
