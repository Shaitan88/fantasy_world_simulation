//! Equivalent of reference/demo_materials.py, native candidate (not executed).
use darkworld_kernel_probe::entity::{EntityId, WorldKey};
use darkworld_kernel_probe::ledger::TxId;
use darkworld_kernel_probe::materials::{
    Container, ContainerId, Draw, Error, Loss, LotId, Operation, Quantity, Recipe, RecipeId,
    Resource, ResourceId, Source, SourceId, Store, Transaction, Unit,
};
use darkworld_kernel_probe::time::Instant;

fn e(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}
fn r(n: u64) -> ResourceId {
    ResourceId(n)
}
fn c(n: u64) -> ContainerId {
    ContainerId(n)
}
fn l(n: u64) -> LotId {
    LotId(n)
}
fn q(resource: u64, units: u64) -> Quantity {
    Quantity {
        resource: r(resource),
        units,
    }
}
fn draw(lot: u64, units: u64) -> Draw {
    Draw { lot: l(lot), units }
}
fn extract(source: u64, to: u64, new_lot: u64, units: u64) -> Operation {
    Operation::Extract {
        source: SourceId(source),
        to: c(to),
        new_lot: l(new_lot),
        units,
    }
}
fn movement(from: u64, to: u64, new_lot: u64, units: u64) -> Operation {
    Operation::Move {
        from: l(from),
        to: c(to),
        new_lot: l(new_lot),
        units,
    }
}
fn tx(serial: u64, operations: Vec<Operation>, approvers: &[u64]) -> Transaction {
    Transaction {
        id: TxId { source: 1, serial },
        actor: e(1),
        memo: format!("demo action {serial}"),
        operations,
        approvers: approvers.iter().map(|&x| e(x)).collect(),
    }
}
fn execute(s: &mut Store, at: u64, transactions: &[Transaction]) -> Result<u64, Error> {
    s.execute(s.basis(), Instant::new(at), transactions)
}
fn main() {
    let mut s = Store::new(WorldKey::new(1)).unwrap();
    for (id, key, unit, quantum, mass_g, volume_ml) in [
        (1, "ore", Unit::Mass, "kg", 1000, 250),
        (2, "metal", Unit::Mass, "kg", 1000, 130),
        (3, "slag", Unit::Mass, "kg", 1000, 500),
        (4, "wood", Unit::Mass, "kg", 1000, 1800),
        (5, "tool", Unit::Count, "piece", 1500, 1000),
    ] {
        s.register_resource(Resource {
            id: r(id),
            key: key.into(),
            unit,
            quantum: quantum.into(),
            mass_g,
            volume_ml,
        })
        .unwrap();
    }
    for (id, place, controller, max_mass_g, max_volume_ml) in [
        (1, 10, 1, 100000, 100000),
        (2, 10, 2, 100000, 100000),
        (3, 10, 3, 2000, 2000),
        (4, 20, 3, 100000, 100000),
    ] {
        s.register_container(Container {
            id: c(id),
            place: e(place),
            controller: e(controller),
            max_mass_g,
            max_volume_ml,
        })
        .unwrap();
    }
    s.register_source(Source {
        id: SourceId(1),
        resource: r(1),
        place: e(10),
        controller: e(1),
        initial: 100,
        quality: 8000,
    })
    .unwrap();
    s.register_source(Source {
        id: SourceId(2),
        resource: r(4),
        place: e(10),
        controller: e(1),
        initial: 20,
        quality: 9000,
    })
    .unwrap();
    s.register_recipe(Recipe {
        id: RecipeId(1),
        key: "refine".into(),
        inputs: vec![q(1, 5)],
        outputs: vec![q(2, 3), q(3, 1)],
        loss_mass_g: 1000,
        quality_ceiling: 8500,
    })
    .unwrap();
    s.register_recipe(Recipe {
        id: RecipeId(2),
        key: "assemble".into(),
        inputs: vec![q(2, 1), q(4, 1)],
        outputs: vec![q(5, 1)],
        loss_mass_g: 500,
        quality_ceiling: 9000,
    })
    .unwrap();
    execute(
        &mut s,
        1,
        &[tx(1, vec![extract(1, 1, 1, 20), extract(2, 1, 2, 5)], &[1])],
    )
    .unwrap();
    execute(
        &mut s,
        2,
        &[tx(
            2,
            vec![movement(1, 2, 3, 10), movement(2, 2, 4, 2)],
            &[1, 2],
        )],
    )
    .unwrap();
    execute(
        &mut s,
        3,
        &[tx(
            3,
            vec![Operation::Produce {
                recipe: RecipeId(1),
                at: c(2),
                runs: 2,
                inputs: vec![draw(3, 10)],
                outputs: vec![l(5), l(6)],
            }],
            &[2],
        )],
    )
    .unwrap();
    execute(
        &mut s,
        4,
        &[tx(
            4,
            vec![Operation::Produce {
                recipe: RecipeId(2),
                at: c(2),
                runs: 2,
                inputs: vec![draw(5, 2), draw(4, 2)],
                outputs: vec![l(7)],
            }],
            &[2],
        )],
    )
    .unwrap();
    let before = s.snapshot();
    for (op, error) in [
        (movement(7, 3, 8, 2), Error::Capacity),
        (movement(7, 4, 8, 1), Error::WrongLocation),
        (extract(1, 1, 8, 81), Error::InsufficientReserve),
    ] {
        assert_eq!(
            execute(&mut s, 5, &[tx(5, vec![op], &[1, 2, 3])]),
            Err(error)
        );
        let view = s.snapshot();
        assert_eq!(view.lots, before.lots);
        assert_eq!(view.sources, before.sources);
        assert_eq!(view.containers, before.containers);
        assert_eq!(view.basis(), before.basis());
        println!("Rejected: {error:?}");
    }
    execute(&mut s, 6, &[tx(6, vec![movement(7, 3, 8, 1)], &[2, 3])]).unwrap();
    execute(
        &mut s,
        7,
        &[tx(
            7,
            vec![Operation::Consume {
                from: l(6),
                units: 1,
                reason: Loss::Destroyed,
            }],
            &[2],
        )],
    )
    .unwrap();
    s.audit().unwrap();
    let view = s.snapshot();
    let reserve_mass: u128 = view
        .sources
        .values()
        .map(|(src, n)| *n as u128 * view.resources[&src.resource].mass_g as u128)
        .sum();
    let stock_mass: u128 = view
        .lots
        .values()
        .map(|lot| lot.units as u128 * view.resources[&lot.resource].mass_g as u128)
        .sum();
    assert_eq!(
        (reserve_mass, stock_mass, s.lost_mass()),
        (95000, 21000, 4000)
    );
    assert_eq!(s.lot(l(8)).unwrap().parent, Some(l(7)));
    println!(
        "Reserves: {reserve_mass} g, stock: {stock_mass} g, explicit losses: {} g",
        s.lost_mass()
    );
    println!("Committed batches: {}, audit: OK", s.journal().len());
}
