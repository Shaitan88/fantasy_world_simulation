use darkworld_kernel_probe::simulation::{Error, Plan, Simulation, Watch};
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::{ledger as l, materials as m, save};

#[path = "support/economy_opening.rs"]
mod data;
#[path = "support/s5_extended.rs"]
mod s;

fn run(sim: &mut Simulation, plan: Plan) {
    sim.execute(sim.basis(), s::idle(sim), plan).unwrap();
}

fn reject(sim: &mut Simulation, plan: Plan, error: Error) {
    let before = save::encode(sim).unwrap();
    assert_eq!(sim.execute(sim.basis(), s::idle(sim), plan), Err(error));
    assert_eq!(save::encode(sim).unwrap(), before);
}

fn event(n: u64) -> Plan {
    Plan::new(data::tx(n), data::entity(2), "dispatch due event")
}

fn process(sim: &mut Simulation, n: u64) -> bool {
    sim.execute(sim.basis(), s::due(sim), event(n))
        .unwrap()
        .automatic_action
}

fn start(sim: &mut Simulation) {
    for plan in s::setup() {
        run(sim, plan);
    }
    run(sim, s::retire());
    for plan in s::assume().into_iter().chain(s::inputs()) {
        run(sim, plan);
    }
    run(sim, s::work());
}

fn pending_work(sim: &Simulation) {
    let job = sim.goods().work(data::tx(317)).unwrap();
    assert_eq!(job.input_mass, 4000);
    assert_eq!(sim.goods().reserve(s::SOURCE), Some(9));
    assert!(sim.goods().lot(s::INPUT).is_none());
    assert!(sim.goods().lot(s::OUTPUT).is_none());
    assert_eq!(sim.goods().load(s::SITE).unwrap().mass_g, 0);
    assert_eq!(sim.goods().incoming_load(s::SITE).unwrap().mass_g, 3200);
    assert_eq!(sim.goods().lost_mass(), 0);
    assert_eq!(
        sim.watch(job.order.event),
        Some(Watch::Production {
            order: job.id,
            finish: data::time(4)
        })
    );
    assert_eq!(
        sim.money()
            .account_definition(s::ACCOUNT)
            .unwrap()
            .controller,
        data::entity(5)
    );
    assert_eq!(
        sim.goods()
            .container_definition(s::SITE)
            .unwrap()
            .controller,
        data::entity(5)
    );
    sim.audit().unwrap();
}

#[test]
fn registered_definitions_and_successors_have_durable_ids_and_authority() {
    let mut sim = s::opening();
    reject(
        &mut sim,
        s::money(301, &[5], s::currency()),
        Error::Money(l::LedgerError::UnauthorizedIssue),
    );
    for plan in s::setup() {
        run(&mut sim, plan);
    }
    reject(
        &mut sim,
        s::money(350, &[2], s::currency()),
        Error::Money(l::LedgerError::DuplicateCurrency),
    );
    reject(
        &mut sim,
        s::goods(
            350,
            &[2],
            m::Operation::RegisterResource(s::resource(s::RAW, "timber_again", 1000, 1000)),
        ),
        Error::Goods(m::Error::DuplicateDefinition),
    );
    reject(
        &mut sim,
        s::goods(
            350,
            &[2],
            m::Operation::RegisterRecipe(Box::new(s::recipe())),
        ),
        Error::Goods(m::Error::DuplicateDefinition),
    );
    reject(&mut sim, s::assume().remove(0), Error::Reference);
    assert_eq!(sim.money().successor(s::ACCOUNT), Some(data::entity(5)));
    assert_eq!(
        sim.goods().warehouse_successor(s::SITE),
        Some(data::entity(5))
    );
    run(&mut sim, s::retire());
    reject(
        &mut sim,
        s::money(
            350,
            &[3],
            l::Leg::Destroy {
                from: s::ACCOUNT,
                amount: Money::new(1),
            },
        ),
        Error::Reference,
    );
    reject(
        &mut sim,
        s::money(
            350,
            &[2],
            l::Leg::Account(l::AccountChange::Succeed {
                account: s::ACCOUNT,
                former: data::entity(3),
            }),
        ),
        Error::Money(l::LedgerError::UnauthorizedDebit),
    );
    for plan in s::assume() {
        run(&mut sim, plan);
    }
    assert_eq!(sim.money().successor(s::ACCOUNT), None);
    assert_eq!(sim.goods().warehouse_successor(s::SITE), None);
    assert_eq!(sim.money().balance(s::ACCOUNT), Some(Money::new(12)));
    run(
        &mut sim,
        s::money(
            350,
            &[5],
            l::Leg::Destroy {
                from: s::ACCOUNT,
                amount: Money::new(1),
            },
        ),
    );
    assert_eq!(sim.money().supply(s::CURRENCY), Some(11));
    assert_eq!(sim.money().supply(l::CurrencyId(1)), Some(120));
    let bytes = save::encode(&sim).unwrap();
    assert_eq!(&bytes[8..10], &[6, 0]);
    assert_eq!(
        save::encode(&save::decode(&bytes, None).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn production_reserves_worker_material_and_capacity_until_completion() {
    let mut sim = s::opening();
    start(&mut sim);
    pending_work(&sim);
    let bytes = save::encode(&sim).unwrap();
    let mut sim = save::decode(&bytes, None).unwrap();
    pending_work(&sim);
    reject(
        &mut sim,
        s::goods(
            350,
            &[5],
            m::Operation::Replenish {
                source: s::SOURCE,
                units: 2,
            },
        ),
        Error::Goods(m::Error::SourceCapacity),
    );
    reject(
        &mut sim,
        s::goods(
            350,
            &[],
            m::Operation::FinishProduction {
                order: data::tx(317),
            },
        ),
        Error::WatchMismatch,
    );
    let mut relocate = event(350);
    relocate
        .structural
        .push(darkworld_kernel_probe::world::Structural::Relocate {
            entity: data::entity(5),
            presence: darkworld_kernel_probe::world::Presence::At(data::entity(4)),
        });
    reject(&mut sim, relocate, Error::Goods(m::Error::WorkerBusy));
    let mut again = s::work();
    again.id = data::tx(350);
    if let darkworld_kernel_probe::simulation::Economy::Direct {
        goods: Some(tx), ..
    } = &mut again.economy
    {
        tx.id = again.id;
        let m::Operation::BeginProduction(o) = &mut tx.operations[0] else {
            unreachable!()
        };
        o.event = data::event(50, 0).key;
    }
    reject(&mut sim, again, Error::Goods(m::Error::WorkerBusy));
    assert!(!process(&mut sim, 318));
    assert!(process(&mut sim, 319));
    let lot = sim.goods().lot(s::OUTPUT).unwrap();
    assert_eq!(
        (lot.units, lot.quality, lot.created_at),
        (8, 8000, data::time(4))
    );
    assert_eq!(sim.goods().lost_mass(), 800);
    assert!(!sim.goods().worker_busy(data::entity(5)));
    assert_eq!(sim.goods().incoming_load(s::SITE).unwrap().mass_g, 0);
    sim.audit().unwrap();
}

#[test]
fn partial_and_total_transport_losses_release_capacity_and_preserve_mass() {
    let mut sim = s::opening();
    start(&mut sim);
    process(&mut sim, 318);
    process(&mut sim, 319);
    run(&mut sim, s::ship());
    reject(
        &mut sim,
        s::loss(321, 9, s::SHIPMENT),
        Error::Goods(m::Error::InsufficientStock),
    );
    run(&mut sim, s::loss(321, 3, s::SHIPMENT));
    run(&mut sim, s::delay());
    assert!(sim.agenda().peek_due(data::time(10)).unwrap().is_none());
    assert_eq!(sim.goods().transit(s::SHIPMENT).unwrap().cargo.units, 5);
    assert!(sim.goods().lot(s::SHIPMENT).is_none());
    assert_eq!(
        sim.goods().incoming_load(s::DESTINATION).unwrap().mass_g,
        2000
    );
    assert_eq!(sim.goods().lost_mass(), 2000);
    assert!(process(&mut sim, 322));
    assert_eq!(sim.goods().lot(s::SHIPMENT).unwrap().units, 5);
    assert_eq!(sim.now(), data::time(12));
    let reverse = m::LotId(34);
    run(
        &mut sim,
        s::goods(
            323,
            &[2, 5],
            m::Operation::Dispatch(m::Dispatch {
                from: s::SHIPMENT,
                to: s::SITE,
                cargo: reverse,
                units: 5,
                arrival: data::time(20),
                event: data::event(42, 0).key,
                phase: 2,
            }),
        ),
    );
    run(&mut sim, s::loss(324, 5, reverse));
    assert_eq!(sim.goods().incoming_load(s::SITE).unwrap().mass_g, 0);
    assert_eq!(sim.goods().lost_mass(), 4000);
    assert_eq!(sim.goods().transit(reverse).unwrap().cargo.units, 0);
    assert!(process(&mut sim, 325));
    assert!(sim.goods().transit(reverse).is_none());
    assert!(sim.goods().lot(reverse).is_none());
    assert_eq!(sim.goods().reserve(s::SOURCE), Some(9));
    run(
        &mut sim,
        s::goods(
            327,
            &[5],
            m::Operation::Warehouse(m::WarehouseChange::Relocate {
                warehouse: s::SITE,
                place: data::entity(4),
            }),
        ),
    );
    assert_eq!(
        sim.goods().container_definition(s::SITE).unwrap().place,
        data::entity(4)
    );
    sim.audit().unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn windows_wal_restores_succession_work_and_partial_loss_without_double_application() {
    use darkworld_kernel_probe::wal::DurableSimulation;
    use std::{fs, io::Write, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = Scratch(std::env::temp_dir().join(format!("dwe-s5-extended-{}", std::process::id())));
    let mut wal = DurableSimulation::create(&dir.0, s::opening()).unwrap();
    let mut control = s::opening();
    for plan in s::setup() {
        run(&mut control, plan.clone());
        wal.execute(s::idle(wal.simulation()), plan).unwrap();
    }
    let nominations = wal.publish_hot_checkpoint().unwrap();
    assert_eq!(&fs::read(nominations).unwrap()[..8], b"DWE2HOT3");
    drop(wal);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(info.replayed, 0);
    assert_eq!(
        wal.simulation().money().successor(s::ACCOUNT),
        Some(data::entity(5))
    );
    for plan in std::iter::once(s::retire())
        .chain(s::assume())
        .chain(s::inputs())
        .chain([s::work()])
    {
        run(&mut control, plan.clone());
        wal.execute(s::idle(wal.simulation()), plan).unwrap();
    }
    drop(wal);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(info.replayed, 6);
    pending_work(wal.simulation());
    assert_eq!(
        wal.export_snapshot().unwrap(),
        save::encode(&control).unwrap()
    );
    wal.publish_hot_checkpoint().unwrap();
    let active = dir.0.join(format!(
        "wal-{:020}.seg",
        wal.receipt(data::tx(317)).unwrap().revision + 1
    ));
    drop(wal);
    let mut torn = fs::OpenOptions::new().append(true).open(active).unwrap();
    torn.write_all(b"DWE2REC1").unwrap();
    torn.sync_all().unwrap();
    drop(torn);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!((info.replayed, info.discarded_tail_bytes), (0, 8));
    pending_work(wal.simulation());
    for n in [318, 319] {
        assert_eq!(
            process(&mut control, n),
            wal.execute(s::due(wal.simulation()), event(n))
                .unwrap()
                .automatic_action
        );
    }
    run(&mut control, s::ship());
    wal.execute(s::idle(wal.simulation()), s::ship()).unwrap();
    wal.publish_hot_checkpoint().unwrap();
    run(&mut control, s::loss(321, 3, s::SHIPMENT));
    wal.execute(s::idle(wal.simulation()), s::loss(321, 3, s::SHIPMENT))
        .unwrap();
    run(&mut control, s::delay());
    wal.execute(s::idle(wal.simulation()), s::delay()).unwrap();
    drop(wal);
    let (mut wal, info) = DurableSimulation::open(&dir.0).unwrap();
    assert_eq!(info.replayed, 2);
    assert_eq!(wal.simulation().goods().lost_mass(), 2000);
    assert_eq!(
        wal.simulation()
            .goods()
            .transit(s::SHIPMENT)
            .unwrap()
            .cargo
            .units,
        5
    );
    assert_eq!(
        process(&mut control, 322),
        wal.execute(s::due(wal.simulation()), event(322))
            .unwrap()
            .automatic_action
    );
    assert_eq!(
        wal.export_snapshot().unwrap(),
        save::encode(&control).unwrap()
    );
    assert!(matches!(
        wal.execute(s::idle(wal.simulation()), s::loss(321, 3, s::SHIPMENT)),
        Err(darkworld_kernel_probe::wal::Error::State(Error::Duplicate))
    ));
}
