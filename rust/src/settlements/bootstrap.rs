use super::*;
use crate::{
    entity::{Kind, WorldKey},
    timeline::Agenda,
    units::Money,
    world::{Presence, Structural, World},
};

pub fn opening() -> Result<Simulation, Error> {
    let at = Instant::new(0);
    let key = WorldKey::new(71);
    let mut world = World::new(key);
    for (id, kind, name, presence) in [
        (1, Kind::Province, "Uplands", Presence::Anchor),
        (2, Kind::Province, "Estuary", Presence::Anchor),
        (FARM, Kind::Settlement, "Merefield", Presence::At(entity(1))),
        (TOWN, Kind::Settlement, "Saltwharf", Presence::At(entity(2))),
        (
            FIRM,
            Kind::Enterprise,
            "Merefield mill",
            Presence::At(entity(FARM)),
        ),
        (
            TREASURY,
            Kind::Polity,
            "Estuary treasury",
            Presence::NonSpatial,
        ),
        (
            FARM_HOUSE,
            Kind::Household,
            "Merefield households",
            Presence::At(entity(FARM)),
        ),
        (
            TOWN_HOUSE,
            Kind::Household,
            "Saltwharf households",
            Presence::At(entity(TOWN)),
        ),
        (
            FARM_PERSON,
            Kind::Character,
            "Miller",
            Presence::At(entity(FARM)),
        ),
        (
            TOWN_PERSON,
            Kind::Character,
            "Harbour clerk",
            Presence::At(entity(TOWN)),
        ),
    ] {
        if world
            .spawn(kind, name, presence, at)
            .map_err(|_| Error::Setup)?
            != entity(id)
        {
            return Err(Error::Setup);
        }
    }
    world
        .seed_population(&[
            (cohort(FARM), INITIAL_POP[0]),
            (cohort(TOWN), INITIAL_POP[1]),
        ])
        .map_err(|_| Error::Setup)?;
    let mut ledger = l::Ledger::new(key).map_err(|_| Error::Setup)?;
    ledger
        .register_currency(l::Currency {
            id: CURRENCY,
            code: "slv".into(),
            decimals: 0,
            issuer: entity(TREASURY),
        })
        .map_err(|_| Error::Setup)?;
    let mut issue = Plan::new(
        l::TxId {
            source: 70,
            serial: 1,
        },
        entity(TREASURY),
        "opening money",
    );
    let mut legs = Vec::new();
    for (&owner, amount) in [FIRM, TREASURY, FARM_HOUSE, TOWN_HOUSE]
        .iter()
        .zip(INITIAL_MONEY)
    {
        ledger
            .open_account(l::Account {
                id: account(owner),
                currency: CURRENCY,
                owner: entity(owner),
                controller: entity(owner),
            })
            .map_err(|_| Error::Setup)?;
        legs.push(l::Leg::Issue {
            to: account(owner),
            amount: Money::new(amount),
        });
    }
    ledger
        .execute(
            ledger.basis(),
            at,
            &[money(&issue, l::Reason::Issue, &[TREASURY], legs)],
        )
        .map_err(|_| Error::Setup)?;

    let mut store = m::Store::new(key).map_err(|_| Error::Setup)?;
    for (id, key, mass_g) in [(RAW, "grain", RAW_MASS), (FOOD, "ration", FOOD_MASS)] {
        store
            .register_resource(m::Resource {
                id,
                key: key.into(),
                unit: m::Unit::Mass,
                quantum: "portion".into(),
                mass_g,
                volume_ml: mass_g,
            })
            .map_err(|_| Error::Setup)?;
    }
    store
        .register_source(m::Source {
            id: SOURCE,
            resource: RAW,
            place: entity(FARM),
            controller: entity(FIRM),
            initial: SOURCE_CAPACITY,
            quality: 9000,
        })
        .map_err(|_| Error::Setup)?;
    for (id, place, controller) in [
        (MILL, FARM, FIRM),
        (DEPOT, TOWN, FIRM),
        (FARM_PANTRY, FARM, FARM_HOUSE),
        (TOWN_PANTRY, TOWN, TOWN_HOUSE),
    ] {
        store
            .register_container(m::Container {
                id,
                place: entity(place),
                controller: entity(controller),
                max_mass_g: 160_000,
                max_volume_ml: 160_000,
            })
            .map_err(|_| Error::Setup)?;
    }
    store
        .register_recipe(m::Recipe {
            id: RECIPE,
            key: "mill-grain".into(),
            inputs: vec![m::Quantity {
                resource: RAW,
                units: 1,
            }],
            outputs: vec![m::Quantity {
                resource: FOOD,
                units: 1,
            }],
            loss_mass_g: u128::from(RAW_MASS - FOOD_MASS),
            quality_ceiling: 8500,
        })
        .map_err(|_| Error::Setup)?;
    let mut sim = Simulation::new(
        world,
        Agenda::new(64).map_err(|_| Error::Setup)?,
        ledger,
        store,
        c::Book::new(key).map_err(|_| Error::Setup)?,
    )?;
    issue = plan(
        &sim,
        TREASURY,
        "name two residents within the opening cohorts",
    )?;
    for (member, place) in [(FARM_PERSON, FARM), (TOWN_PERSON, TOWN)] {
        issue
            .structural
            .push(Structural::Demography(population::Change::Name {
                person: entity(member),
                cohort: cohort(place),
            }));
    }
    apply(&mut sim, issue)?;
    Ok(sim)
}
