"""Small executable example of the new ledger, not the legacy economy or a test suite."""
from ledger import Account, Authorized, Currency, Destroy, Issue, Ledger, LedgerError, Reason, Transaction, Transfer, TxId
from simtime import Instant


def example():
    l=Ledger(1)
    l.register_currency(Currency(1,'silver',0,1))
    l.register_currency(Currency(2,'gold',0,1))
    for a in [Account(1,1,1,1),Account(2,1,2,2),Account(3,1,3,3),Account(4,2,2,2),Account(5,2,3,3)]:
        l.open_account(a)
    def tx(i,reason,memo,legs,approvers):
        return Authorized(Transaction(TxId(1,i),reason,memo,1,tuple(legs)),frozenset(approvers))
    def execute(i,authorized):
        l.execute(l.basis(),Instant(i),authorized)
    execute(1,[tx(1,Reason.ISSUE,'initial currency issue',[Issue(1,1000),Issue(5,100)],{1})])
    execute(2,[tx(2,Reason.WAGE,'worker wage',[Transfer(1,2,250)],{1})])
    execute(3,[tx(3,Reason.TAX,'local tax',[Transfer(2,1,50)],{2}),
               tx(4,Reason.TRADE,'purchase payment',[Transfer(2,3,100)],{2})])
    execute(4,[tx(5,Reason.EXCHANGE,'two-currency exchange',[Transfer(2,3,40),Transfer(5,4,10)],{2,3})])
    before=l.snapshot(),l.journal()
    denied=tx(6,Reason.TRADE,'unfunded payment',[Transfer(2,3,1000)],{2})
    try:
        execute(5,[denied])
    except LedgerError as e:
        print('Rejected:',str(e))
    else:
        raise RuntimeError('unfunded payment accepted')
    assert before==(l.snapshot(),l.journal())
    execute(6,[tx(7,Reason.DESTROY,'damaged silver removed from circulation',[Destroy(1,20)],{1})])
    l.audit()
    print('Balances:',{i:l.balance(i) for i in range(1,6)})
    print('Supply:',{i:l.supply(i) for i in (1,2)})
    print('Committed batches:',len(l.journal()),'transactions:',sum(len(b.entries) for b in l.journal()),
          'postings:',sum(len(e.postings) for b in l.journal() for e in b.entries))
    print('Audit: OK')


if __name__=='__main__':
    example()
