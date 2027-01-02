use darkworld_kernel_probe::{
    contracts::Book,
    entity::{Kind, WorldKey},
    ledger::{self as l, AccountId, CurrencyId},
    materials::{self as m, ContainerId, LotId, ResourceId, SourceId},
    population::CohortKey,
    simulation::Simulation,
    time::Instant,
    timeline::Agenda,
    units::Money,
    world::{Presence, World},
};

pub fn fixture(extra_entities: u64) -> Simulation {
    let at = Instant::new(0);
    let key = WorldKey::new(82);
    let mut world = World::new(key);
    let place = world
        .spawn(Kind::Province, "Benchmark province", Presence::Anchor, at)
        .unwrap();
    let settlement = world
        .spawn(
            Kind::Settlement,
            "Benchmark market",
            Presence::At(place),
            at,
        )
        .unwrap();
    let household_a = world
        .spawn(
            Kind::Household,
            "Farm household",
            Presence::At(settlement),
            at,
        )
        .unwrap();
    let household_b = world
        .spawn(
            Kind::Household,
            "Town household",
            Presence::At(settlement),
            at,
        )
        .unwrap();
    let firm = world
        .spawn(
            Kind::Enterprise,
            "Benchmark mill",
            Presence::At(settlement),
            at,
        )
        .unwrap();
    let treasury = world
        .spawn(Kind::Polity, "Benchmark treasury", Presence::NonSpatial, at)
        .unwrap();
    assert_eq!((firm.raw(), treasury.raw()), (5, 6));
    world
        .seed_population(&[(
            CohortKey {
                place: settlement,
                group: 1,
            },
            14,
        )])
        .unwrap();

    let mut money = l::Ledger::new(key).unwrap();
    money
        .register_currency(l::Currency {
            id: CurrencyId(1),
            code: "silver".into(),
            decimals: 0,
            issuer: treasury,
        })
        .unwrap();
    for owner in [firm, treasury, household_a, household_b] {
        money
            .open_account(l::Account {
                id: AccountId(owner.raw()),
                currency: CurrencyId(1),
                owner,
                controller: owner,
            })
            .unwrap();
    }
    for n in 0..extra_entities {
        let owner = world
            .spawn(
                Kind::Enterprise,
                format!("Merchant workshop {n:06}"),
                Presence::At(settlement),
                at,
            )
            .unwrap();
        money
            .open_account(l::Account {
                id: AccountId(owner.raw()),
                currency: CurrencyId(1),
                owner,
                controller: owner,
            })
            .unwrap();
    }
    money
        .execute(
            money.basis(),
            at,
            &[l::Authorized {
                tx: l::Transaction {
                    id: l::TxId {
                        source: 30,
                        serial: 1,
                    },
                    actor: treasury,
                    reason: l::Reason::Issue,
                    memo: "paired baseline funds".into(),
                    legs: [
                        (firm, 100),
                        (treasury, 2),
                        (household_a, 24),
                        (household_b, 48),
                    ]
                    .into_iter()
                    .map(|(owner, value)| l::Leg::Issue {
                        to: AccountId(owner.raw()),
                        amount: Money::new(value),
                    })
                    .collect(),
                },
                approvers: [treasury].into_iter().collect(),
            }],
        )
        .unwrap();

    let lot_count = (extra_entities / 10).max(1);
    let resource = ResourceId(1);
    let source = SourceId(1);
    let warehouse = ContainerId(1);
    let mut goods = m::Store::new(key).unwrap();
    goods
        .register_resource(m::Resource {
            id: resource,
            key: "grain".into(),
            unit: m::Unit::Mass,
            quantum: "kg".into(),
            mass_g: 1000,
            volume_ml: 1000,
        })
        .unwrap();
    goods
        .register_source(m::Source {
            id: source,
            resource,
            place: settlement,
            controller: firm,
            initial: lot_count,
            quality: 9000,
        })
        .unwrap();
    goods
        .register_container(m::Container {
            id: warehouse,
            place: settlement,
            controller: firm,
            max_mass_g: u128::from(lot_count) * 1000,
            max_volume_ml: u128::from(lot_count) * 1000,
        })
        .unwrap();
    goods
        .execute(
            goods.basis(),
            at,
            &[m::Transaction {
                id: l::TxId {
                    source: 31,
                    serial: 1,
                },
                actor: firm,
                memo: "opening warehouse lots".into(),
                approvers: [firm].into_iter().collect(),
                operations: (1..=lot_count)
                    .map(|id| m::Operation::Extract {
                        source,
                        to: warehouse,
                        new_lot: LotId(id),
                        units: 1,
                    })
                    .collect(),
            }],
        )
        .unwrap();
    Simulation::new(
        world,
        Agenda::new(16).unwrap(),
        money,
        goods,
        Book::new(key).unwrap(),
    )
    .unwrap()
}
