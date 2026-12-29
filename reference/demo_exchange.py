"""Executable example, not a native acceptance suite."""
from dataclasses import replace
import ledger as l
import materials as m
from holds import Hold, Release, Claim
from exchange import Trade, prepare, commit, audit_links, ExchangeError
from simtime import Instant

def example():
    money=l.Ledger(1);goods=m.Store(1)
    money.register_currency(l.Currency(1,'silver',0,1))
    for a in (l.Account(1,1,1,1),l.Account(2,1,2,2)):money.open_account(a)
    goods.register_resource(m.Resource(1,'grain',m.Unit.MASS,'kg',1000,1500))
    goods.register_source(m.Source(1,1,10,2,100,9000))
    for c in (m.Container(1,10,2,100000,150000),m.Container(2,10,1,100000,150000),m.Container(3,10,1,1000,1500)):goods.register_container(c)
    def mt(i,legs,people={1}):return l.Authorized(l.Transaction(l.TxId(1,i),l.Reason.OTHER,f'money {i}',1,legs),people)
    def gt(i,ops,people={2}):return m.Transaction(l.TxId(1,i),1,f'goods {i}',ops,people)
    def pay(i,legs):return money.execute(money.basis(),Instant(i),[mt(i,legs)])
    def move(i,ops):return goods.execute(goods.basis(),Instant(i),[gt(i,ops)])
    def snapshot():return money.snapshot(),goods.snapshot(),money.journal(),goods.journal()
    def rejected(label,action):
        before=snapshot()
        try:action()
        except (l.LedgerError,m.MaterialError,ExchangeError) as e:print('Rejected',label+':',e)
        else:raise RuntimeError('invalid action accepted: '+label)
        assert before==snapshot()
    pay(1,[l.Issue(1,100)])
    move(1,[m.Extract(1,1,1,20)])
    # Reserve both sides atomically, each domain uses its own ID namespace.
    p=prepare(money,goods,money.basis(),goods.basis(),Instant(2),
              [mt(2,[Hold(1,1,60)])],[gt(2,[Hold(1,1,12)])])
    commit(money,goods,p)
    print('Reserved: money total/free',money.balance(1),money.available(1),'grain total/free',goods.lot(1).units,goods.available(1))
    rejected('ordinary payment against reserve',lambda:pay(3,[l.Transfer(1,2,41)]))
    rejected('ordinary consumption against reserve',lambda:move(3,[m.Consume(1,9,m.Loss.CONSUMED)]))
    rejected('unmatched claim',lambda:pay(3,[Claim(1,1)]))
    rejected('release immediately reused',lambda:pay(3,[Release(1,50),l.Transfer(1,2,80)]))
    rejected('new reserve immediately claimed',lambda:pay(3,[Hold(1,2,10),Claim(2,10),l.Transfer(1,2,10)]))
    trade=Trade(l.TxId(1,3),1,'six kg grain',1,2,1,2,2,6,5,{1,2},1,1)
    def stage(t):
        a,b=t.intents()
        return prepare(money,goods,money.basis(),goods.basis(),Instant(3),[a],[b])
    rejected('capacity',lambda:stage(replace(trade,destination=3)))
    rejected('money shortage',lambda:stage(replace(trade,unit_price=20,money_hold=None)))
    rejected('reservation overdraw',lambda:stage(replace(trade,unit_price=11)))
    # Force the prepared pair stale by changing only the material revision.
    p=stage(trade);move(3,[Release(1,1)])
    rejected('stale material owner',lambda:commit(money,goods,p))
    # Trade gets a fresh ID because material transaction 3 is now committed.
    trade=replace(trade,id=l.TxId(1,4))
    a,b=trade.intents()
    p=prepare(money,goods,money.basis(),goods.basis(),Instant(4),[a],[b])
    receipt=commit(money,goods,p)
    print('Trade:',receipt)
    print('After trade: money buyer/seller/free',money.balance(1),money.balance(2),money.available(1),
          'grain seller/buyer/free',goods.lot(1).units,goods.lot(2).units,goods.available(1))
    assert (money.balance(1),money.balance(2),money.available(1))==(70,30,40)
    assert (goods.lot(1).units,goods.lot(2).units,goods.available(1))==(14,6,9)
    pay(5,[Release(1,30)])
    move(5,[Release(1,5)])
    rejected('reuse closed reservation ID',lambda:pay(6,[Hold(1,1,1)]))
    money.audit();goods.audit();audit_links(money,goods)
    print('Closed holds: money free',money.available(1),'grain free',goods.available(1))
    print('Audits: money, materials, joint links OK; total supply',money.supply(1),'kg stock',sum(lot.units for _,lot in goods.snapshot().lots))

if __name__=='__main__':example()
