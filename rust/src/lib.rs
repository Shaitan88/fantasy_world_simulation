//! Experimental deterministic intent/commit contract, not the legacy economy.
//! No external dependencies and no unsafe code.
#![forbid(unsafe_code)]
#[cfg(all(test, any(windows, target_os = "linux")))]
extern crate self as darkworld_kernel_probe;
pub mod components;
pub mod composite;
pub mod contracts;
pub mod economy_scheduler;
pub mod entity;
pub mod exchange;
pub mod holds;
pub mod ledger;
pub mod materials;
pub mod origin;
pub mod population;
pub mod profile;
pub mod property;
mod runtime_id;
pub mod scheduler;
pub mod settlements;
pub mod simulation;
mod storage;
pub mod time;
pub mod timeline;
pub mod units;
pub mod world;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Buyer {
    pub id: u64,
    pub cash: u64,
    pub stock: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Offer {
    pub seller: u64,
    pub quantity: u64,
    pub price: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Intent {
    pub buyer: u64,
    pub quantity: u64,
    pub limit: u64,
    pub priority: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Deal {
    pub buyer: u64,
    pub seller: u64,
    pub quantity: u64,
    pub payment: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResultState {
    pub buyers: Vec<Buyer>,
    pub remaining: u64,
    pub seller_cash: u64,
    pub deals: Vec<Deal>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidSnapshot,
    InvalidIntent,
    Overflow,
    WorkerCount,
    WorkerPanic,
}

pub fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E3779B97F4A7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}
pub fn draw(seed: u64, tick: u64, entity: u64, stream: u64, ordinal: u64) -> u64 {
    [tick, entity, stream, ordinal]
        .into_iter()
        .fold(seed, |x, v| mix(x ^ v))
}
pub fn proposal(b: Buyer, seed: u64, tick: u64) -> Intent {
    Intent {
        buyer: b.id,
        quantity: 1 + draw(seed, tick, b.id, 1, 0) % 12,
        limit: 1 + draw(seed, tick, b.id, 2, 0) % 12,
        priority: draw(seed, tick, b.id, 3, 0),
    }
}
/// Workers read borrowed snapshot chunks; results collected in input order.
pub fn propose(
    buyers: &[Buyer],
    seed: u64,
    tick: u64,
    workers: usize,
) -> Result<Vec<Intent>, Error> {
    if workers == 0 {
        return Err(Error::WorkerCount);
    }
    if buyers.is_empty() || workers == 1 {
        return Ok(buyers
            .iter()
            .copied()
            .map(|b| proposal(b, seed, tick))
            .collect());
    }
    let count = workers.min(buyers.len());
    let size = buyers.len() / count + if buyers.len() % count != 0 { 1 } else { 0 };
    std::thread::scope(|s| {
        let handles: Vec<_> = buyers
            .chunks(size)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .copied()
                        .map(|b| proposal(b, seed, tick))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut out = Vec::with_capacity(buyers.len());
        // Join every worker, even after an error.
        let mut failed = false;
        for handle in handles {
            match handle.join() {
                Ok(mut entries) => out.append(&mut entries),
                Err(_) => failed = true,
            }
        }
        if failed {
            Err(Error::WorkerPanic)
        } else {
            Ok(out)
        }
    })
}
/// Transaction is isolated in staging; no externally mutable state on error.
/// Explicit priority: higher reservation price, then lower stable draw, then ID.
pub fn clear(
    buyers: &[Buyer],
    offer: Offer,
    intents: &[Intent],
    seller_cash: u64,
) -> Result<ResultState, Error> {
    let mut rows: BTreeMap<u64, Buyer> = BTreeMap::new();
    if offer.price == 0 {
        return Err(Error::InvalidSnapshot);
    }
    for &b in buyers {
        if b.id == offer.seller || rows.insert(b.id, b).is_some() {
            return Err(Error::InvalidSnapshot);
        }
    }
    let mut seen = BTreeSet::new();
    for i in intents {
        if !seen.insert(i.buyer) || !rows.contains_key(&i.buyer) {
            return Err(Error::InvalidIntent);
        }
    }
    let mut ordered = intents.to_vec();
    ordered.sort_by(|a, b| {
        b.limit
            .cmp(&a.limit)
            .then(a.priority.cmp(&b.priority))
            .then(a.buyer.cmp(&b.buyer))
    });
    let mut remaining = offer.quantity;
    let mut received = seller_cash;
    let mut deals = Vec::new();
    for i in ordered {
        if i.limit < offer.price {
            continue;
        }
        let row = rows.get_mut(&i.buyer).ok_or(Error::InvalidIntent)?;
        let n = i.quantity.min(remaining).min(row.cash / offer.price);
        if n == 0 {
            continue;
        }
        let payment = n.checked_mul(offer.price).ok_or(Error::Overflow)?;
        let stock = row.stock.checked_add(n).ok_or(Error::Overflow)?;
        let new_received = received.checked_add(payment).ok_or(Error::Overflow)?;
        row.cash -= payment;
        row.stock = stock;
        remaining -= n;
        received = new_received;
        deals.push(Deal {
            buyer: i.buyer,
            seller: offer.seller,
            quantity: n,
            payment,
        });
    }
    let new_buyers: Vec<_> = rows.into_values().collect();
    let balance = |xs: &[Buyer], stock: bool| {
        xs.iter()
            .map(|b| {
                if stock {
                    b.stock as u128
                } else {
                    b.cash as u128
                }
            })
            .sum::<u128>()
    };
    assert_eq!(
        balance(buyers, false) + seller_cash as u128,
        balance(&new_buyers, false) + received as u128
    );
    assert_eq!(
        balance(buyers, true) + offer.quantity as u128,
        balance(&new_buyers, true) + remaining as u128
    );
    Ok(ResultState {
        buyers: new_buyers,
        remaining,
        seller_cash: received,
        deals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vectors() {
        let expected = [
            17112844412462867153,
            17139537981973002706,
            18269123618866444978,
            14335186954854203978,
            2442635910361537222,
        ];
        for (i, &v) in expected.iter().enumerate() {
            assert_eq!(draw(42, 12, i as u64 + 1, 2, 0), v);
        }
    }
    #[test]
    fn conservation_and_worker_independence() {
        let b: Vec<_> = (1..=4000)
            .map(|id| Buyer {
                id,
                cash: 100 + id,
                stock: 0,
            })
            .collect();
        let a = propose(&b, 42, 12, 1).unwrap();
        for n in [2, 4, 8] {
            assert_eq!(a, propose(&b, 42, 12, n).unwrap());
        }
        let offer = Offer {
            seller: 0,
            quantity: 1000,
            price: 7,
        };
        let original = clear(&b, offer, &a, 0).unwrap();
        let mut rev = a.clone();
        rev.reverse();
        assert_eq!(original, clear(&b, offer, &rev, 0).unwrap());
    }
    #[test]
    fn scarce_supply() {
        let b = [
            Buyer {
                id: 1,
                cash: 20,
                stock: 0,
            },
            Buyer {
                id: 2,
                cash: 30,
                stock: 0,
            },
            Buyer {
                id: 3,
                cash: 0,
                stock: 0,
            },
        ];
        let a = [
            Intent {
                buyer: 2,
                quantity: 10,
                limit: 5,
                priority: 0,
            },
            Intent {
                buyer: 1,
                quantity: 10,
                limit: 6,
                priority: 9,
            },
            Intent {
                buyer: 3,
                quantity: 10,
                limit: 99,
                priority: 0,
            },
        ];
        let offer = Offer {
            seller: 0,
            quantity: 7,
            price: 3,
        };
        let r = clear(&b, offer, &a, 0).unwrap();
        assert_eq!((r.remaining, r.seller_cash), (0, 21));
        assert_eq!(
            r.deals,
            vec![
                Deal {
                    buyer: 1,
                    seller: 0,
                    quantity: 6,
                    payment: 18
                },
                Deal {
                    buyer: 2,
                    seller: 0,
                    quantity: 1,
                    payment: 3
                }
            ]
        );
        assert_eq!(
            clear(&b, offer, &[a[0], a[0]], 0),
            Err(Error::InvalidIntent)
        );
        assert_eq!(clear(&b, offer, &a, u64::MAX), Err(Error::Overflow));
        assert_eq!(b[0].cash, 20);
    }
    #[test]
    fn golden_reference() {
        let b: Vec<_> = (1..=20)
            .map(|id| Buyer {
                id,
                cash: 100 + id * 3,
                stock: 0,
            })
            .collect();
        let intents = propose(&b, 42, 12, 4).unwrap();
        let r = clear(
            &b,
            Offer {
                seller: 0,
                quantity: 40,
                price: 7,
            },
            &intents,
            0,
        )
        .unwrap();
        assert_eq!((r.remaining, r.seller_cash), (0, 280));
        assert_eq!(
            r.deals,
            vec![
                Deal {
                    buyer: 14,
                    seller: 0,
                    quantity: 10,
                    payment: 70
                },
                Deal {
                    buyer: 5,
                    seller: 0,
                    quantity: 9,
                    payment: 63
                },
                Deal {
                    buyer: 2,
                    seller: 0,
                    quantity: 9,
                    payment: 63
                },
                Deal {
                    buyer: 3,
                    seller: 0,
                    quantity: 9,
                    payment: 63
                },
                Deal {
                    buyer: 8,
                    seller: 0,
                    quantity: 3,
                    payment: 21
                }
            ]
        );
    }
}

mod checkpoint;
pub mod save;
#[cfg(any(windows, target_os = "linux"))]
pub mod wal;
