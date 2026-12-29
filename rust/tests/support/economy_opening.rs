use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::simulation::{Mode, Simulation};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::{Agenda, Disposition, Edit, EventKey, EventKind, EventSpec};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, World};
use darkworld_kernel_probe::{contracts as c, ledger as l, materials as m};

pub fn entity(raw: u64) -> EntityId {
    EntityId::from_raw(raw).unwrap()
}

pub fn tx(serial: u64) -> l::TxId {
    l::TxId {
        source: 200,
        serial,
    }
}

pub fn time(at: u64) -> Instant {
    Instant::new(at)
}

pub fn event(serial: u64, at: u64) -> EventSpec {
    EventSpec {
        key: EventKey {
            source: 200,
            serial,
        },
        at: time(at),
        phase: 1,
        kind: EventKind::EconomicCycle,
        subject: Some(entity(2)),
        repeat: None,
    }
}

pub fn mode(sim: &Simulation) -> Mode {
    Mode::Event {
        ticket: sim.agenda().peek_due(time(100)).unwrap().unwrap(),
        disposition: Disposition::Stop,
    }
}

pub fn bootstrap_located(extra_entities: usize, cross_region: bool) -> Simulation {
    let key = WorldKey::new(1);
    let mut world = World::new(key);
    let place = world
        .spawn(Kind::Province, "March", Presence::Anchor, time(0))
        .unwrap();
    let buyer = world
        .spawn(Kind::Character, "Buyer", Presence::At(place), time(0))
        .unwrap();
    let seller = world
        .spawn(Kind::Character, "Seller", Presence::At(place), time(0))
        .unwrap();
    let destination = if cross_region {
        let destination = world
            .spawn(Kind::Province, "Hinterland", Presence::Anchor, time(0))
            .unwrap();
        world.relocate(buyer, Presence::At(destination)).unwrap();
        destination
    } else {
        place
    };
    for _ in 0..extra_entities {
        world
            .spawn(Kind::Character, "Bystander", Presence::Unknown, time(0))
            .unwrap();
    }
    let mut money = l::Ledger::new(key).unwrap();
    let currency = l::CurrencyId(1);
    money
        .register_currency(l::Currency {
            id: currency,
            code: "silver".into(),
            decimals: 0,
            issuer: buyer,
        })
        .unwrap();
    for (n, actor) in [(1, buyer), (2, seller)] {
        money
            .open_account(l::Account {
                id: l::AccountId(n),
                currency,
                owner: actor,
                controller: actor,
            })
            .unwrap();
    }
    let issued = l::Authorized {
        tx: l::Transaction {
            id: tx(1),
            reason: l::Reason::Trade,
            memo: "payment".into(),
            actor: buyer,
            legs: vec![
                l::Leg::Issue {
                    to: l::AccountId(1),
                    amount: Money::new(100),
                },
                l::Leg::Issue {
                    to: l::AccountId(2),
                    amount: Money::new(20),
                },
            ],
        },
        approvers: [buyer, seller].into_iter().collect(),
    };
    money.execute(money.basis(), time(0), &[issued]).unwrap();
    let mut goods = m::Store::new(key).unwrap();
    let resource = m::ResourceId(1);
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
            id: m::SourceId(1),
            resource,
            place,
            controller: seller,
            initial: 20,
            quality: 9000,
        })
        .unwrap();
    for (n, who, location, limit) in [(1, seller, place, 20000), (2, buyer, destination, 3000)] {
        goods
            .register_container(m::Container {
                id: m::ContainerId(n),
                place: location,
                controller: who,
                max_mass_g: limit,
                max_volume_ml: limit,
            })
            .unwrap();
    }
    goods
        .execute(
            goods.basis(),
            time(0),
            &[m::Transaction {
                id: tx(2),
                actor: seller,
                memo: "opening stock".into(),
                approvers: [seller].into_iter().collect(),
                operations: vec![m::Operation::Extract {
                    source: m::SourceId(1),
                    to: m::ContainerId(1),
                    new_lot: m::LotId(1),
                    units: 20,
                }],
            }],
        )
        .unwrap();
    let mut agenda = Agenda::new(16).unwrap();
    agenda.edit(&[Edit::Schedule(event(1, 1))]).unwrap();
    Simulation::new(world, agenda, money, goods, c::Book::new(key).unwrap()).unwrap()
}
