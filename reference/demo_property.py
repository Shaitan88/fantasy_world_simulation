"""Unique-item / title example. Not a complete acceptance suite."""
from dataclasses import replace
import ledger as l
import materials as m
import property as p
from holds import Hold
from exchange import ItemSale,commit,audit_links,ExchangeError
from simtime import Instant

def example():
    money=l.Ledger(1);goods=m.Store(1)
    money.register_currency(l.Currency(1,'silver',0,1))
    for n in (1,2,3):money.open_account(l.Account(n,1,n,n))
    # Three physical blades at 2 kg each, from a declared finite source.
    # This represents an opening stock abstraction, not blade metallurgy.
    goods.register_resource(m.Resource(1,'blade',m.Unit.COUNT,'piece',2000,1200))
    goods.register_source(m.Source(1,1,10,2,3,8500))
    for c in [m.Container(1,10,2,10000,10000),m.Container(2,10,1,10000,10000),
              m.Container(3,10,3,10000,10000),m.Container(4,10,1,1000,1000)]:goods.register_container(c)
    money.execute(money.basis(),Instant(1),[l.Authorized(l.Transaction(l.TxId(1,1),l.Reason.ISSUE,'opening money',1,(l.Issue(1,100),)),{1})])
    def op(i,ops,people):
        return goods.execute(goods.basis(),Instant(i),[m.Transaction(l.TxId(1,i),1,f'property demo {i}',tuple(ops),people)])
    def snapshot():return money.snapshot(),goods.snapshot(),money.journal(),goods.journal()
    def reject(label,fn):
        before=snapshot()
        try:fn()
        except (l.LedgerError,m.MaterialError,ExchangeError) as e:print('Rejected',label+':',e)
        else:raise RuntimeError('invalid action accepted: '+label)
        assert before==snapshot()
    op(1,[m.Extract(1,1,1,3)],{2})
    op(2,[m.Individualize(1,2,1,'Сумеречный клинок',2,2)],{2})
    asset=p.AssetId.item(1);land=p.AssetId.registered(40)
    print('Individualized:',goods.asset(asset).label,'owner/holder',goods.asset(asset).title.owner,goods.asset(asset).title.holder,'ordinary stock',goods.lot(1).units)
    reject('generic consumption',lambda:op(3,[m.Consume(2,1,m.Loss.CONSUMED)],{2}))
    reject('generic move',lambda:op(3,[m.Move(2,3,3,1)],{2,3}))
    reject('generic reserve',lambda:op(3,[Hold(2,1,1)],{2}))
    reject('duplicate item ID',lambda:op(3,[m.Individualize(1,3,1,'copy',2)],{2}))
    op(3,[m.Property(p.Register(40,p.AssetKind.LAND,'Ashfield',2,3))],{2,3})
    op(4,[m.Property(p.GrantUse(land,1))],{1,2})
    op(5,[m.Property(p.GrantUse(asset,3))],{2,3})
    op(6,[m.Property(p.Wear(1,1200))],{3})
    op(7,[m.Property(p.PlaceLien(asset,3))],{2,3})
    sale=ItemSale(l.TxId(1,8),1,'purchase named blade',1,2,1,45,{1,2},(2,3))
    def stage(t,at):return t.prepare(money,goods,money.basis(),goods.basis(),Instant(at))
    reject('encumbered sale',lambda:stage(sale,8))
    reject('owner cannot release creditor lien',lambda:op(8,[m.Property(p.ReleaseLien(asset))],{2}))
    op(8,[m.Property(p.ReleaseLien(asset))],{3})
    reject('credit wrong account',lambda:stage(replace(sale,seller=3,id=l.TxId(1,9)),9))
    reject('insufficient money',lambda:stage(replace(sale,price=101,id=l.TxId(1,9)),9))
    reject('capacity',lambda:stage(replace(sale,delivery=(4,3),id=l.TxId(1,9)),9))
    reject('fake custody change',lambda:op(9,[m.Property(p.ChangeHolder(asset,3))],{2,3}))
    # Property change invalidates a prepared exchange, even without physical change.
    prepared=stage(replace(sale,id=l.TxId(1,9)),9)
    op(9,[m.Property(p.RevokeUse(asset))],{2})
    reject('stale property state',lambda:commit(money,goods,prepared))
    receipt=commit(money,goods,stage(replace(sale,id=l.TxId(1,10)),10))
    r=goods.asset(asset);assert (r.title.owner,r.title.holder,r.item.condition,r.item.lot)==(1,1,8800,3)
    assert (money.balance(1),money.balance(2))==(55,45)
    print('Sale',receipt,'owner/holder',r.title.owner,r.title.holder,'condition',r.item.condition,'buyer/seller cash',money.balance(1),money.balance(2))
    op(11,[m.Property(p.GrantUse(asset,3))],{1,3})
    op(12,[m.MoveItem(1,3,4)],{1,3})
    op(13,[m.Property(p.PlaceLien(asset,2))],{1,2})
    op(14,[m.Property(p.Transfer(land,3))],{2,3})
    print('Land owner/holder/user',goods.asset(land).title)
    print('Before loss: owner/holder/user/lien',goods.asset(asset).title)
    op(15,[m.DestroyItem(1,m.Loss.DESTROYED)],{3})
    r=goods.asset(asset)
    assert r.retired is not None and r.title.lien==2 and goods.lot(4) is None and asset not in goods.owned(1)
    reject('resurrect retired item',lambda:op(16,[m.Individualize(1,5,1,'same id',2)],{2}))
    reject('trade retired title',lambda:op(16,[m.Property(p.Transfer(asset,2))],{1,2}))
    op(16,[Hold(1,1,2)],{2})
    reject('unrecorded reserved loss',lambda:op(17,[m.ForcedLoss(1,1,m.Loss.DESTROYED,())],{2}))
    op(17,[m.ForcedLoss(1,1,m.Loss.DESTROYED,(m.BrokenHold(1,1),))],{2})
    print('Forced loss: reserve remaining',goods.reservation(1).units,'ordinary blades remaining',goods.lot(1).units)
    money.audit();goods.audit();audit_links(money,goods)
    print('Retired item:',r.retired,'historical title:',r.title)
    print('Material stock grams',sum(lot.units*dict(goods.snapshot().resources)[lot.resource].mass_g for _,lot in goods.snapshot().lots),'loss grams',goods.lost_mass,'supply',money.supply(1),'audits OK')
    assert goods.lost_mass==4000 and goods.lot(1).units==1 and goods.reservation(1).units==1
if __name__=='__main__':example()
