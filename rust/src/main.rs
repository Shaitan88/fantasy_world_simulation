use darkworld_kernel_probe::{clear, propose, Buyer, Offer};
use std::time::Instant;
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let n: usize = args
        .first()
        .map(|s| s.parse().expect("buyer count"))
        .unwrap_or(100000);
    let workers: usize = args
        .get(1)
        .map(|s| s.parse().expect("worker count"))
        .unwrap_or(4);
    assert!((1..=10_000_000).contains(&n));
    let buyers: Vec<_> = (1..=n as u64)
        .map(|id| Buyer {
            id,
            cash: 100 + id % 500,
            stock: 0,
        })
        .collect();
    let start = Instant::now();
    let intents = propose(&buyers, 42, 12, workers).expect("worker failure");
    let plan = start.elapsed();
    let start = Instant::now();
    let result = clear(
        &buyers,
        Offer {
            seller: 0,
            quantity: n as u64 * 2,
            price: 7,
        },
        &intents,
        0,
    )
    .expect("commit failure");
    println!("buyers={n} workers={workers} intent_ms={:.3} commit_ms={:.3} deals={} remaining={} seller_cash={}",plan.as_secs_f64()*1000.0,start.elapsed().as_secs_f64()*1000.0,result.deals.len(),result.remaining,result.seller_cash);
}
