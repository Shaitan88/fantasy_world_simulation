//! Deterministic S4 worker sweep over real Ledger transactions.
use darkworld_kernel_probe::economy_scheduler::{
    Access, Intent, Key, Outcome, Row, Scheduler, Task,
};
use darkworld_kernel_probe::entity::{Kind, WorldKey};
use darkworld_kernel_probe::ledger::{self as l, AccountId};
use darkworld_kernel_probe::profile::{Phase, Profiler};
use darkworld_kernel_probe::scheduler::TaskId;
use darkworld_kernel_probe::simulation::{Economy, Plan, Simulation};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::Agenda;
use darkworld_kernel_probe::units::Money;
use darkworld_kernel_probe::world::{Presence, World};
use darkworld_kernel_probe::{contracts, materials, mix, save};
use std::sync::Arc;
use std::time::Instant as WallClock;

const TASKS: usize = 192;
const SEED: u64 = 42;
const WORKERS: [usize; 5] = [1, 2, 4, 8, 12];
const REPEATS: usize = 7;

fn fixture(shared: bool) -> (Simulation, darkworld_kernel_probe::entity::EntityId) {
    let key = WorldKey::new(4);
    let at = Instant::new(0);
    let mut world = World::new(key);
    let actor = world
        .spawn(Kind::Character, "Merchant", Presence::Unknown, at)
        .unwrap();
    let mut money = l::Ledger::new(key).unwrap();
    let currency = l::CurrencyId(1);
    money
        .register_currency(l::Currency {
            id: currency,
            code: "silver".into(),
            decimals: 0,
            issuer: actor,
        })
        .unwrap();
    let mut legs = Vec::new();
    for i in 1..=if shared { 2 } else { (TASKS * 2) as u64 } {
        let id = AccountId(i);
        money
            .open_account(l::Account {
                id,
                currency,
                owner: actor,
                controller: actor,
            })
            .unwrap();
        if i % 2 == 1 {
            legs.push(l::Leg::Issue {
                to: id,
                amount: Money::new(240),
            });
        }
    }
    money
        .execute(
            money.basis(),
            at,
            &[l::Authorized {
                tx: l::Transaction {
                    id: l::TxId {
                        source: 9,
                        serial: 1,
                    },
                    reason: l::Reason::Issue,
                    memo: "opening cash".into(),
                    actor,
                    legs,
                },
                approvers: [actor].into_iter().collect(),
            }],
        )
        .unwrap();
    (
        Simulation::new(
            world,
            Agenda::new(32).unwrap(),
            money,
            materials::Store::new(key).unwrap(),
            contracts::Book::new(key).unwrap(),
        )
        .unwrap(),
        actor,
    )
}

fn tasks(shared: bool, draws: u64, actor: darkworld_kernel_probe::entity::EntityId) -> Vec<Task> {
    (0..TASKS as u64)
        .map(|i| {
            let first = if shared { 1 } else { i * 2 + 1 };
            let from = AccountId(first);
            let to = AccountId(first + 1);
            let id = l::TxId {
                source: 10,
                serial: i + 1,
            };
            Task {
                id: TaskId(i + 1),
                phase: 1,
                after: vec![],
                access: Access {
                    writes: [Key::Account(from), Key::Account(to)].into_iter().collect(),
                    ..Access::default()
                },
                handler: Arc::new(move |view| {
                    let Some(Some(Row::Account(_, _, available))) = view.row(Key::Account(from))
                    else {
                        return Err("missing account".into());
                    };
                    let mut score = mix(SEED ^ id.serial ^ available.raw());
                    for draw in 0..draws {
                        score = mix(score ^ draw);
                    }
                    let mut plan = Plan::new(id, actor, "scheduled transfer");
                    plan.economy = Economy::Direct {
                        money: Some(l::Authorized {
                            tx: l::Transaction {
                                id,
                                actor,
                                reason: l::Reason::Trade,
                                memo: "settlement".into(),
                                legs: vec![l::Leg::Transfer {
                                    from,
                                    to,
                                    amount: Money::new(1 + score % 4),
                                }],
                            },
                            approvers: [actor].into_iter().collect(),
                        }),
                        goods: None,
                    };
                    Ok(Some(Intent::Direct(Box::new(plan))))
                }),
            }
        })
        .collect()
}

fn main() {
    println!("workload,seed,tasks,draws,workers,repeat,profiled,elapsed_ns,waves,accepted,rejected,projected_rows,plan_ns,projection_ns,dispatch_ns,wait_ns,work_ns,queue_ns,merge_ns,prepare_ns,commit_ns");
    for (name, shared, draws) in [
        ("light", false, 8),
        ("heavy", false, 65_536),
        ("high_conflict", true, 256),
    ] {
        let mut baseline = None;
        for workers in WORKERS {
            let mut scheduler = Scheduler::new(workers).unwrap();
            let (_, actor) = fixture(shared);
            let mut tasks = tasks(shared, draws, actor);
            if workers != 1 {
                tasks.reverse();
            }
            for repeat in 0..=REPEATS + 1 {
                let (mut sim, _) = fixture(shared);
                let mut meter = Profiler::default();
                let basis = sim.basis();
                let profiled = repeat == REPEATS + 1;
                let start = WallClock::now();
                let trace = if profiled {
                    scheduler.run_profiled(&mut sim, basis, &tasks, &mut meter)
                } else {
                    scheduler.run(&mut sim, basis, &tasks)
                }
                .unwrap();
                let elapsed = start.elapsed().as_nanos();
                let waves = trace.last().unwrap().wave + 1;
                let accepted = trace
                    .iter()
                    .filter(|row| matches!(row.outcome, Outcome::Committed(_)))
                    .count();
                let rejected = trace
                    .iter()
                    .filter(|row| matches!(row.outcome, Outcome::Rejected(_)))
                    .count();
                assert_eq!(accepted + rejected, TASKS);
                let state = save::encode(&sim).unwrap();
                if let Some((prior, reference)) = &baseline {
                    assert_eq!(prior, &trace);
                    assert_eq!(reference, &state);
                } else {
                    baseline = Some((trace, state));
                }
                if repeat != 0 {
                    let ns = |phase| meter.stats(phase).total_ns;
                    println!("{name},{SEED},{TASKS},{draws},{workers},{repeat},{profiled},{elapsed},{waves},{accepted},{rejected},{},{},{},{},{},{},{},{},{},{}",
                        meter.projected_rows, ns(Phase::PlanWaves), ns(Phase::Projection), ns(Phase::Dispatch),
                        ns(Phase::WaitReplies), ns(Phase::HandlerWork), ns(Phase::QueueDelay), ns(Phase::MergeReplies),
                        ns(Phase::PrepareTransaction), ns(Phase::CommitTransaction));
                }
            }
        }
    }
}
