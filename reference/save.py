"""Canonical v1 checkpoint reference. Same specified envelope/layout as native candidate."""
from dataclasses import replace
from itertools import chain
import struct
from pathlib import Path
import os
import entities as e, components as w, agenda as a, ledger as l, materials as m, contracts as c, simulation as s
from save_wire import *
MAGIC=b'DWE2SNAP';VERSION=1;SCHEMA=0x44574532534e0001
HEADER=struct.Struct('<8sHHQQQQ')
MASK=(1<<64)-1
def checksum(prefix,body):
    value=0xcbf29ce484222325
    for b in chain(prefix,body):value=((value^b)*0x100000001b3)&MASK
    return value
def checkpoint(sim):
    world=sim.world
    def row(r):
        active=r.handle is not None
        return EntityRow(r.id,r.kind,r.name,r.created,r.retirement,world.presence(r.id) if active else None,world.origin(r.id),
            *(world._value(r.id,k) if active else None for k in (w.C.VITALITY,w.C.DURABILITY,w.C.CLASSIFICATION)))
    ws=WorldState(world.revision,world.now,world._next,tuple(row(r) for r in world.records()))
    agenda=sim.agenda
    ag=AgendaState(agenda.revision,agenda.now,agenda._frontier,agenda._count,agenda._limit,agenda.pending(),frozenset(agenda._used))
    money=sim.money
    ms=MoneyState(money.revision,tuple(sorted(money.currency_definitions(),key=lambda x:x.id)),tuple(sorted(money.account_definitions(),key=lambda x:x.id)),money.journal())
    goods=sim.goods
    gs=GoodsState(goods.revision,tuple(sorted(goods._resources.values(),key=lambda x:x.id)),tuple(sorted(goods.container_definitions(),key=lambda x:x.id)),tuple(sorted(goods.source_definitions(),key=lambda x:x.id)),tuple(sorted(goods._recipes.values(),key=lambda x:x.id)),goods.journal())
    return Checkpoint(ws,ag,ms,gs,sim.contracts.journal(),sim.basis().revision,sim._baseline,sim._baseline_at,tuple(sorted(sim._watches.items())),sim.journal())

def restore_world(key,state):
    out=w.ComponentWorld(key);previous=Instant(0)
    for r in state.rows:
        if r.id!=out._next or r.id==e.MAX or not r.name.strip() or r.created>state.at or r.created<previous:raise SaveError('entity record')
        previous=r.created;out._next+=1
        if r.retirement is not None:
            if not r.created<=r.retirement.at<=state.at or not r.retirement.reason.strip():raise SaveError('retirement')
            handle=None
        else:
            slot=len(out._slots)
            if slot>e.MAX_SLOT:raise SaveError('slot limit')
            out._slots.append((0,r.id));handle=e.Handle(key,out._instance,slot,0);out._kinds.setdefault(r.kind,set()).add(r.id)
        out._records[r.id]=e.Record(r.id,r.kind,r.name,r.created,handle,r.retirement)
    if state.next!=out._next or (state.revision==0 and state.rows):raise SaveError('entity high water')
    for r in state.rows:
        if r.origin is not None:
            x=r.origin
            if not x.source.strip() or x.schema==0 or x.kind!=r.kind or x in out._by_origin:raise SaveError('origin')
            out._origins[r.id]=x;out._by_origin[x]=r.id
        if r.retirement is not None:
            if any(x is not None for x in (r.presence,r.vitality,r.durability,r.classification)):raise SaveError('retired active data')
            continue
        handle=out.handle(r.id);out._check(r.kind,r.presence,r.id)
        out._column.insert(handle,r.presence);out._add(r.id,r.presence)
        for k,v in ((w.C.VITALITY,r.vitality),(w.C.DURABILITY,r.durability),(w.C.CLASSIFICATION,r.classification)):
            if v is not None:
                if not w.valid(k,v,r.kind):raise SaveError('component value')
                out._optional[k].insert(handle,v)
    out.revision=state.revision;out.now=state.at;out.validate();return out
def restore_agenda(state):
    out=a.Agenda(state.limit);out._now=state.at;out._revision=state.revision
    out._frontier=state.frontier;out._count=state.count;out._used=set(state.used)
    for k in out._used:out._key(k)
    previous=None
    for event in state.pending:
        if (previous is not None and previous>=event.order) or event.spec.key in out._pending or event.spec.key not in out._used:raise SaveError('agenda order')
        previous=event.order;out._insert(event)
    out.validate();return out
def restore_money(key,state):
    out=l.Ledger(key)
    for x in state.currencies:out.register_currency(x)
    for x in state.accounts:out.open_account(x)
    last=0
    for j in state.journal:
        if not last<j.revision<=state.revision or j.joint and j.contract:raise SaveError('money journal revision')
        q=out.prepare(out.basis(),j.at,[x.authorization for x in j.entries])
        if q.batch.entries!=j.entries:raise SaveError('money journal evidence')
        out._apply_state(q,False);last=j.revision
    if out.revision!=state.revision:raise SaveError('money revision')
    out._journal=list(state.journal);out.audit();return out
def restore_goods(key,state):
    out=m.Store(key)
    for x in state.resources:out.register_resource(x)
    for x in state.containers:out.register_container(x)
    for x in state.sources:out.register_source(x)
    for x in state.recipes:out.register_recipe(x)
    last=0
    for j in state.journal:
        if not last<j.revision<=state.revision or j.joint and j.contract:raise SaveError('goods journal revision')
        q=out.prepare(out.basis(),j.at,j.transactions)
        if replace(q.batch,revision=j.revision,joint=j.joint,contract=j.contract)!=j:raise SaveError('goods journal evidence')
        out._apply_state(q,False);last=j.revision
    if out.revision!=state.revision:raise SaveError('goods revision')
    out._journal=list(state.journal);out.audit();return out
def restore(key,state):
    out=object.__new__(s.Simulation)
    out._world=restore_world(key,state.world);out._agenda=restore_agenda(state.agenda)
    out._money=restore_money(key,state.money);out._goods=restore_goods(key,state.goods);out._contracts=c.Book(key)
    for entry in state.contracts:out._contracts._apply(out._contracts._stage(entry))
    out._instance=next(s._instances);out._revision=state.revision;out._baseline=state.baseline;out._baseline_at=state.baseline_at
    out._watches=dict(state.watches);out._journal=list(state.journal);out._used={entry.receipt.id for entry in state.journal}
    out._protected_places={d.place for d in chain(out.goods.container_definitions(),out.goods.source_definitions())}
    out.audit();return out
def _payload(sim):
    writer=Writer();CHECKPOINT.put(writer,checkpoint(sim));return writer.data
def encode(sim):
    if not __debug__:raise SaveError('reference validation requires assertions enabled')
    sim.audit()
    payload=_payload(sim)
    prefix=struct.pack('<8sHHQQQ',MAGIC,VERSION,0,SCHEMA,sim.world.key,len(payload))
    return prefix+struct.pack('<Q',checksum(prefix,payload))+payload
def decode(data,expected_world=None):
    if not __debug__:raise SaveError('reference validation requires assertions enabled')
    if len(data)>MAX_PAYLOAD+HEADER.size:raise SaveError('size')
    if len(data)<HEADER.size:raise SaveError('truncated header')
    magic,version,flags,schema,key,length,wanted=HEADER.unpack_from(data)
    if magic!=MAGIC:raise SaveError('magic')
    if version!=VERSION or flags:raise SaveError('version')
    if schema!=SCHEMA:raise SaveError('schema')
    if expected_world is not None and expected_world!=key:raise SaveError('foreign world')
    if length>MAX_PAYLOAD:raise SaveError('size')
    if len(data)!=HEADER.size+length:raise SaveError('truncated or trailing')
    payload=memoryview(data)[HEADER.size:]
    if checksum(memoryview(data)[:HEADER.size-8],payload)!=wanted:raise SaveError('checksum')
    try:
        r=Reader(payload);state=CHECKPOINT.get(r)
        if not r.done():raise SaveError('trailing payload')
        sim=restore(key,state)
        if _payload(sim)!=payload:raise SaveError('noncanonical state')
        return sim
    except (ValueError,AssertionError,TypeError,AttributeError,KeyError,IndexError,OverflowError) as exc:
        if type(exc) is SaveError:raise
        raise SaveError('invalid owner state') from exc
def save_new(sim,path):
    data=encode(sim)
    with open(path,'xb') as file:file.write(data);file.flush();os.fsync(file.fileno())
def load(path,expected_world=None):
    with open(path,'rb') as file:data=file.read(MAX_PAYLOAD+HEADER.size+1)
    return decode(data,expected_world)
