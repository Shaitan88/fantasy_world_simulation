"""Executable reference for optional components, projections and mutation batches.
Public API contract, not a Python security sandbox.
"""
from dataclasses import dataclass, replace
from enum import IntEnum
from types import MappingProxyType
import re
from entities import World, Kind, Column, MAX, MAX_SLOT, Handle, Record, Retirement
from simtime import Instant


class ComponentId(IntEnum):
    PRESENCE = 1
    LEGACY_ORIGIN = 2
    VITALITY = 3
    DURABILITY = 4
    CLASSIFICATION = 5


@dataclass(frozen=True)
class Descriptor:
    id: ComponentId
    key: str
    schema: int
    lifecycle: str
    kinds: frozenset


C = ComponentId
CATALOG = MappingProxyType({c: Descriptor(c, key, 1, lifecycle, frozenset(kinds))
    for c, key, lifecycle, kinds in (
        (C.PRESENCE, 'core.presence', 'mandatory_active', Kind),
        (C.LEGACY_ORIGIN, 'core.legacy_origin', 'historical', Kind),
        (C.VITALITY, 'core.vitality', 'optional_active', (Kind.CHARACTER, Kind.CREATURE)),
        (C.DURABILITY, 'core.durability', 'optional_active', (Kind.ITEM,)),
        (C.CLASSIFICATION, 'core.classification', 'optional_active', (Kind.CHARACTER, Kind.CREATURE, Kind.ITEM)),
    )})
WRITABLE = frozenset(c for c, d in CATALOG.items() if d.lifecycle == 'optional_active')


@dataclass(frozen=True)
class Vitality:
    current: int
    maximum: int


@dataclass(frozen=True)
class Durability:
    basis_points: int


@dataclass(frozen=True)
class Classification:
    definition: str


TYPES = MappingProxyType({C.VITALITY: Vitality, C.DURABILITY: Durability, C.CLASSIFICATION: Classification})


def valid(c, v, k):
    if c not in TYPES or type(v) is not TYPES[c] or k not in CATALOG[c].kinds:
        return False
    if c == C.VITALITY:
        return type(v.current) is int and type(v.maximum) is int and 0 <= v.current <= v.maximum <= MAX and v.maximum > 0
    if c == C.DURABILITY:
        return type(v.basis_points) is int and 0 <= v.basis_points <= 10000
    return type(v.definition) is str and len(v.definition) <= 128 and re.fullmatch(r'[a-z0-9_-]+:[a-z0-9_-]+', v.definition) is not None


class ComponentError(ValueError):
    pass


def component_set(items):
    items = tuple(items)
    if any(type(c) is not C for c in items):
        raise ComponentError('invalid component id')
    return frozenset(items)


@dataclass(frozen=True)
class AccessPlan:
    reads: frozenset
    writes: frozenset

    def __init__(self, reads=(), writes=()):
        r, w = component_set(reads), component_set(writes)
        if not w <= WRITABLE:
            raise ComponentError('access denied')
        object.__setattr__(self, 'reads', r)
        object.__setattr__(self, 'writes', w)

    def conflicts(self, other):
        return bool(self.writes & (other.reads | other.writes) or other.writes & self.reads)


@dataclass(frozen=True)
class Scope:
    # None = all; otherwise stable explicit candidate domain, not match results.
    ids: frozenset | None = None

    def __init__(self, ids=None):
        if ids is not None:
            ids = tuple(ids)
            if any(type(i) is not int or not 1 <= i <= MAX for i in ids):
                raise ComponentError('invalid scope')
            ids = frozenset(ids)
        object.__setattr__(self, 'ids', ids)

    def overlaps(self, other):
        if self.ids is None:
            return other.ids is None or bool(other.ids)
        if other.ids is None:
            return bool(self.ids)
        return not self.ids.isdisjoint(other.ids)


@dataclass(frozen=True)
class Row:
    id: int
    kind: Kind
    values: tuple


@dataclass(frozen=True)
class Snapshot:
    _instance: int
    revision: int
    plan: AccessPlan
    scope: Scope
    at: Instant
    rows: tuple

    def _row(self, entity):
        # Binary search avoids copying a second index.
        lo, hi = 0, len(self.rows)
        while lo < hi:
            mid = (lo + hi) // 2
            if self.rows[mid].id < entity:
                lo = mid + 1
            else:
                hi = mid
        if lo == len(self.rows) or self.rows[lo].id != entity:
            raise ComponentError('outside scope')
        return self.rows[lo]

    def get(self, entity, c):
        if type(c) is not C or c not in self.plan.reads:
            raise ComponentError('access denied')
        return next((v for key, v in self._row(entity).values if key == c), None)


@dataclass(frozen=True)
class Mutation:
    entity: int
    component: ComponentId
    value: object = None  # None = remove, not a component value


@dataclass(frozen=True)
class Spawn:
    key:int
    kind:Kind
    name:str
    presence:object

@dataclass(frozen=True)
class Relocate:
    entity:int
    presence:object

@dataclass(frozen=True)
class Retire:
    entity:int
    reason:str

@dataclass(frozen=True)
class PreparedWorld:
    instance:int
    opening:int
    revision:int
    at:Instant
    components:tuple
    moves:tuple
    retires:tuple
    spawns:tuple
    @property
    def created(self):return tuple((op.key,id) for op,id in self.spawns)

class ComponentWorld(World):
    def __init__(self, key):
        super().__init__(key)
        self._optional = {c: Column() for c in WRITABLE}

    def _value(self, i, c):
        h = self.handle(i)
        if c == C.PRESENCE:
            return self._column.get(h)
        if c == C.LEGACY_ORIGIN:
            return self.origin(i)
        col = self._optional[c]
        return col.get(h) if col.row(h) is not None else None

    def _size(self, c):
        if c == C.LEGACY_ORIGIN:
            return len(self._origins)
        return len((self._column if c == C.PRESENCE else self._optional[c]).handles)

    def _candidates(self, c):
        if c == C.LEGACY_ORIGIN:
            return (i for i in self._origins if self.record(i).handle is not None)
        col = self._column if c == C.PRESENCE else self._optional[c]
        return (self.resolve(h) for h in col.handles)

    def validate_scope(self, scope):
        if type(scope) is not Scope:
            raise ComponentError('invalid scope')
        if scope.ids is not None:
            for i in sorted(scope.ids):
                self.handle(i)

    def snapshot(self, plan, kind=None, required=(), scope=Scope()):
        self.validate_scope(scope)
        required = component_set(required)
        if not required <= plan.reads:
            raise ComponentError('access denied')
        if kind is not None and type(kind) is not Kind:
            raise ComponentError('invalid kind')
        driver = min(required, key=lambda c: (self._size(c), c), default=C.PRESENCE)
        rows = []
        candidates = self._candidates(driver) if scope.ids is None else scope.ids
        for i in sorted(candidates):
            k = self.record(i).kind
            if kind is not None and k != kind:
                continue
            values = tuple((c, v) for c in sorted(plan.reads) if (v := self._value(i, c)) is not None)
            if required <= {c for c, _ in values}:
                rows.append(Row(i, k, values))
        return Snapshot(self._instance, self.revision, plan, scope, self.now, tuple(rows))

    def commit_components(self, snapshot, mutations):
        return self.commit_wave(((snapshot, mutations),))

    def commit_wave(self, batches):
        effective=self._prepare_wave(batches)
        if not effective:return 0
        self._revision()
        self._apply_components(effective)
        self.revision+=1
        return len(effective)

    def _prepare_wave(self,batches):
        batches = tuple((s, tuple(ms)) for s, ms in batches)
        for i, (s, _) in enumerate(batches):
            if s._instance != self._instance:
                raise ComponentError('foreign snapshot')
            if s.revision != self.revision:
                raise ComponentError('stale snapshot')
            for other, _ in batches[:i]:
                if s.scope.overlaps(other.scope) and s.plan.conflicts(other.plan):
                    raise ComponentError('conflicting plans')
        ordered = [(s,m) for s,ms in batches for m in ms]
        if any(type(m) is not Mutation or type(m.entity) is not int or type(m.component) is not C for _,m in ordered):
            raise ComponentError('invalid mutation')
        seen, effective = set(), []
        for snapshot,m in sorted(ordered, key=lambda pair: (pair[1].entity,pair[1].component)):
            c = m.component
            if c not in snapshot.plan.writes or c not in WRITABLE:
                raise ComponentError('access denied')
            snapshot._row(m.entity)
            key = (m.entity, c)
            if key in seen:
                raise ComponentError('duplicate mutation')
            seen.add(key)
            h = self.handle(m.entity)
            old = self._value(m.entity, c)
            if m.value is None and old is None:
                raise ComponentError('missing component')
            if m.value is not None and not valid(c, m.value, self.record(m.entity).kind):
                raise ComponentError('invalid component')
            if old != m.value:
                effective.append((h, c, m.value))
        return tuple(effective)

    def _apply_components(self,effective):
        for h, c, v in effective:
            col = self._optional[c]
            if v is None:
                col.remove(h)
            elif col.row(h) is None:
                col.insert(h, v)
            else:
                col.replace(h, v)
    def _prepare_event(self,at,batches,structural):
        if type(at) is not Instant or at<self.now:raise ComponentError('invalid time')
        components=self._prepare_wave(batches)
        keys=set();touched=set();retiring=set()
        for op in structural:
            if type(op) is Spawn:
                if type(op.key) is not int or not 1<=op.key<=MAX or op.key in keys:raise ComponentError('invalid spawn key')
                keys.add(op.key)
            elif type(op) in (Relocate,Retire):
                if type(op.entity) is not int or op.entity in touched:raise ComponentError('structural conflict')
                touched.add(op.entity)
                if type(op) is Retire:retiring.add(op.entity)
            else:raise ComponentError('invalid structural intent')
        if any(m.entity in retiring for _,ms in batches for m in ms):raise ComponentError('structural conflict')
        moves=[];retires=[];spawns=[]
        for op in structural:
            if type(op) is Relocate:
                h=self.handle(op.entity);kind=self.record(op.entity).kind;old=self.presence(op.entity)
                if old==op.presence:continue
                if kind in (Kind.PROVINCE,Kind.SETTLEMENT):raise ComponentError('immutable anchor')
                self._check(kind,op.presence,op.entity)
                if op.presence.target in retiring:raise ComponentError('structural conflict')
                moves.append((op.entity,h,old,op.presence))
            elif type(op) is Retire:
                h=self.handle(op.entity);old=self.presence(op.entity)
                if type(op.reason) is not str or not op.reason.strip():raise ComponentError('empty reason')
                if self._places.get(op.entity):raise ComponentError('occupied')
                retires.append((op.entity,h,old,op.reason))
            else:
                if type(op.name) is not str or not op.name.strip():raise ComponentError('invalid name')
                self._check(op.kind,op.presence)
                if op.presence.target in retiring:raise ComponentError('structural conflict')
                spawns.append(op)
        if self._next+len(spawns)>MAX or len(self._slots)+max(0,len(spawns)-len(self._free))>MAX_SLOT+1:raise ComponentError('id exhausted')
        spawns=tuple((op,self._next+i) for i,op in enumerate(sorted(spawns,key=lambda x:x.key)))
        revision=self.revision
        if at!=self.now or components or moves or retires or spawns:self._revision();revision+=1
        return PreparedWorld(self._instance,self.revision,revision,at,components,tuple(sorted(moves)),tuple(sorted(retires)),spawns)

    def _validate_event(self,p):
        if type(p) is not PreparedWorld or p.instance!=self._instance:raise ComponentError('foreign snapshot')
        if p.opening!=self.revision:raise ComponentError('stale snapshot')

    def _apply_event(self,p):
        self._apply_components(p.components)
        for i,h,old,new in p.moves:self._remove(i,old);self._column.replace(h,new);self._add(i,new)
        for op,i in p.spawns:
            assert i==self._next;self._next+=1
            if self._free:
                slot=self._free.pop();g,_=self._slots[slot];self._slots[slot]=(g,i)
            else:
                slot=len(self._slots);g=0;self._slots.append((g,i))
            h=Handle(self.key,self._instance,slot,g)
            self._records[i]=Record(i,op.kind,op.name,p.at,h)
            self._column.insert(h,op.presence);self._kinds.setdefault(op.kind,set()).add(i);self._add(i,op.presence)
        for i,h,old,reason in p.retires:
            r=self.record(i);self._remove(i,old);self._column.remove(h)
            for col in self._optional.values():
                if col.row(h) is not None:col.remove(h)
            kinds=self._kinds[r.kind];kinds.remove(i)
            if not kinds:del self._kinds[r.kind]
            self._records[i]=replace(r,handle=None,retirement=Retirement(p.at,reason))
            g=h.generation
            if g<MAX_SLOT:g+=1;self._free.append(h.slot)
            self._slots[h.slot]=(g,None)
        self.revision=p.revision;self.now=p.at

    def retire(self, i, when, reason):
        h = self.handle(i)
        super().retire(i, when, reason)
        for col in self._optional.values():
            if col.row(h) is not None:
                col.remove(h)

    def validate(self):
        super().validate()
        for c, col in self._optional.items():
            col.validate()
            for h, v in zip(col.handles, col.values):
                i = self.resolve(h)
                assert i is not None and valid(c, v, self.record(i).kind)

    def canonical(self):
        optional = tuple((i, c, self._value(i, c)) for i in sorted(self._records)
                         if self.record(i).handle is not None for c in sorted(WRITABLE)
                         if self._value(i, c) is not None)
        return super().canonical(), optional
