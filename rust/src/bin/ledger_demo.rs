//! Equivalent of reference/demo_ledger.py. Candidate for local execution after native build.
use darkworld_kernel_probe::entity::{EntityId, WorldKey};
use darkworld_kernel_probe::ledger::{
    Account, AccountId, Authorized, Currency, CurrencyId, Ledger, LedgerError, Leg, Reason,
    Transaction, TxId,
};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::units::Money;
fn e(id: u64) -> EntityId {
    EntityId::from_raw(id).unwrap()
}
fn a(id: u64) -> AccountId {
    AccountId(id)
}
fn m(n: u64) -> Money {
    Money::new(n)
}
fn transfer(from: u64, to: u64, amount: u64) -> Leg {
    Leg::Transfer {
        from: a(from),
        to: a(to),
        amount: m(amount),
    }
}
fn issue(to: u64, amount: u64) -> Leg {
    Leg::Issue {
        to: a(to),
        amount: m(amount),
    }
}
fn tx(serial: u64, reason: Reason, memo: &str, legs: Vec<Leg>, approvers: &[u64]) -> Authorized {
    Authorized {
        tx: Transaction {
            id: TxId { source: 1, serial },
            reason,
            memo: memo.into(),
            actor: e(1),
            legs,
        },
        approvers: approvers.iter().map(|&id| e(id)).collect(),
    }
}
fn execute(l: &mut Ledger, at: u64, txs: &[Authorized]) -> Result<u64, LedgerError> {
    l.execute(l.basis(), Instant::new(at), txs)
}
fn main() {
    let mut l = Ledger::new(WorldKey::new(1)).unwrap();
    for (id, code) in [(1, "silver"), (2, "gold")] {
        l.register_currency(Currency {
            id: CurrencyId(id),
            code: code.into(),
            decimals: 0,
            issuer: e(1),
        })
        .unwrap();
    }
    for (id, currency, owner) in [(1, 1, 1), (2, 1, 2), (3, 1, 3), (4, 2, 2), (5, 2, 3)] {
        l.open_account(Account {
            id: a(id),
            currency: CurrencyId(currency),
            owner: e(owner),
            controller: e(owner),
        })
        .unwrap();
    }
    execute(
        &mut l,
        1,
        &[tx(
            1,
            Reason::Issue,
            "initial currency issue",
            vec![issue(1, 1000), issue(5, 100)],
            &[1],
        )],
    )
    .unwrap();
    execute(
        &mut l,
        2,
        &[tx(
            2,
            Reason::Wage,
            "worker wage",
            vec![transfer(1, 2, 250)],
            &[1],
        )],
    )
    .unwrap();
    execute(
        &mut l,
        3,
        &[
            tx(3, Reason::Tax, "local tax", vec![transfer(2, 1, 50)], &[2]),
            tx(
                4,
                Reason::Trade,
                "purchase payment",
                vec![transfer(2, 3, 100)],
                &[2],
            ),
        ],
    )
    .unwrap();
    execute(
        &mut l,
        4,
        &[tx(
            5,
            Reason::Exchange,
            "two-currency exchange",
            vec![transfer(2, 3, 40), transfer(5, 4, 10)],
            &[2, 3],
        )],
    )
    .unwrap();
    let rev = l.revision();
    let denied = execute(
        &mut l,
        5,
        &[tx(
            6,
            Reason::Trade,
            "unfunded payment",
            vec![transfer(2, 3, 1000)],
            &[2],
        )],
    );
    assert_eq!(denied, Err(LedgerError::InsufficientFunds));
    assert_eq!(l.revision(), rev);
    println!("Rejected: insufficient funds");
    execute(
        &mut l,
        6,
        &[tx(
            7,
            Reason::Destroy,
            "damaged silver removed from circulation",
            vec![Leg::Destroy {
                from: a(1),
                amount: m(20),
            }],
            &[1],
        )],
    )
    .unwrap();
    l.audit().unwrap();
    let balances: Vec<_> = (1..=5)
        .map(|id| (id, l.balance(a(id)).unwrap().raw()))
        .collect();
    let supply: Vec<_> = (1..=2)
        .map(|id| (id, l.supply(CurrencyId(id)).unwrap()))
        .collect();
    assert_eq!(
        balances,
        vec![(1, 780), (2, 60), (3, 140), (4, 10), (5, 90)]
    );
    assert_eq!(supply, vec![(1, 980), (2, 100)]);
    println!("Balances: {:?}\nSupply: {:?}", balances, supply);
    let transactions = l.journal().iter().map(|b| b.entries.len()).sum::<usize>();
    let postings = l
        .journal()
        .iter()
        .flat_map(|b| b.entries.iter())
        .map(|e| e.postings.len())
        .sum::<usize>();
    println!(
        "Committed batches: {} transactions: {transactions} postings: {postings}\nAudit: OK",
        l.journal().len()
    );
}
