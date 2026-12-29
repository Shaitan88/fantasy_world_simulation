"""Paired money/material commit for trusted single-writer Python reference.
Rust uses exclusive borrows; Python caller must serialize all writes.
"""
from dataclasses import dataclass, replace
import ledger as l
import materials as m
from holds import Claim
from entities import MAX

class ExchangeError(ValueError):pass

@dataclass(frozen=True)
class Prepared:
    _money:l.Prepared
    _goods:m.Prepared

@dataclass(frozen=True)
class Receipt:
    at:object
    ids:tuple
    money_revision:int
    material_revision:int

def prepare(money,goods,money_basis,material_basis,at,payments,transfers):
    if money.world!=goods.world:raise ExchangeError('world mismatch')
    payments=tuple(payments);transfers=tuple(transfers)
    left={l.Ledger._id(a):a.tx.actor for a in payments}
    right={m.Store._tx_id(a):a.actor for a in transfers}
    if not left or len(left)!=len(payments) or len(right)!=len(transfers) or left!=right:raise ExchangeError('pair mismatch')
    p=money.prepare(money_basis,at,payments)
    q=goods.prepare(material_basis,at,transfers)
    return Prepared(replace(p,batch=replace(p.batch,joint=True)),replace(q,batch=replace(q.batch,joint=True)))

def commit(money,goods,p):
    if type(p) is not Prepared:raise ExchangeError('invalid prepared')
    if money.world!=goods.world:raise ExchangeError('world mismatch')
    money._validate_prepared(p._money);goods._validate_prepared(p._goods)
    receipt=Receipt(p._money.batch.at,tuple(e.authorization.tx.id for e in p._money.batch.entries),p._money.batch.revision,p._goods.batch.revision)
    money._apply_prepared(p._money);goods._apply_prepared(p._goods)
    return receipt

def audit_links(money,goods):
    if money.world!=goods.world:raise ExchangeError('world mismatch')
    from itertools import zip_longest
    left=(b for b in money.journal() if b.joint)
    right=(b for b in goods.journal() if b.joint)
    for a,b in zip_longest(left,right):
        if a is None or b is None or a.at!=b.at or len(a.entries)!=len(b.transactions) or any((e.authorization.tx.id,e.authorization.tx.actor)!=(t.id,t.actor) for e,t in zip(a.entries,b.transactions)):raise ExchangeError('pair mismatch')

@dataclass(frozen=True)
class Trade:
    id:l.TxId
    actor:int
    memo:str
    buyer:int
    seller:int
    lot:int
    destination:int
    new_lot:int
    units:int
    unit_price:int
    approvers:frozenset
    money_hold:int|None=None
    goods_hold:int|None=None

    def __post_init__(self):object.__setattr__(self,'approvers',frozenset(self.approvers))
    def intents(self):
        if not l.uint(self.units,1) or not l.uint(self.unit_price,1):raise ExchangeError('invalid trade')
        amount=self.units*self.unit_price
        if amount>MAX:raise ExchangeError('overflow')
        legs=[];ops=[]
        if self.money_hold is not None:legs.append(Claim(self.money_hold,amount))
        if self.goods_hold is not None:ops.append(Claim(self.goods_hold,self.units))
        legs.append(l.Transfer(self.buyer,self.seller,amount))
        ops.append(m.Move(self.lot,self.destination,self.new_lot,self.units))
        return (l.Authorized(l.Transaction(self.id,l.Reason.TRADE,self.memo,self.actor,tuple(legs)),self.approvers),
                m.Transaction(self.id,self.actor,self.memo,tuple(ops),self.approvers))

@dataclass(frozen=True)
class ItemSale:
    id:l.TxId
    actor:int
    memo:str
    buyer:int
    seller:int
    item:int
    price:int
    approvers:frozenset
    delivery:tuple|None=None
    money_hold:int|None=None

    def __post_init__(self):
        object.__setattr__(self,'approvers',frozenset(self.approvers))
        if self.delivery is not None:object.__setattr__(self,'delivery',tuple(self.delivery))

    def prepare(self,money,goods,money_basis,material_basis,at):
        import property as p
        if money.world!=goods.world:raise ExchangeError('world mismatch')
        if not l.uint(self.price,1):raise ExchangeError('invalid trade')
        buyer=money.account_definition(self.buyer);seller=money.account_definition(self.seller)
        if buyer is None or seller is None:raise l.LedgerError('unknown account')
        row=goods.asset(p.AssetId.item(self.item))
        if row is None or row.retired is not None or row.title.owner!=seller.owner or buyer.owner==seller.owner:raise ExchangeError('title mismatch')
        legs=[]
        if self.money_hold is not None:legs.append(Claim(self.money_hold,self.price))
        legs.append(l.Transfer(self.buyer,self.seller,self.price))
        if self.delivery is None:op=m.Property(p.Transfer(row.id,buyer.owner))
        else:
            to,new_lot=self.delivery
            op=m.MoveItem(self.item,to,new_lot,buyer.owner)
        a=l.Authorized(l.Transaction(self.id,l.Reason.TRADE,self.memo,self.actor,tuple(legs)),self.approvers)
        b=m.Transaction(self.id,self.actor,self.memo,(op,),self.approvers)
        return prepare(money,goods,money_basis,material_basis,at,[a],[b])
