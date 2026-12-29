"""Legal titles and unique item metadata, committed by material Store."""
from dataclasses import dataclass, replace
from enum import Enum
from collections import defaultdict
from entities import MAX

class PropertyError(ValueError):pass
def valid_id(n):return type(n) is int and 0<n<=MAX
def label_ok(s):return type(s) is str and bool(s.strip()) and len(s.encode())<=128
def require(approvers,e):
    if not valid_id(e) or e not in approvers:raise PropertyError('unauthorized property action')

class AssetKind(Enum):
    ITEM='item';LAND='land';BUILDING='building';ENTERPRISE='enterprise';OTHER='other'

@dataclass(frozen=True,order=True)
class AssetId:
    # Rust enum order: Item, Registered.
    kind:int
    id:int
    @staticmethod
    def item(n):return AssetId(0,n)
    @staticmethod
    def registered(n):return AssetId(1,n)

@dataclass(frozen=True)
class Title:
    owner:int
    holder:int
    user:int|None=None
    lien:int|None=None

@dataclass(frozen=True)
class ItemData:
    lot:int
    maker:int|None
    condition:int=10000

@dataclass(frozen=True)
class Retirement:
    at:object
    reason:object

@dataclass(frozen=True)
class Asset:
    id:AssetId
    kind:AssetKind
    label:str
    title:Title
    item:ItemData|None
    created_at:object
    retired:Retirement|None=None

@dataclass(frozen=True)
class Register:
    entity:int
    kind:AssetKind
    label:str
    owner:int
    holder:int
@dataclass(frozen=True)
class Transfer:
    asset:AssetId
    to:int
@dataclass(frozen=True)
class ChangeHolder:
    asset:AssetId
    to:int
@dataclass(frozen=True)
class GrantUse:
    asset:AssetId
    user:int
@dataclass(frozen=True)
class RevokeUse:
    asset:AssetId
@dataclass(frozen=True)
class PlaceLien:
    asset:AssetId
    creditor:int
@dataclass(frozen=True)
class ReleaseLien:
    asset:AssetId
@dataclass(frozen=True)
class Wear:
    item:int
    amount:int

class Book:
    def __init__(self):
        self.rows={};self.backing={};self.owners={};self.holders={}
    def asset(self,id):return self.rows.get(id)
    def item_for_lot(self,lot):return self.backing.get(lot)
    def assets(self):return tuple(self.rows[k] for k in sorted(self.rows))
    def owned(self,id):return tuple(sorted(self.owners.get(id,())))
    def held(self,id):return tuple(sorted(self.holders.get(id,())))
    def active(self,id):
        if type(id) is not AssetId or type(id.kind) is not int or id.kind not in (0,1) or not valid_id(id.id):raise PropertyError('invalid property id')
        row=self.asset(id)
        if row is None:raise PropertyError('unknown property')
        if row.retired is not None:raise PropertyError('retired property')
        return row
    @staticmethod
    def stage(st,row):
        if row.id in st:raise PropertyError('property conflict')
        st[row.id]=row
    def insert(self,st,row):
        if row.id in self.rows:raise PropertyError('duplicate property')
        self.stage(st,row)
    @staticmethod
    def transfer(row,to,approvers):
        require(approvers,row.title.owner);require(approvers,to)
        if row.title.owner==to:raise PropertyError('no change')
        if row.title.lien is not None:raise PropertyError('encumbered')
        return replace(row,title=replace(row.title,owner=to))
    def legal(self,st,at,op,approvers):
        if type(op) is Register:
            if not valid_id(op.entity) or type(op.kind) is not AssetKind or op.kind is AssetKind.ITEM or not label_ok(op.label):raise PropertyError('invalid property')
            require(approvers,op.owner);require(approvers,op.holder)
            self.insert(st,Asset(AssetId.registered(op.entity),op.kind,op.label,Title(op.owner,op.holder),None,at));return
        if type(op) not in (Transfer,ChangeHolder,GrantUse,RevokeUse,PlaceLien,ReleaseLien,Wear):raise PropertyError('invalid property operation')
        row=self.active(AssetId.item(op.item) if type(op) is Wear else op.asset);t=row.title
        if type(op) is Transfer:row=self.transfer(row,op.to,approvers)
        elif type(op) is ChangeHolder:
            if row.item is not None:raise PropertyError('physical item required operation')
            for e in (t.owner,t.holder,op.to):require(approvers,e)
            if t.holder==op.to:raise PropertyError('no change')
            row=replace(row,title=replace(t,holder=op.to))
        elif type(op) is GrantUse:
            require(approvers,t.owner);require(approvers,op.user)
            if t.user==op.user:raise PropertyError('no change')
            if t.user is not None:raise PropertyError('property conflict')
            row=replace(row,title=replace(t,user=op.user))
        elif type(op) is RevokeUse:
            require(approvers,t.owner)
            if t.user is None:raise PropertyError('no change')
            row=replace(row,title=replace(t,user=None))
        elif type(op) is PlaceLien:
            require(approvers,t.owner);require(approvers,op.creditor)
            if op.creditor==t.owner:raise PropertyError('invalid property')
            if t.lien is not None:raise PropertyError('encumbered')
            row=replace(row,title=replace(t,lien=op.creditor))
        elif type(op) is ReleaseLien:
            if t.lien is None:raise PropertyError('no change')
            require(approvers,t.lien);row=replace(row,title=replace(t,lien=None))
        elif type(op) is Wear:
            if t.holder not in approvers and t.user not in approvers:raise PropertyError('unauthorized property action')
            if row.item is None or type(op.amount) is not int or not 0<op.amount<=row.item.condition:raise PropertyError('invalid condition')
            row=replace(row,item=replace(row.item,condition=row.item.condition-op.amount))
        self.stage(st,row)
    @staticmethod
    def _remove(index,k,id):
        index[k].remove(id)
        if not index[k]:del index[k]
    def apply(self,changes):
        for id,row in changes:
            old=self.rows.get(id)
            if old is not None and old.retired is None:
                self._remove(self.owners,old.title.owner,id);self._remove(self.holders,old.title.holder,id)
                if old.item is not None:del self.backing[old.item.lot]
            if row.retired is None:
                self.owners.setdefault(row.title.owner,set()).add(id);self.holders.setdefault(row.title.holder,set()).add(id)
                if row.item is not None:
                    assert row.item.lot not in self.backing;self.backing[row.item.lot]=id.id
            self.rows[id]=row
    def audit(self):
        owners=defaultdict(set);holders=defaultdict(set);backing={}
        for id,r in self.rows.items():
            if id!=r.id or not label_ok(r.label):raise PropertyError('property invariant')
            if id.kind==0:
                if r.kind is not AssetKind.ITEM or r.item is None or not valid_id(id.id) or not valid_id(r.item.lot) or not 0<=r.item.condition<=10000:raise PropertyError('property invariant')
            elif id.kind!=1 or r.kind is AssetKind.ITEM or r.item is not None or r.retired is not None:raise PropertyError('property invariant')
            if r.retired is None:
                owners[r.title.owner].add(id);holders[r.title.holder].add(id)
                if r.item is not None:
                    if r.item.lot in backing:raise PropertyError('property invariant')
                    backing[r.item.lot]=id.id
        if owners!=self.owners or holders!=self.holders or backing!=self.backing:raise PropertyError('property invariant')
    def __eq__(self,other):return type(other) is Book and (self.rows,self.backing,self.owners,self.holders)==(other.rows,other.backing,other.owners,other.holders)
