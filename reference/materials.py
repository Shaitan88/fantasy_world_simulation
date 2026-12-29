"""Material custody reference: finite sources, immutable lot metadata, conservative recipes.
Not physical chemistry, market clearing, ownership or transportation scheduling.
"""
from dataclasses import dataclass, replace
from enum import Enum
from collections import defaultdict
from itertools import count
import re
from entities import MAX
from ledger import TxId, MAX128
from simtime import Instant
import property as prop
from holds import Book, Stage as HoldStage, Hold, Release, Claim, HoldError

_instances = count(1)


class MaterialError(ValueError):
    pass


def uint(x,low=0,high=MAX):
    return type(x) is int and low<=x<=high


def checked(n,high=MAX128):
    if not uint(n,0,high):
        raise MaterialError('overflow')
    return n


def key(s):
    return type(s) is str and re.fullmatch(r'[a-z0-9_-]{1,64}',s) is not None


class Unit(Enum):
    COUNT='count'
    MASS='mass'
    VOLUME='volume'


class Loss(Enum):
    CONSUMED='consumed'
    DECAY='decay'
    DESTROYED='destroyed'
    SPILLED='spilled'


@dataclass(frozen=True)
class Resource:
    id:int
    key:str
    unit:Unit
    quantum:str
    mass_g:int
    volume_ml:int


@dataclass(frozen=True)
class Container:
    id:int
    place:int
    controller:int
    max_mass_g:int
    max_volume_ml:int


@dataclass(frozen=True)
class Load:
    mass_g:int=0
    volume_ml:int=0

    def add(self,other):
        return Load(checked(self.mass_g+other.mass_g),checked(self.volume_ml+other.volume_ml))

    def sub(self,other):
        if self.mass_g<other.mass_g or self.volume_ml<other.volume_ml:
            raise MaterialError('insufficient stock')
        return Load(self.mass_g-other.mass_g,self.volume_ml-other.volume_ml)


@dataclass(frozen=True)
class Source:
    id:int
    resource:int
    place:int
    controller:int
    initial:int
    quality:int


@dataclass(frozen=True)
class Quantity:
    resource:int
    units:int


@dataclass(frozen=True)
class Recipe:
    id:int
    key:str
    inputs:tuple
    outputs:tuple
    loss_mass_g:int
    quality_ceiling:int

    def __post_init__(self):
        object.__setattr__(self,'inputs',tuple(self.inputs))
        object.__setattr__(self,'outputs',tuple(self.outputs))


@dataclass(frozen=True)
class Origin:
    type:str
    id:int
    transaction:TxId


@dataclass(frozen=True)
class Lot:
    id:int
    resource:int
    container:int
    units:int
    quality:int
    born_at:Instant
    created_at:Instant
    origin:Origin
    parent:int|None=None


@dataclass(frozen=True)
class Draw:
    lot:int
    units:int


@dataclass(frozen=True)
class Extract:
    source:int
    to:int
    new_lot:int
    units:int


@dataclass(frozen=True)
class Move:
    source:int
    to:int
    new_lot:int
    units:int


@dataclass(frozen=True)
class Consume:
    source:int
    units:int
    reason:Loss


@dataclass(frozen=True)
class Individualize:
    source:int
    new_lot:int
    item:int
    label:str
    owner:int
    maker:int|None=None

@dataclass(frozen=True)
class MoveItem:
    item:int
    to:int
    new_lot:int
    new_owner:int|None=None

@dataclass(frozen=True)
class DestroyItem:
    item:int
    reason:Loss

@dataclass(frozen=True)
class BrokenHold:
    id:int
    units:int

@dataclass(frozen=True)
class ForcedLoss:
    source:int
    units:int
    reason:Loss
    broken:tuple
    def __post_init__(self):object.__setattr__(self,'broken',tuple(self.broken))

@dataclass(frozen=True)
class Property:
    action:object

@dataclass(frozen=True)
class Produce:
    recipe:int
    container:int
    runs:int
    inputs:tuple
    outputs:tuple

    def __post_init__(self):
        object.__setattr__(self,'inputs',tuple(self.inputs))
        object.__setattr__(self,'outputs',tuple(self.outputs))


@dataclass(frozen=True)
class Transaction:
    id:TxId
    actor:int
    memo:str
    operations:tuple
    approvers:frozenset

    def __post_init__(self):
        object.__setattr__(self,'operations',tuple(self.operations))
        object.__setattr__(self,'approvers',frozenset(self.approvers))


@dataclass(frozen=True)
class JournalBatch:
    revision:int
    at:Instant
    transactions:tuple
    draws:tuple
    extraction:tuple
    created:tuple
    loss_mass_g:int
    joint:bool=False
    contract:bool=False


@dataclass(frozen=True)
class Basis:
    _instance:int
    revision:int


@dataclass(frozen=True)
class View:
    world:int
    at:Instant
    basis:Basis
    resources:tuple
    containers:tuple
    sources:tuple
    recipes:tuple
    lots:tuple
    reservations:tuple
    assets:tuple


@dataclass(frozen=True)
class Prepared:
    _basis:Basis
    batch:JournalBatch
    _remaining_lots:tuple
    _remaining_sources:tuple
    _loads:tuple
    _total_loss:int
    _holds:object
    _property:tuple


class Stage:
    def __init__(self):
        self.property={};self.draws=defaultdict(int);self.tx_draws=defaultdict(int)
        self.extraction=defaultdict(int)
        self.created={}
        self.outgoing=defaultdict(Load)
        self.incoming=defaultdict(Load)
        self.loss=0


class Store:
    def __init__(self,world):
        if not uint(world):
            raise MaterialError('invalid id')
        self.world=world
        self._instance=next(_instances);self._revision=0;self._at=Instant(0)
        self._resources={};self._containers={};self._sources={};self._recipes={}
        self._lots={};self._used_lots=set();self._used_tx=set();self._journal=[]
        self._initial_mass=0;self._lost_mass=0;self._holds=Book();self._property=prop.Book()

    @property
    def revision(self):return self._revision
    @property
    def at(self):return self._at
    @property
    def lost_mass(self):return self._lost_mass

    def basis(self):return Basis(self._instance,self.revision)
    def container_definitions(self):return (c for c,_ in self._containers.values())
    def source_definitions(self):return (s for s,_ in self._sources.values())
    def assets(self):return iter(self._property.rows.values())
    def has_transaction(self,id):return id in self._used_tx
    def snapshot(self):
        return View(self.world,self.at,self.basis(),tuple(sorted(self._resources.items())),
                    tuple(sorted(self._containers.items())),tuple(sorted(self._sources.items())),
                    tuple(sorted(self._recipes.items())),tuple(sorted(self._lots.items())),self._holds.snapshot(),self._property.assets())
    def resource_exists(self,id):return id in self._resources
    def container_definition(self,id):
        row=self._containers.get(id)
        return None if row is None else row[0]
    def asset(self,id):return self._property.asset(id)
    def owned(self,id):return self._property.owned(id)
    def held(self,id):return self._property.held(id)
    def item_for_lot(self,id):return self._property.item_for_lot(id)
    def reservation(self,id):return self._holds.get(id)
    def available(self,id):
        l=self.lot(id)
        return None if l is None else (0 if self.item_for_lot(id) is not None else l.units-self._holds.total(id))
    def lot(self,id):return self._lots.get(id)
    def load(self,id):return self._containers[id][1] if id in self._containers else None
    def reserve(self,id):return self._sources[id][1] if id in self._sources else None
    def journal(self):return tuple(self._journal)
    def _next_revision(self):return checked(self.revision+1,MAX)
    def _check_basis(self,basis):
        if type(basis) is not Basis or basis._instance!=self._instance:raise MaterialError('foreign basis')
        if basis.revision!=self.revision:raise MaterialError('stale basis')

    def _physical(self,id,units):
        r=self._resources.get(id)
        if r is None:raise MaterialError('unknown resource')
        return Load(checked(r.mass_g*units),checked(r.volume_ml*units))

    def register_resource(self,r):
        if type(r) is not Resource or not uint(r.id,1):raise MaterialError('invalid id')
        if not key(r.key) or type(r.unit) is not Unit or type(r.quantum) is not str or not r.quantum.strip() or len(r.quantum.encode())>32 or not uint(r.mass_g,1) or not uint(r.volume_ml,1):
            raise MaterialError('invalid definition')
        if r.id in self._resources or any(x.key==r.key for x in self._resources.values()):raise MaterialError('duplicate definition')
        rev=self._next_revision();self._resources[r.id]=r;self._revision=rev

    def register_container(self,c):
        if type(c) is not Container or any(not uint(x,1) for x in (c.id,c.place,c.controller)):raise MaterialError('invalid id')
        if not uint(c.max_mass_g,1,MAX128) or not uint(c.max_volume_ml,1,MAX128):raise MaterialError('invalid definition')
        if c.id in self._containers:raise MaterialError('duplicate definition')
        rev=self._next_revision();self._containers[c.id]=(c,Load());self._revision=rev

    def register_source(self,s):
        if type(s) is not Source or any(not uint(x,1) for x in (s.id,s.resource,s.place,s.controller)):raise MaterialError('invalid id')
        if not uint(s.initial,1) or not uint(s.quality,0,10000):raise MaterialError('invalid definition')
        if s.id in self._sources:raise MaterialError('duplicate definition')
        initial=checked(self._initial_mass+self._physical(s.resource,s.initial).mass_g)
        rev=self._next_revision();self._sources[s.id]=(s,s.initial);self._initial_mass=initial;self._revision=rev

    def _recipe_mass(self,items):
        if not items:raise MaterialError('invalid definition')
        seen=set();mass=0
        for q in items:
            if type(q) is not Quantity or not uint(q.resource,1) or not uint(q.units,1) or q.resource in seen:raise MaterialError('invalid definition')
            seen.add(q.resource);mass=checked(mass+self._physical(q.resource,q.units).mass_g)
        return mass

    def register_recipe(self,r):
        if type(r) is not Recipe or not uint(r.id,1):raise MaterialError('invalid id')
        if not key(r.key) or not uint(r.quality_ceiling,0,10000) or not uint(r.loss_mass_g,0,MAX128):raise MaterialError('invalid definition')
        if r.id in self._recipes or any(x.key==r.key for x in self._recipes.values()):raise MaterialError('duplicate definition')
        if self._recipe_mass(r.inputs)!=checked(self._recipe_mass(r.outputs)+r.loss_mass_g):raise MaterialError('mass mismatch')
        rev=self._next_revision();self._recipes[r.id]=r;self._revision=rev

    def _approve(self,id,tx):
        if not uint(id,1) or id not in self._containers:raise MaterialError('unknown container')
        c=self._containers[id][0]
        if c.controller not in tx.approvers:raise MaterialError('unauthorized')
        return c

    def _draw(self,stage,id,n):
        if self.item_for_lot(id) is not None:raise MaterialError("physical item required operation")
        return self._draw_raw(stage,id,n)

    def _draw_raw(self,stage,id,n):
        if not uint(n,1):raise MaterialError('zero or invalid amount')
        if not uint(id,1) or id not in self._lots:raise MaterialError('unknown lot')
        l=self._lots[id]
        if n>l.units:raise MaterialError('insufficient stock')
        stage.draws[id]=checked(stage.draws[id]+n,MAX);stage.tx_draws[id]+=n
        stage.outgoing[l.container]=stage.outgoing[l.container].add(self._physical(l.resource,n))
        return l

    def _create(self,stage,l):
        if not uint(l.id,1):raise MaterialError('invalid id')
        if not uint(l.units,1):raise MaterialError('zero or invalid amount')
        if l.id in self._used_lots or l.id in stage.created:raise MaterialError('duplicate lot')
        stage.incoming[l.container]=stage.incoming[l.container].add(self._physical(l.resource,l.units))
        stage.created[l.id]=l

    def _operation(self,stage,tx,at,op):
        if type(op) is Extract:
            if not uint(op.units,1):raise MaterialError('zero or invalid amount')
            if not uint(op.source,1) or op.source not in self._sources:raise MaterialError('unknown source')
            s,remaining=self._sources[op.source];c=self._approve(op.to,tx)
            if s.controller not in tx.approvers:raise MaterialError('unauthorized')
            if s.place!=c.place:raise MaterialError('wrong location')
            if op.units>remaining:raise MaterialError('insufficient reserve')
            stage.extraction[op.source]=checked(stage.extraction[op.source]+op.units,MAX)
            self._create(stage,Lot(op.new_lot,s.resource,op.to,op.units,s.quality,at,at,Origin('source',s.id,tx.id)))
        elif type(op) is Move:
            l=self._draw(stage,op.source,op.units);a=self._approve(l.container,tx);b=self._approve(op.to,tx)
            if a.id==b.id:raise MaterialError('same container')
            if a.place!=b.place:raise MaterialError('wrong location')
            self._create(stage,replace(l,id=op.new_lot,container=op.to,units=op.units,created_at=at,parent=l.id))
        elif type(op) is Consume:
            if type(op.reason) is not Loss:raise MaterialError('invalid transaction')
            l=self._draw(stage,op.source,op.units);self._approve(l.container,tx)
            stage.loss=checked(stage.loss+self._physical(l.resource,op.units).mass_g)
        elif type(op) is Property:
            self._property.legal(stage.property,at,op.action,tx.approvers)
        elif type(op) is Individualize:
            if not uint(op.item,1) or not prop.label_ok(op.label) or (op.maker is not None and not uint(op.maker,1)):raise MaterialError('invalid property')
            l=self._draw(stage,op.source,1);c=self._approve(l.container,tx)
            if self._resources[l.resource].unit is not Unit.COUNT:raise MaterialError('invalid property')
            prop.require(tx.approvers,op.owner)
            self._create(stage,replace(l,id=op.new_lot,units=1,created_at=at,parent=l.id))
            self._property.insert(stage.property,prop.Asset(prop.AssetId.item(op.item),prop.AssetKind.ITEM,op.label,
                prop.Title(op.owner,c.controller),prop.ItemData(op.new_lot,op.maker),at))
        elif type(op) is MoveItem:
            row=self._property.active(prop.AssetId.item(op.item));data=row.item
            l=self._draw_raw(stage,data.lot,1);a=self._approve(l.container,tx);b=self._approve(op.to,tx)
            prop.require(tx.approvers,row.title.owner)
            if a.id==b.id:raise MaterialError('same container')
            if a.place!=b.place:raise MaterialError('wrong location')
            if op.new_owner is not None:row=self._property.transfer(row,op.new_owner,tx.approvers)
            self._create(stage,replace(l,id=op.new_lot,container=op.to,units=1,created_at=at,parent=l.id))
            self._property.stage(stage.property,replace(row,item=replace(data,lot=op.new_lot),title=replace(row.title,holder=b.controller)))
        elif type(op) is DestroyItem:
            if type(op.reason) is not Loss:raise MaterialError('invalid transaction')
            row=self._property.active(prop.AssetId.item(op.item));l=self._draw_raw(stage,row.item.lot,1);self._approve(l.container,tx)
            stage.loss=checked(stage.loss+self._physical(l.resource,1).mass_g)
            self._property.stage(stage.property,replace(row,retired=prop.Retirement(at,op.reason)))
        elif type(op) is Produce:
            if not uint(op.runs,1):raise MaterialError('zero or invalid amount')
            self._approve(op.container,tx)
            if not uint(op.recipe,1) or op.recipe not in self._recipes:raise MaterialError('unknown recipe')
            r=self._recipes[op.recipe]
            if len(op.outputs)!=len(r.outputs):raise MaterialError('recipe mismatch')
            actual=defaultdict(int);quality=r.quality_ceiling
            for d in op.inputs:
                if type(d) is not Draw:raise MaterialError('recipe mismatch')
                l=self._draw(stage,d.lot,d.units)
                if l.container!=op.container:raise MaterialError('wrong location')
                actual[l.resource]=checked(actual[l.resource]+d.units,MAX);quality=min(quality,l.quality)
            expected={q.resource:checked(q.units*op.runs,MAX) for q in r.inputs}
            if actual!=expected:raise MaterialError('recipe mismatch')
            for id,q in zip(op.outputs,r.outputs):
                self._create(stage,Lot(id,q.resource,op.container,checked(q.units*op.runs,MAX),quality,at,at,Origin('recipe',r.id,tx.id)))
            stage.loss=checked(stage.loss+checked(r.loss_mass_g*op.runs))
        else:
            raise MaterialError('invalid transaction')

    @staticmethod
    def _tx_id(tx):
        if type(tx) is not Transaction or type(tx.id) is not TxId or not uint(tx.id.source,1) or not uint(tx.id.serial,1):raise MaterialError('invalid id')
        return tx.id

    def prepare(self,basis,at,transactions):
        self._check_basis(basis)
        if type(at) is not Instant or at<self.at:raise MaterialError('past')
        txs=tuple(sorted(transactions,key=self._tx_id))
        if not txs:raise MaterialError('empty batch')
        seen=set();stage=Stage();hs=HoldStage()
        for tx in txs:
            if type(tx.memo) is not str or not tx.memo.strip() or len(tx.memo.encode())>256 or not tx.operations or not uint(tx.actor,1) or any(not uint(x,1) for x in tx.approvers):raise MaterialError('invalid transaction')
            if tx.id in self._used_tx or tx.id in seen:raise MaterialError('duplicate transaction')
            seen.add(tx.id)
            stage.tx_draws.clear();claims=defaultdict(int)
            try:
                for op in tx.operations:
                    if type(op) is ForcedLoss:
                        if type(op.reason) is not Loss or op.reason is Loss.CONSUMED:raise MaterialError('invalid transaction')
                        l=self._draw(stage,op.source,op.units);self._approve(l.container,tx)
                        total=0;unique=set()
                        for b in op.broken:
                            if type(b) is not BrokenHold or not uint(b.id,1) or b.id in unique:raise MaterialError('invalid transaction')
                            unique.add(b.id)
                            r=self._holds.get(b.id)
                            if r is None:raise HoldError('unknown reservation')
                            if r.target!=op.source:raise HoldError('unmatched claim')
                            self._holds.reduce(hs,b.id,b.units,True)
                            total=checked(total+b.units,MAX);claims[op.source]+=b.units
                        if total>op.units:raise HoldError('unmatched claim')
                        stage.loss=checked(stage.loss+self._physical(l.resource,op.units).mass_g)
                    elif type(op) is Hold:
                        if uint(op.target,1) and self.item_for_lot(op.target) is not None:raise MaterialError("physical item required operation")
                        l=self.lot(op.target) if uint(op.target,1) else None
                        if l is None:raise MaterialError('unknown lot')
                        self._approve(l.container,tx);self._holds.hold(hs,op.id,op.target,op.amount,at)
                    elif type(op) in (Release,Claim):
                        r=self._holds.get(op.id) if uint(op.id,1) else None
                        if r is None:raise HoldError('unknown reservation')
                        self._approve(self.lot(r.target).container,tx)
                        self._holds.reduce(hs,op.id,op.amount,type(op) is Claim)
                        if type(op) is Claim:claims[r.target]+=op.amount
                    else:self._operation(stage,tx,at,op)
            except (HoldError,prop.PropertyError) as e:raise MaterialError(str(e)) from e
            if any(n>stage.tx_draws[k] for k,n in claims.items()):raise MaterialError('unmatched claim')
        remaining_lots={}
        for id,n in sorted(stage.draws.items()):
            if n>self._lots[id].units:raise MaterialError('insufficient stock')
            remaining_lots[id]=self._lots[id].units-n
        try:holds=self._holds.finish(hs,stage.draws,lambda k:self.lot(k).units if self.lot(k) else None)
        except HoldError as e:raise MaterialError(str(e)) from e
        remaining_sources={}
        for id,n in sorted(stage.extraction.items()):
            if n>self.reserve(id):raise MaterialError('insufficient reserve')
            remaining_sources[id]=self.reserve(id)-n
        loads={}
        for id in sorted(stage.outgoing.keys()|stage.incoming.keys()):
            c,old=self._containers[id]
            l=old.sub(stage.outgoing.get(id,Load())).add(stage.incoming.get(id,Load()))
            if l.mass_g>c.max_mass_g or l.volume_ml>c.max_volume_ml:raise MaterialError('capacity')
            loads[id]=l
        total_loss=checked(self.lost_mass+stage.loss)
        batch=JournalBatch(self._next_revision(),at,txs,tuple(sorted(stage.draws.items())),
                           tuple(sorted(stage.extraction.items())),tuple(stage.created[id] for id in sorted(stage.created)),stage.loss)
        return Prepared(basis,batch,tuple(remaining_lots.items()),tuple(remaining_sources.items()),tuple(loads.items()),total_loss,holds,tuple(sorted(stage.property.items())))

    def _validate_prepared(self,p):
        if type(p) is not Prepared:raise MaterialError('invalid prepared')
        self._check_basis(p._basis)
    def commit(self,p):
        self._validate_prepared(p)
        return self._apply_prepared(p)

    def _apply_prepared(self,p):return self._apply_state(p,True)

    def _apply_state(self,p,record):
        self._holds.apply(p._holds);self._property.apply(p._property)
        for id,n in p._remaining_lots:
            if n==0:del self._lots[id]
            else:self._lots[id]=replace(self._lots[id],units=n)
        for id,n in p._remaining_sources:self._sources[id]=(self._sources[id][0],n)
        for id,l in p._loads:self._containers[id]=(self._containers[id][0],l)
        for l in p.batch.created:self._used_lots.add(l.id);self._lots[l.id]=l
        for tx in p.batch.transactions:self._used_tx.add(tx.id)
        self._lost_mass=p._total_loss;self._revision=p.batch.revision;self._at=p.batch.at
        if record:self._journal.append(p.batch)
        return self.revision

    def execute(self,basis,at,txs):return self.commit(self.prepare(basis,at,txs))

    def audit(self):
        r=Store(self.world)
        for resource in self._resources.values():r.register_resource(resource)
        for c,_ in self._containers.values():r.register_container(c)
        for s,_ in self._sources.values():r.register_source(s)
        for recipe in self._recipes.values():r.register_recipe(recipe)
        last=0
        for old in self._journal:
            if not last<old.revision<=self.revision:raise MaterialError('invariant')
            try:p=r.prepare(r.basis(),old.at,old.transactions)
            except MaterialError as exc:raise MaterialError('invariant') from exc
            if replace(p.batch,revision=old.revision,joint=old.joint,contract=old.contract)!=old:raise MaterialError('invariant')
            r._validate_prepared(p);r._apply_state(p,False);last=old.revision
        if (r._lots!=self._lots or r._sources!=self._sources or r._containers!=self._containers or
            r._holds!=self._holds or r._property!=self._property or r._used_lots!=self._used_lots or r._used_tx!=self._used_tx or r.lost_mass!=self.lost_mass or
            r._initial_mass!=self._initial_mass or r.revision!=self.revision or r.at!=self.at):raise MaterialError('invariant')
        try:
            self._holds.audit(lambda id:self.lot(id).units if self.lot(id) is not None else None)
            self._property.audit()
        except (HoldError,prop.PropertyError) as exc:raise MaterialError('material/property invariant') from exc
        for row in self.assets():
            if row.item is None:continue
            lot=self.lot(row.item.lot)
            if row.retired is not None:
                if lot is not None:raise MaterialError('retired item retains backing')
            elif lot is None or lot.units!=1 or self._resources[lot.resource].unit is not Unit.COUNT or self.container_definition(lot.container).controller!=row.title.holder or self._holds.total(lot.id)!=0:
                raise MaterialError('item backing invariant')
        mass=self._lost_mass;loads=defaultdict(Load)
        for s,n in self._sources.values():mass=checked(mass+self._physical(s.resource,n).mass_g)
        for l in self._lots.values():
            p=self._physical(l.resource,l.units);mass=checked(mass+p.mass_g);loads[l.container]=loads[l.container].add(p)
        if mass!=self._initial_mass:raise MaterialError('invariant')
        for id,(c,l) in self._containers.items():
            if loads[id]!=l or l.mass_g>c.max_mass_g or l.volume_ml>c.max_volume_ml:raise MaterialError('invariant')
