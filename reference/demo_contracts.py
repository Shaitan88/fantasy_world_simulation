"""Contract, loan, pledge and delivery example; not a native acceptance suite."""
from dataclasses import replace
import contracts as c
import ledger as l
import materials as m
import property as p
from holds import Hold
from simtime import Instant

def example():
    b=c.Book(1);money=l.Ledger(1);goods=m.Store(1)
    money.register_currency(l.Currency(1,'silver',0,2))
    for n in (1,2,3):money.open_account(l.Account(n,1,n,n))
    goods.register_resource(m.Resource(1,'grain',m.Unit.MASS,'kg',1000,1500))
    goods.register_source(m.Source(1,1,10,1,20,9000))
    for x in (m.Container(1,10,1,100000,100000),m.Container(2,10,2,100000,100000),
              m.Container(3,10,2,1000,1500)):goods.register_container(x)
    def mt(i,at,legs,people):
        money.execute(money.basis(),Instant(at),[l.Authorized(l.Transaction(l.TxId(2,i),l.Reason.OTHER,'money setup/event',1,legs),people)])
    def gt(i,at,ops,people):
        goods.execute(goods.basis(),Instant(at),[m.Transaction(l.TxId(2,i),1,'physical event',ops,people)])
    def command(i,action,people={1,2}):return c.Command(l.TxId(1,i),1,f'contract action {i}',people,action)
    def stage(i,at,action,people={1,2}):return c.prepare(b,money,goods,b.basis(),money.basis(),goods.basis(),Instant(at),command(i,action,people))
    def run(i,at,action,people={1,2}):return c.commit(b,money,goods,stage(i,at,action,people))
    def snapshot():return b.snapshot(),b.journal(),money.snapshot(),money.journal(),goods.snapshot(),goods.journal()
    def reject(label,fn):
        before=snapshot()
        try:fn()
        except (c.ContractError,l.LedgerError,m.MaterialError) as e:print('Rejected',label+':',e)
        else:raise RuntimeError('invalid action accepted: '+label)
        assert before==snapshot()
    mt(1,1,[l.Issue(1,10),l.Issue(2,100)],{2})
    gt(1,1,[m.Extract(1,1,1,20)],{1})
    land=p.AssetId.registered(40)
    gt(2,1,[m.Property(p.Register(40,p.AssetKind.LAND,'Ashfield',1,1))],{1})
    gt(3,1,[m.Property(p.PlaceLien(land,2))],{1,2})
    loan=c.OpenLoan(c.Agreement(1,1,2,'Loan'),c.Promise(1,1,2,c.MoneyTerms(1),66,Instant(8)),2,1,60)
    reject('unfunded loan',lambda:run(1,2,replace(loan,principal=101,promise=replace(loan.promise,amount=110))))
    run(1,2,loan)
    print('Loan: cash debtor/creditor',money.balance(1),money.balance(2),'debt',b.obligation(1).remaining,'supply',money.supply(1))
    reject('duplicate loan',lambda:run(2,2,loan))
    run(2,2,c.Open(c.Agreement(2,1,2,'Delivery and service promises'),(
        c.Promise(2,1,2,c.GoodsTerms(1,8000),10,Instant(10)),c.Promise(3,1,2,c.MoneyTerms(1),12,Instant(12)))))
    mt(2,3,[Hold(1,1,30)],{1});gt(4,3,[Hold(1,1,8)],{1})
    run(3,4,c.Attach(1,c.MoneyHold(1)))
    reject('double pledge',lambda:run(4,4,c.Attach(3,c.MoneyHold(1))))
    run(4,4,c.Attach(2,c.GoodsHold(1)))
    run(5,4,c.Attach(3,c.Lien(land)))
    reject('wrong recipient',lambda:run(6,5,c.Pay(1,1,3,1)))
    reject('overpayment',lambda:run(6,5,c.Pay(3,1,2,13)))
    reject('wrong obligation kind',lambda:run(6,5,c.Pay(2,1,2,1)))
    reject('early default',lambda:run(6,5,c.ObserveDeadline(1),{3}))
    reject('unapproved reschedule',lambda:run(6,5,c.Reschedule(1,Instant(20)),{1}))
    run(6,5,c.Pay(1,1,2,20,1),{1})
    print('First repayment: debt',b.obligation(1).remaining,'pledge',b.obligation(1).security.observed,'cash',money.balance(1))
    reject('wrong collateral',lambda:run(7,6,c.Pay(3,1,2,1,1),{1}))
    reject('delivery capacity',lambda:run(7,6,c.Deliver(2,1,3,2,5,1)))
    q=stage(7,7,c.Deliver(2,1,2,2,5,1))
    gt(5,7,[m.ForcedLoss(1,3,m.Loss.DESTROYED,(m.BrokenHold(1,3),))],{1})
    reject('stale prepared delivery',lambda:c.commit(b,money,goods,q))
    run(7,7,c.Inspect(2),{3})
    print('Broken pledge: debt',b.obligation(2).remaining,'pledge',b.obligation(2).security.observed,'loss observations',b.obligation(2).security_losses)
    run(8,8,c.Deliver(2,1,2,2,5,1))
    run(9,9,c.Pay(1,1,2,10,1),{1})
    assert b.obligation(1).late_count==1 and b.obligation(1).remaining==36
    run(10,10,c.Reschedule(1,Instant(15)))
    gt(6,11,[m.Property(p.ReleaseLien(land))],{2})
    run(11,11,c.Inspect(3),{3})
    run(12,12,c.Deliver(2,1,2,3,5))
    print('Goods fulfilled:',b.obligation(2).paid,'late count',b.obligation(2).late_count,'security losses',b.obligation(2).security_losses)
    run(13,16,c.SetUncollectible(1,True),{2})
    print('Loan after second deadline: status',b.obligation(1).status(Instant(16)).value,'debt',b.obligation(1).remaining,'late count',b.obligation(1).late_count)
    run(14,16,c.Waive(1,6),{2})
    run(15,17,c.Pay(1,1,2,30),{1})
    run(16,17,c.Detach(1),{2})
    run(17,17,c.SetUncollectible(3,True),{2})
    reject('repayment after closure',lambda:run(18,18,c.Pay(1,1,2,1),{1}))
    assert (b.obligation(1).paid,b.obligation(1).waived,b.obligation(1).remaining)==(60,6,0)
    assert b.obligation(3).remaining==12 and b.obligation(3).security_losses==1
    assert (money.balance(1),money.balance(2),money.supply(1))==(10,100,110)
    assert (goods.lot(1).units,goods.lot(2).units+goods.lot(3).units,goods.lost_mass)==(7,10,3000)
    money.audit();goods.audit();b.audit();c.audit_links(b,money,goods)
    print('Final loan:',b.obligation(1).status(Instant(18)).value,'paid',b.obligation(1).paid,'waived',b.obligation(1).waived)
    print('Uncollectible service debt:',b.obligation(3).remaining,'not erased')
    print('Final cash debtor/creditor/supply',money.balance(1),money.balance(2),money.supply(1),'grain seller/buyer/lost kg',goods.lot(1).units,goods.lot(2).units+goods.lot(3).units,goods.lost_mass//1000)
    print('Contract entries',len(b.journal()),'audits OK')
if __name__=='__main__':example()
