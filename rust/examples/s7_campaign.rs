use darkworld_kernel_probe::{
    save,
    settlements::{self, Day},
};
use std::time::Instant;

const SEEDS: [u64; 3] = [1, 42, 99];
const DAYS: usize = 8;
const REPEATS: usize = 7;

fn trace(seed: u64, days: &[Day]) {
    for d in days {
        let migration = d.migration;
        println!(
            "{seed},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            d.index,
            d.first_revision,
            d.last_revision,
            d.replenish,
            d.harvest,
            d.produced,
            d.shipped,
            d.farm.demand,
            d.farm.offer,
            d.farm.ask,
            d.farm.private,
            d.farm.consumed,
            d.town.demand,
            d.town.offer,
            d.town.ask,
            d.town.private,
            d.town.relief,
            d.town.consumed,
            d.wages,
            d.farm.tax + d.town.tax,
            d.handling_earned,
            d.handling_paid,
            d.arrears,
            migration.map_or(0, |m| m.from.raw()),
            migration.map_or(0, |m| m.to.raw()),
            migration.map_or(0, |m| m.people),
            d.opening_arrears,
            d.port_capacity,
        );
    }
}

fn main() {
    let chronicle = std::env::args().nth(1).as_deref() == Some("--trace");
    if chronicle {
        println!("seed,day,first_revision,last_revision,replenished,harvested,produced,shipped,farm_demand,farm_offer,farm_ask,farm_private,farm_consumed,town_demand,town_offer,town_ask,town_private,town_relief,town_consumed,wages,tax,handling_earned,handling_paid,arrears,migration_from,migration_to,migration_people,opening_arrears,port_capacity");
    } else {
        println!("seed,repeat,days,workers,commits,setup_us,simulation_us,reconcile_us,encode_us,snapshot_bytes,farm_population,town_population,firm_cash,treasury_cash,farm_cash,town_cash,source_units,stock_g,loss_g,input_g,unpaid_handling");
    }
    for seed in SEEDS {
        for repeat in 0..=if chronicle { 0 } else { REPEATS } {
            let at = Instant::now();
            let mut sim = settlements::opening().unwrap();
            let setup = at.elapsed().as_micros();
            let at = Instant::now();
            let reports: Vec<_> = (0..DAYS)
                .map(|_| settlements::play_day(&mut sim, seed).unwrap())
                .collect();
            let simulation = at.elapsed().as_micros();
            let at = Instant::now();
            let evidence = settlements::reconcile(&sim, &reports).unwrap();
            let audit = at.elapsed().as_micros();
            let at = Instant::now();
            let bytes = save::encode(&sim).unwrap().len();
            let encode = at.elapsed().as_micros();
            if chronicle {
                trace(seed, &reports);
            } else if repeat > 0 {
                let [firm, treasury, farm, town] = evidence.balances;
                println!("{seed},{repeat},{DAYS},1,{},{setup},{simulation},{audit},{encode},{bytes},{},{},{firm},{treasury},{farm},{town},{},{},{},{},{}",
                    sim.revision_number() - 1, evidence.people[0], evidence.people[1], evidence.source_units,
                    evidence.stock_mass_g, evidence.loss_mass_g, evidence.introduced_mass_g, evidence.unpaid_handling);
            }
        }
    }
}
