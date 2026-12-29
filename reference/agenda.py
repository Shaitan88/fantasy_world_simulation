"""Deterministic event agenda reference. No direct mutation of ECS or economic ledger."""
from dataclasses import dataclass, replace
from enum import IntEnum
from heapq import heappush, heappop, heapify
from itertools import count
from entities import MAX
from simtime import Instant, Span, TimeError, integer, U16

_instances = count(1)


class QueueError(ValueError):
    pass


@dataclass(frozen=True, order=True)
class EventKey:
    source: int
    serial: int


class EventKind(IntEnum):
    SIGNAL = 1
    JOURNEY_ARRIVAL = 2
    BATTLE_ROUND = 3
    ECONOMIC_CYCLE = 4
    CLIMATE_CYCLE = 5
    CONTRACT_DEADLINE = 6
    CONTRACT_INSPECT = 7


@dataclass(frozen=True)
class Repeat:
    every: Span
    remaining: int | None = None  # number of FUTURE occurrences, None = indefinite


@dataclass(frozen=True)
class EventSpec:
    key: EventKey
    at: Instant
    phase: int
    kind: EventKind
    subject: int | None = None
    repeat: Repeat | None = None


@dataclass(frozen=True)
class Event:
    spec: EventSpec
    occurrence: int = 0

    @property
    def order(self):
        return self.spec.at, self.spec.phase, self.spec.key


@dataclass(frozen=True)
class Schedule:
    spec: EventSpec

    @property
    def key(self):
        return self.spec.key


@dataclass(frozen=True)
class Cancel:
    key: EventKey


@dataclass(frozen=True)
class Reschedule:
    key: EventKey
    at: Instant
    phase: int


@dataclass(frozen=True)
class Ticket:
    _instance: int
    _revision: int
    event: Event


class Disposition(IntEnum):
    CONTINUE = 1
    STOP = 2


@dataclass(frozen=True)
class Progress:
    processed: int
    reached_target: bool


@dataclass(frozen=True)
class PreparedAgenda:
    instance:int
    opening:int
    revision:int
    at:Instant
    edits:tuple
    finish:tuple|None

class Agenda:
    def __init__(self, max_at_instant=100000):
        if not integer(max_at_instant,1):
            raise QueueError('instant limit')
        self._instance = next(_instances)
        self._now = Instant(0)
        self._revision = 0
        self._frontier = None
        self._count = 0
        self._limit = max_at_instant
        self._pending = {}
        self._heap = []
        self._used = set()

    @property
    def now(self):
        return self._now

    @property
    def revision(self):
        return self._revision

    def pending(self):
        return tuple(sorted(self._pending.values(),key=lambda e:e.order))

    def pending_count(self):
        return len(self._pending)

    def used_count(self):
        return len(self._used)

    def _next_revision(self):
        if self._revision == MAX:
            raise QueueError('overflow')
        return self._revision + 1

    @staticmethod
    def _key(k):
        if type(k) is not EventKey or not integer(k.source,1) or not integer(k.serial,1):
            raise QueueError('invalid key')

    @classmethod
    def _validate_spec(cls,s):
        if type(s) is not EventSpec:
            raise QueueError('invalid spec')
        cls._key(s.key)
        if type(s.at) is not Instant or not integer(s.phase,0,U16) or type(s.kind) is not EventKind or (s.subject is not None and not integer(s.subject,1)):
            raise QueueError('invalid spec')
        r = s.repeat
        if r is not None and (type(r) is not Repeat or type(r.every) is not Span or r.every.seconds == 0
                              or (r.remaining is not None and not integer(r.remaining,1))):
            raise QueueError('invalid repeat')

    @classmethod
    def _check_new(cls,e,now,frontier):
        cls._validate_spec(e.spec)
        if e.spec.at < now:
            raise QueueError('past')
        if frontier and e.spec.at == frontier[0] and e.spec.phase <= frontier[1]:
            raise QueueError('causal order')

    def _insert(self,e):
        assert e.spec.key not in self._pending
        self._pending[e.spec.key] = e
        heappush(self._heap,e.order)

    def _remove(self,key):
        return self._pending.pop(key)

    def _head(self):
        # Old heap entries may exist after cancel/reschedule. Pending map is authoritative.
        while self._heap:
            order = self._heap[0]
            e = self._pending.get(order[2])
            if e is not None and e.order == order:
                return e
            heappop(self._heap)
        return None

    def _compact(self):
        if len(self._heap) > 2*len(self._pending)+64:
            self._heap = [e.order for e in self._pending.values()]
            heapify(self._heap)

    def _preflight(self,edits,now,frontier,current=None):
        edits = tuple(edits)
        for edit in edits:
            if type(edit) not in (Schedule,Cancel,Reschedule):
                raise QueueError('invalid edit')
            if type(edit) is Schedule:
                self._validate_spec(edit.spec)
            else:
                self._key(edit.key)
            if type(edit) is Reschedule and (type(edit.at) is not Instant or not integer(edit.phase,0,U16)):
                raise QueueError('invalid spec')
        seen = set()
        effective = []
        for edit in sorted(edits,key=lambda x:x.key):
            k = edit.key
            if k in seen:
                raise QueueError('duplicate edit')
            seen.add(k)
            if k == current:
                raise QueueError('current event')
            if type(edit) is Schedule:
                if k in self._used:
                    raise QueueError('duplicate key')
                self._check_new(Event(edit.spec),now,frontier)
            elif k not in self._pending:
                raise QueueError('missing event')
            elif type(edit) is Reschedule:
                e = self._pending[k]
                if (e.spec.at,e.spec.phase) == (edit.at,edit.phase):
                    continue
                self._check_new(replace(e,spec=replace(e.spec,at=edit.at,phase=edit.phase)),now,frontier)
            effective.append(edit)
        return effective

    def _apply(self,edits):
        for edit in edits:
            if type(edit) is Schedule:
                self._used.add(edit.key)
                self._insert(Event(edit.spec))
            elif type(edit) is Cancel:
                self._remove(edit.key)
            else:
                e = self._remove(edit.key)
                self._insert(replace(e,spec=replace(e.spec,at=edit.at,phase=edit.phase)))
        self._compact()

    def edit(self,edits):
        effective = self._preflight(edits,self.now,self._frontier)
        if not effective:
            return 0
        revision = self._next_revision()
        self._apply(effective)
        self._revision = revision
        return len(effective)

    def peek_due(self,until):
        if type(until) is not Instant or until < self.now:
            raise QueueError('past')
        e = self._head()
        return Ticket(self._instance,self.revision,e) if e and e.spec.at <= until else None

    @staticmethod
    def _recurrence(e,disposition):
        r = e.spec.repeat
        if not r or disposition == Disposition.STOP:
            return None
        if e.occurrence == MAX:
            raise QueueError('overflow')
        try:
            when = e.spec.at.add(r.every)
        except TimeError as exc:
            raise QueueError('overflow') from exc
        next_repeat = None if r.remaining == 1 else replace(r,remaining=r.remaining-1) if r.remaining is not None else r
        return Event(replace(e.spec,at=when,repeat=next_repeat),e.occurrence+1)

    def finish(self,ticket,disposition=Disposition.CONTINUE,edits=()):
        p=self._prepare_finish(ticket,disposition,edits);self._apply_prepared(p)

    def _prepare_finish(self,ticket,disposition,edits):
        if type(ticket) is not Ticket or ticket._instance != self._instance:
            raise QueueError('foreign ticket')
        if ticket._revision != self.revision or ticket.event != self._head():
            raise QueueError('stale ticket')
        if type(disposition) is not Disposition:
            raise QueueError('invalid disposition')
        e = ticket.event
        executed = self._count+1 if self._frontier and self._frontier[0] == e.spec.at else 1
        if executed > self._limit:
            raise QueueError('instant limit')
        next_event = self._recurrence(e,disposition)
        effective = self._preflight(edits,e.spec.at,e.order,e.spec.key)
        revision = self._next_revision()
        return PreparedAgenda(self._instance,self.revision,revision,e.spec.at,tuple(effective),(e,next_event,executed))

    def _prepare_idle(self,until,edits):
        if type(until) is not Instant or until<self.now:raise QueueError('past')
        e=self._head()
        if e and e.spec.at<=until:raise QueueError('due events')
        effective=self._preflight(edits,until,self._frontier)
        revision=self._next_revision() if effective or until!=self.now else self.revision
        return PreparedAgenda(self._instance,self.revision,revision,until,tuple(effective),None)

    def _validate_prepared(self,p):
        if type(p) is not PreparedAgenda or p.instance!=self._instance:raise QueueError('foreign ticket')
        if p.opening!=self.revision:raise QueueError('stale ticket')

    def _apply_prepared(self,p):
        if p.finish is not None:
            e,next_event,executed=p.finish
            self._remove(e.spec.key);self._apply(p.edits)
            if next_event:self._insert(next_event)
            self._frontier,self._count=e.order,executed
        else:self._apply(p.edits)
        self._now,self._revision=p.at,p.revision

    def advance_idle(self,until):
        if type(until) is not Instant or until < self.now:
            raise QueueError('past')
        e = self._head()
        if e and e.spec.at <= until:
            raise QueueError('due events')
        if until != self.now:
            self._revision = self._next_revision()
            self._now = until

    def run_until(self,until,budget,handler):
        """Bounded driver. Handler returns intents only; previous successful work is retained."""
        if not integer(budget):
            raise QueueError('invalid budget')
        processed = 0
        while True:
            ticket = self.peek_due(until)
            if ticket is None:
                self.advance_idle(until)
                return Progress(processed,True)
            if processed == budget:
                return Progress(processed,False)
            disposition, edits = handler(ticket.event)
            self.finish(ticket,disposition,edits)
            processed += 1

    def validate(self):
        assert self._count <= self._limit
        assert (self._frontier is None) == (self._count == 0)
        assert self._frontier is None or (self._frontier[0] <= self.now and self._frontier[2] in self._used)
        assert len(self._heap) <= 2*len(self._pending)+66
        heap_entries = set(self._heap)
        for k,e in self._pending.items():
            assert k == e.spec.key and k in self._used and e.order in heap_entries
            assert e.spec.at >= self.now and (not self._frontier or e.order > self._frontier)
            self._validate_spec(e.spec)
        for i in range(1,len(self._heap)):
            assert self._heap[(i-1)//2] <= self._heap[i]
