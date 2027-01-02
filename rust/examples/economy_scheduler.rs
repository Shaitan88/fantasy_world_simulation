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

fn fixture(pairs: u64) -> (Simulation, darkworld_kernel_probe::entity::EntityId) {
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
    for i in 1..=pairs * 2 {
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

fn transfer_amount(seed: u64, serial: u64, available: u64, draws: u64) -> u64 {
    let mut score = mix(seed ^ serial ^ available);
    for draw in 0..draws {
        score = mix(score ^ draw);
    }
    1 + score % 4
}

fn tasks(
    count: u64,
    pairs: u64,
    seed: u64,
    draws: u64,
    actor: darkworld_kernel_probe::entity::EntityId,
) -> Vec<Task> {
    (0..count)
        .map(|i| {
            let first = 2 * (i % pairs) + 1;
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
                                    amount: Money::new(transfer_amount(
                                        seed,
                                        id.serial,
                                        available.raw(),
                                        draws,
                                    )),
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

fn verify_balances(
    sim: &Simulation,
    count: u64,
    pairs: u64,
    seed: u64,
    draws: u64,
    trace: &[darkworld_kernel_probe::economy_scheduler::Trace],
) {
    let mut balances = vec![240; usize::try_from(pairs).unwrap()];
    let mut outcomes: Vec<_> = trace.iter().collect();
    outcomes.sort_unstable_by_key(|row| row.id);
    assert_eq!(u64::try_from(outcomes.len()), Ok(count));
    for (serial, row) in (1..=count).zip(outcomes) {
        assert_eq!(row.id, TaskId(serial));
        let pair = usize::try_from((serial - 1) % pairs).unwrap();
        let available = &mut balances[pair];
        let amount = transfer_amount(seed, serial, *available, draws);
        match available.checked_sub(amount) {
            Some(left) => {
                assert!(matches!(row.outcome, Outcome::Committed(_)));
                *available = left;
            }
            None => assert!(matches!(row.outcome, Outcome::Rejected(_))),
        }
    }
    for (i, left) in (0..pairs).zip(balances) {
        assert_eq!(
            sim.money().balance(AccountId(2 * i + 1)),
            Some(Money::new(left))
        );
        assert_eq!(
            sim.money().balance(AccountId(2 * i + 2)),
            Some(Money::new(240 - left))
        );
    }
    assert_eq!(
        sim.money().supply(l::CurrencyId(1)),
        Some(u128::from(pairs) * 240)
    );
}

fn main() {
    let scale = std::env::args().nth(1).as_deref() == Some("--s8");
    let seeds: &[u64] = if scale { &[1, 42, 99, 2026] } else { &[SEED] };
    let count = if scale {
        2048
    } else {
        u64::try_from(TASKS).unwrap()
    };
    let cases = if scale {
        [
            ("independent", count, 64),
            ("sharded_conflict", 8, 64),
            ("single_pair", 1, 64),
        ]
    } else {
        [
            ("light", count, 8),
            ("heavy", count, 65_536),
            ("high_conflict", 1, 256),
        ]
    };
    let worker_counts = if scale { &WORKERS[..4] } else { &WORKERS[..] };
    println!("workload,seed,tasks,draws,workers,repeat,profiled,elapsed_ns,waves,accepted,rejected,projected_rows,plan_ns,projection_ns,dispatch_ns,wait_ns,work_ns,queue_ns,merge_ns,prepare_ns,commit_ns");
    for &seed in seeds {
        for (name, pairs, draws) in cases {
            let mut baseline = None;
            for &workers in worker_counts {
                let mut scheduler = Scheduler::new(workers).unwrap();
                let (_, actor) = fixture(pairs);
                let mut tasks = tasks(count, pairs, seed, draws, actor);
                match workers {
                    1 => {}
                    4 if scale => tasks.rotate_left(17),
                    8 if scale => {
                        tasks.sort_unstable_by_key(|task| (mix(seed ^ task.id.0), task.id))
                    }
                    _ => tasks.reverse(),
                }
                for repeat in 0..=REPEATS + 1 {
                    let (mut sim, _) = fixture(pairs);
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
                    assert_eq!(u64::try_from(accepted + rejected), Ok(count));
                    if scale {
                        verify_balances(&sim, count, pairs, seed, draws, &trace);
                    }
                    let state = save::encode(&sim).unwrap();
                    if let Some((prior, reference)) = &baseline {
                        assert_eq!(prior, &trace);
                        assert_eq!(reference, &state);
                    } else {
                        baseline = Some((trace, state));
                    }
                    if repeat != 0 {
                        let ns = |phase| meter.stats(phase).total_ns;
                        println!("{name},{seed},{count},{draws},{workers},{repeat},{profiled},{elapsed},{waves},{accepted},{rejected},{},{},{},{},{},{},{},{},{},{}",
                        meter.projected_rows, ns(Phase::PlanWaves), ns(Phase::Projection), ns(Phase::Dispatch),
                        ns(Phase::WaitReplies), ns(Phase::HandlerWork), ns(Phase::QueueDelay), ns(Phase::MergeReplies),
                        ns(Phase::PrepareTransaction), ns(Phase::CommitTransaction));
                    }
                }
            }
        }
    }
}
