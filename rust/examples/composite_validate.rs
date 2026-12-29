//! Repeatable release-mode benchmark for structural validation of an intent chain.
use darkworld_kernel_probe::composite::{
    Action, CompositePlan, Local, LocalInput, OpId, Operation, PlanId, MAX_OPERATIONS,
};
use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::ledger::TxId;
use darkworld_kernel_probe::world::{Presence, Structural};
use std::hint::black_box;
use std::time::Instant;

const WARMUPS: usize = 32;
const REPEATS: usize = 7;
const ITERATIONS: usize = 128;

fn chain(size: u32) -> CompositePlan {
    let id = PlanId {
        world: WorldKey::new(1),
        transaction: TxId {
            source: 1,
            serial: 1,
        },
    };
    let operations = (1..=size)
        .rev()
        .map(|ordinal| {
            let mut operation = Operation::new(
                OpId(ordinal),
                Action::Structural(Structural::Spawn {
                    key: u64::from(ordinal),
                    kind: Kind::Character,
                    name: "Apprentice".into(),
                    presence: Presence::Unknown,
                }),
            );
            if ordinal > 1 {
                operation.dependencies.push(OpId(ordinal - 1));
                operation
                    .inputs
                    .push(LocalInput::Entity(Local::new(id, OpId(1), 0)));
            }
            operation
        })
        .collect();
    CompositePlan {
        id,
        actor: EntityId::from_raw(1).unwrap(),
        memo: "Validation chain benchmark".into(),
        operations,
    }
}

fn main() {
    println!("operations,dependencies,local_inputs,repeat,iterations,total_validation_ns");
    for size in [128, 512, MAX_OPERATIONS as u32] {
        let plan = chain(size);
        for _ in 0..WARMUPS {
            black_box(plan.clone().validate().unwrap());
        }
        for repeat in 1..=REPEATS {
            let mut elapsed_ns = 0;
            for _ in 0..ITERATIONS {
                let input = plan.clone();
                let start = Instant::now();
                let validated = black_box(input.validate().unwrap());
                elapsed_ns += start.elapsed().as_nanos();
                drop(validated);
            }
            println!(
                "{size},{},{},{repeat},{ITERATIONS},{elapsed_ns}",
                size - 1,
                size - 1
            );
        }
    }
}
