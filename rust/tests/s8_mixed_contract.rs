use darkworld_kernel_probe::{
    composite::ExecuteError,
    contracts::Book,
    draw,
    economy_scheduler::{Access, Intent, Key, Outcome, Scheduler, Task},
    entity::{EntityId, Kind, WorldKey},
    ledger::{self as l, AccountId, CurrencyId},
    materials::{self as m, ContainerId, LotId, ResourceId, SourceId},
    property::{self as p, AssetId},
    save,
    scheduler::TaskId,
    simulation::{self, Economy, Plan, Simulation},
    time::Instant,
    timeline::Agenda,
    units::Money,
    world::{Presence, World},
};
use std::sync::Arc;

const SHOPS: u64 = 64;
const STOCK: u64 = 20;
const CASH: u64 = 100;
const GRAM: u64 = 1000;

#[derive(Clone, Copy)]
struct Shop {
    buyer: EntityId,
    challenger: EntityId,
    seller: EntityId,
    asset: EntityId,
    stock: LotId,
}

impl Shop {
    fn open(world: &mut World, place: EntityId, index: u64) -> Self {
        let mut spawn = |kind, name| {
            world
                .spawn(kind, name, Presence::At(place), Instant::new(0))
                .unwrap()
        };
        Self {
            buyer: spawn(Kind::Character, "Buyer"),
            challenger: spawn(Kind::Character, "Challenger"),
            seller: spawn(Kind::Character, "Seller"),
            asset: spawn(Kind::Enterprise, "Shop"),
            stock: LotId(index + 1),
        }
    }

    fn from(self) -> ContainerId {
        ContainerId(self.seller.raw())
    }

    fn to(self) -> ContainerId {
        ContainerId(self.buyer.raw())
    }

    fn task(self, seed: u64, index: u64, attempt: u64) -> Task {
        let serial = 1 + attempt * SHOPS + index;
        let id = l::TxId {
            source: 900,
            serial,
        };
        let delivery = LotId(SHOPS + serial);
        let asset = AssetId::Registered(self.asset);
        let bidder = if attempt == 3 {
            self.challenger
        } else {
            self.buyer
        };
        let buyer = AccountId(bidder.raw());
        let destination = ContainerId(bidder.raw());
        let seller = AccountId(self.seller.raw());
        let writes = [
            Key::Account(buyer),
            Key::Account(seller),
            Key::Container(self.from()),
            Key::Container(destination),
            Key::Lot(self.stock),
            Key::Lot(delivery),
            Key::Asset(asset),
        ];
        Task {
            id: TaskId(serial),
            phase: 1,
            after: vec![],
            access: Access {
                writes: writes.into_iter().collect(),
                ..Access::default()
            },
            handler: Arc::new(move |_| {
                let (price, units) = terms(seed, index);
                let mut deal = Plan::new(id, bidder, "buy a lot portion and its shop");
                deal.economy = Economy::Direct {
                    money: Some(l::Authorized {
                        tx: l::Transaction {
                            id,
                            actor: bidder,
                            memo: deal.memo.clone(),
                            reason: l::Reason::Trade,
                            legs: vec![l::Leg::Transfer {
                                from: buyer,
                                to: seller,
                                amount: Money::new(if attempt == 0 { CASH + 1 } else { price }),
                            }],
                        },
                        approvers: [bidder, self.seller].into_iter().collect(),
                    }),
                    goods: Some(m::Transaction {
                        id,
                        actor: bidder,
                        memo: deal.memo.clone(),
                        approvers: [bidder, self.seller].into_iter().collect(),
                        operations: vec![
                            m::Operation::Move {
                                from: self.stock,
                                to: destination,
                                new_lot: delivery,
                                units: if attempt == 1 { STOCK + 1 } else { units },
                            },
                            m::Operation::Property(p::Action::Transfer { asset, to: bidder }),
                        ],
                    }),
                };
                Ok(Some(Intent::Direct(Box::new(deal))))
            }),
        }
    }
}

fn terms(seed: u64, index: u64) -> (u64, u64) {
    (
        20 + draw(seed, 0, index, 1, 0) % 25,
        1 + draw(seed, 0, index, 2, 0) % 8,
    )
}

fn opening() -> (Simulation, Vec<Shop>) {
    let key = WorldKey::new(800);
    let at = Instant::new(0);
    let mut world = World::new(key);
    let place = world
        .spawn(Kind::Province, "Market province", Presence::Anchor, at)
        .unwrap();
    let shops: Vec<_> = (0..SHOPS)
        .map(|i| Shop::open(&mut world, place, i))
        .collect();
    let mut money = l::Ledger::new(key).unwrap();
    let issuer = shops[0].seller;
    money
        .register_currency(l::Currency {
            id: CurrencyId(1),
            code: "silver".into(),
            decimals: 0,
            issuer,
        })
        .unwrap();
    let mut goods = m::Store::new(key).unwrap();
    goods
        .register_resource(m::Resource {
            id: ResourceId(1),
            key: "grain".into(),
            unit: m::Unit::Mass,
            quantum: "kg".into(),
            mass_g: GRAM,
            volume_ml: GRAM,
        })
        .unwrap();
    let mut issue = Vec::new();
    for shop in &shops {
        for owner in [shop.buyer, shop.challenger, shop.seller] {
            money
                .open_account(l::Account {
                    id: AccountId(owner.raw()),
                    currency: CurrencyId(1),
                    owner,
                    controller: owner,
                })
                .unwrap();
            goods
                .register_container(m::Container {
                    id: ContainerId(owner.raw()),
                    place,
                    controller: owner,
                    max_mass_g: u128::from((STOCK + 1) * GRAM),
                    max_volume_ml: u128::from((STOCK + 1) * GRAM),
                })
                .unwrap();
        }
        for bidder in [shop.buyer, shop.challenger] {
            issue.push(l::Leg::Issue {
                to: AccountId(bidder.raw()),
                amount: Money::new(CASH),
            });
        }
        let source = SourceId(shop.stock.0);
        goods
            .register_source(m::Source {
                id: source,
                resource: ResourceId(1),
                place,
                controller: shop.seller,
                initial: STOCK,
                quality: 9000,
            })
            .unwrap();
        goods
            .execute(
                goods.basis(),
                at,
                &[m::Transaction {
                    id: l::TxId {
                        source: 1,
                        serial: shop.stock.0,
                    },
                    actor: shop.seller,
                    memo: "opening stock and title".into(),
                    approvers: [shop.seller].into_iter().collect(),
                    operations: vec![
                        m::Operation::Extract {
                            source,
                            to: shop.from(),
                            new_lot: shop.stock,
                            units: STOCK,
                        },
                        m::Operation::Property(p::Action::Register {
                            entity: shop.asset,
                            kind: p::AssetKind::Enterprise,
                            label: "Shop".into(),
                            owner: shop.seller,
                            holder: shop.seller,
                        }),
                    ],
                }],
            )
            .unwrap();
    }
    money
        .execute(
            money.basis(),
            at,
            &[l::Authorized {
                tx: l::Transaction {
                    id: l::TxId {
                        source: 2,
                        serial: 1,
                    },
                    actor: issuer,
                    memo: "opening buyer funds".into(),
                    reason: l::Reason::Issue,
                    legs: issue,
                },
                approvers: [issuer].into_iter().collect(),
            }],
        )
        .unwrap();
    (
        Simulation::new(
            world,
            Agenda::new(16).unwrap(),
            money,
            goods,
            Book::new(key).unwrap(),
        )
        .unwrap(),
        shops,
    )
}

#[test]
fn mixed_competing_deals_are_deterministic_and_atomic() {
    for seed in [1, 42, 99, 2026] {
        let mut baseline = None;
        for workers in [1, 2, 4, 8] {
            let (mut sim, shops) = opening();
            let mut tasks: Vec<_> = shops
                .iter()
                .copied()
                .zip(0..)
                .flat_map(|(shop, index)| {
                    (0..4).map(move |attempt| shop.task(seed, index, attempt))
                })
                .collect();
            match workers {
                2 => tasks.reverse(),
                4 => tasks.rotate_left(17),
                8 => tasks.sort_unstable_by_key(|task| (draw(seed, 0, task.id.0, 3, 0), task.id)),
                _ => {}
            }
            let basis = sim.basis();
            let trace = Scheduler::new(workers)
                .unwrap()
                .run(&mut sim, basis, &tasks)
                .unwrap();
            assert_eq!(trace.len(), tasks.len());
            assert_eq!(trace.iter().map(|row| row.wave).max(), Some(3));
            let rejected = |error| Outcome::Rejected(ExecuteError::Simulation(error));
            for row in &trace {
                match (row.id.0 - 1) / SHOPS {
                    0 => assert_eq!(
                        row.outcome,
                        rejected(simulation::Error::Money(l::LedgerError::InsufficientFunds))
                    ),
                    1 => assert_eq!(
                        row.outcome,
                        rejected(simulation::Error::Goods(m::Error::InsufficientStock))
                    ),
                    2 => assert!(matches!(row.outcome, Outcome::Committed(_))),
                    3 => assert_eq!(
                        row.outcome,
                        rejected(simulation::Error::Goods(m::Error::Property(
                            p::PropertyError::Unauthorized
                        )))
                    ),
                    _ => unreachable!(),
                }
            }
            assert_eq!(sim.revision_number(), SHOPS);
            for (shop, index) in shops.into_iter().zip(0..) {
                let (price, units) = terms(seed, index);
                assert_eq!(
                    sim.money().balance(AccountId(shop.buyer.raw())),
                    Some(Money::new(CASH - price))
                );
                assert_eq!(
                    sim.money().balance(AccountId(shop.seller.raw())),
                    Some(Money::new(price))
                );
                assert_eq!(
                    sim.money().balance(AccountId(shop.challenger.raw())),
                    Some(Money::new(CASH))
                );
                assert_eq!(
                    sim.goods()
                        .load(ContainerId(shop.challenger.raw()))
                        .unwrap()
                        .mass_g,
                    0
                );
                assert_eq!(sim.goods().lot(shop.stock).unwrap().units, STOCK - units);
                let delivery = sim.goods().lot(LotId(3 * SHOPS + 1 + index)).unwrap();
                assert_eq!(
                    (delivery.units, delivery.parent, delivery.container),
                    (units, Some(shop.stock), shop.to())
                );
                let title = sim
                    .goods()
                    .asset(AssetId::Registered(shop.asset))
                    .unwrap()
                    .title;
                assert_eq!((title.owner, title.holder), (shop.buyer, shop.seller));
            }
            assert_eq!(
                sim.money().supply(CurrencyId(1)),
                Some(u128::from(2 * SHOPS * CASH))
            );
            assert_eq!(
                sim.goods().lots().map(|lot| lot.units).sum::<u64>(),
                SHOPS * STOCK
            );
            sim.audit().unwrap();
            let sample = (trace, save::encode(&sim).unwrap());
            if let Some(expected) = &baseline {
                assert_eq!(expected, &sample, "seed {seed}, workers {workers}");
            } else {
                baseline = Some(sample);
            }
        }
    }
}
