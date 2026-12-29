use darkworld_kernel_probe::composite::{
    Action, CompositePlan, ExecuteError, Local, LocalInput, OpId, Operation, PlanError, PlanId,
    Reference, WatchAt, MAX_DEPENDENCIES, MAX_LOCAL_PORTS, MAX_OPERATIONS,
};
use darkworld_kernel_probe::contracts::{self as c, AgreementId, ObligationId};
use darkworld_kernel_probe::entity::{EntityId, Kind, WorldKey};
use darkworld_kernel_probe::ledger::{AccountId, TxId};
use darkworld_kernel_probe::simulation::{self as s, Economy, Mode, Plan, QueueIntent};
use darkworld_kernel_probe::time::Instant;
use darkworld_kernel_probe::timeline::{Disposition, Edit, EventKey, EventKind, EventSpec};
use darkworld_kernel_probe::world::{Presence, Structural, World};
use darkworld_kernel_probe::{ledger, materials, save, timeline};

const MID: &[u8] = include_bytes!("../../fixtures/checkpoint_v1_mid.bin");

fn entity(n: u64) -> EntityId {
    EntityId::from_raw(n).unwrap()
}

fn transaction(serial: u64) -> TxId {
    TxId { source: 89, serial }
}

fn envelope(operations: Vec<Operation>) -> CompositePlan {
    CompositePlan {
        id: PlanId {
            world: WorldKey::new(1),
            transaction: transaction(1),
        },
        actor: entity(4),
        memo: "composite".into(),
        operations,
    }
}

fn spawn(key: u64) -> Action {
    Action::Structural(Structural::Spawn {
        key,
        kind: Kind::Character,
        name: "Apprentice".into(),
        presence: Presence::Unknown,
    })
}

fn op(id: u32, dependencies: &[u32]) -> Operation {
    let mut op = Operation::new(OpId(id), spawn(u64::from(id)));
    op.dependencies = dependencies.iter().copied().map(OpId).collect();
    op
}

fn validate_error(operations: Vec<Operation>, expected: PlanError) {
    assert_eq!(envelope(operations).validate().unwrap_err(), expected);
}

#[test]
fn canonical_order_with_ready_ties_and_permuted_inputs() {
    let mut operations = vec![op(2, &[8, 4]), op(8, &[]), op(1, &[4]), op(4, &[])];
    for _ in 0..operations.len() {
        for reverse in [false, true] {
            let mut input = operations.clone();
            if reverse {
                input.reverse();
                input.iter_mut().for_each(|op| op.dependencies.reverse());
            }
            let validated = envelope(input).validate().unwrap();
            assert_eq!(
                validated
                    .operations()
                    .iter()
                    .map(|op| op.id.0)
                    .collect::<Vec<_>>(),
                [4, 1, 8, 2]
            );
            assert_eq!(validated.operations()[3].dependencies, [OpId(4), OpId(8)]);
        }
        operations.rotate_left(1);
    }
}

#[test]
fn malformed_graph_and_header() {
    validate_error(vec![op(0, &[])], PlanError::InvalidOperation);
    validate_error(
        vec![op(1, &[]), op(1, &[])],
        PlanError::DuplicateOperation(OpId(1)),
    );
    validate_error(
        vec![op(1, &[2]), op(2, &[3])],
        PlanError::UnknownDependency(OpId(2), OpId(3)),
    );
    validate_error(
        vec![op(1, &[2, 2]), op(2, &[])],
        PlanError::DuplicateDependency(OpId(1), OpId(2)),
    );
    validate_error(vec![op(1, &[1])], PlanError::Cycle);
    validate_error(
        vec![op(1, &[2]), op(2, &[3]), op(3, &[1]), op(4, &[])],
        PlanError::Cycle,
    );
    let mut plan = envelope(Vec::new());
    plan.id.transaction.serial = 0;
    assert_eq!(plan.validate().unwrap_err(), PlanError::InvalidHeader);
}

#[test]
fn local_reference_requires_ancestor_even_if_producer_is_earlier() {
    let scope = envelope(Vec::new()).id;
    let mut consumer = op(3, &[]);
    consumer
        .inputs
        .push(LocalInput::Entity(Local::new(scope, OpId(1), 0)));
    validate_error(
        vec![op(1, &[]), consumer.clone()],
        PlanError::UnorderedLocal(OpId(3), OpId(1)),
    );
    consumer.dependencies = vec![OpId(2)];
    envelope(vec![consumer, op(2, &[1]), op(1, &[])])
        .validate()
        .unwrap();
    let mut same = op(3, &[]);
    same.inputs
        .push(LocalInput::Entity(Local::new(scope, OpId(3), 0)));
    validate_error(vec![same], PlanError::UnorderedLocal(OpId(3), OpId(3)));
}

#[test]
fn local_reference_checks_plan_world_slot_and_kind() {
    let scope = envelope(Vec::new()).id;
    let mut consumer = op(2, &[1]);
    let foreign = [
        PlanId {
            world: WorldKey::new(2),
            ..scope
        },
        PlanId {
            transaction: transaction(2),
            ..scope
        },
    ];
    for origin in foreign {
        consumer.inputs = vec![LocalInput::Entity(Local::new(origin, OpId(1), 0))];
        validate_error(
            vec![op(1, &[]), consumer.clone()],
            PlanError::ForeignLocal(OpId(2)),
        );
    }
    for (producer, slot) in [(OpId(9), 0), (OpId(1), 1)] {
        consumer.inputs = vec![LocalInput::Entity(Local::new(scope, producer, slot))];
        validate_error(
            vec![op(1, &[]), consumer.clone()],
            PlanError::UnknownOutput(producer, slot),
        );
    }
    consumer.inputs = vec![LocalInput::Account(Local::<AccountId>::new(
        scope,
        OpId(1),
        0,
    ))];
    validate_error(
        vec![op(1, &[]), consumer],
        PlanError::OutputKind(OpId(1), 0),
    );
}

#[test]
fn contract_and_material_outputs_have_distinct_typed_slots() {
    let scope = envelope(Vec::new()).id;
    let command = c::Command {
        id: scope.transaction,
        actor: entity(4),
        memo: "loan".into(),
        approvers: Default::default(),
        action: c::Action::OpenLoan {
            agreement: c::Agreement {
                id: AgreementId(3),
                a: entity(4),
                b: entity(5),
                label: "loan".into(),
            },
            promise: c::Promise {
                id: ObligationId(6),
                debtor: entity(4),
                creditor: entity(5),
                terms: c::Terms::Money(ledger::CurrencyId(1)),
                amount: 10,
                due: Instant::new(9),
            },
            from: AccountId(1),
            to: AccountId(2),
            principal: 10,
        },
    };
    let loan = Operation::new(OpId(9), Action::Economy(Economy::Contract(command)));
    let item = Operation::new(
        OpId(6),
        Action::Economy(Economy::Direct {
            money: None,
            goods: Some(materials::Transaction {
                id: scope.transaction,
                actor: entity(4),
                memo: "item".into(),
                operations: vec![materials::Operation::Individualize {
                    from: materials::LotId(1),
                    new_lot: materials::LotId(2),
                    item: darkworld_kernel_probe::property::ItemId(1),
                    label: "Seal".into(),
                    owner: entity(4),
                    maker: None,
                }],
                approvers: Default::default(),
            }),
        }),
    );
    let mut watch = Operation::new(
        OpId(1),
        Action::Watch {
            key: EventKey {
                source: 89,
                serial: 1,
            },
            obligation: Reference::Local(Local::new(scope, OpId(9), 1)),
            phase: 1,
            when: WatchAt::Deadline,
        },
    );
    watch.dependencies = vec![OpId(9), OpId(6)];
    watch.inputs = vec![
        LocalInput::Agreement(Local::new(scope, OpId(9), 0)),
        LocalInput::Lot(Local::new(scope, OpId(6), 0)),
        LocalInput::Item(Local::new(scope, OpId(6), 1)),
    ];
    let plan = envelope(vec![watch.clone(), loan.clone(), item])
        .validate()
        .unwrap();
    assert_eq!(plan.operations()[2].id, OpId(1));
    assert_eq!(
        plan.into_legacy().unwrap_err(),
        PlanError::UnsupportedLegacy
    );
    watch.dependencies = vec![OpId(9)];
    watch.inputs.clear();
    if let Action::Watch { obligation, .. } = &mut watch.action {
        *obligation = Reference::Local(Local::new(scope, OpId(9), 0));
    }
    validate_error(vec![watch, loan], PlanError::OutputKind(OpId(9), 0));
}

#[test]
fn repeated_writes_to_same_event_need_declared_order() {
    let key = EventKey {
        source: 89,
        serial: 1,
    };
    let edit = Action::Queue(Edit::Cancel(key));
    let first = Operation::new(OpId(1), edit.clone());
    let mut second = Operation::new(OpId(2), edit);
    validate_error(
        vec![second.clone(), first.clone()],
        PlanError::UnorderedWrite(OpId(2), OpId(1)),
    );
    second.dependencies.push(OpId(1));
    assert_eq!(
        envelope(vec![second, first])
            .validate()
            .unwrap()
            .into_legacy()
            .unwrap_err(),
        PlanError::UnsupportedLegacy,
    );
}

#[test]
fn bounded_graph_including_transitive_reference_at_outer_limit() {
    let scope = envelope(Vec::new()).id;
    let count = MAX_OPERATIONS as u32;
    let mut chain = vec![op(1, &[])];
    chain.extend((2..=count).map(|id| op(id, &[id - 1])));
    chain[count as usize - 1]
        .inputs
        .push(LocalInput::Entity(Local::new(scope, OpId(1), 0)));
    assert_eq!(
        envelope(chain.clone())
            .validate()
            .unwrap()
            .operations()
            .len(),
        MAX_OPERATIONS
    );
    chain.push(op(count + 1, &[count]));
    validate_error(chain, PlanError::OperationLimit);
    validate_error(
        vec![op(1, &vec![2; MAX_DEPENDENCIES + 1])],
        PlanError::DependencyLimit,
    );
    let mut excess = op(1, &[]);
    excess.inputs = vec![LocalInput::Entity(Local::new(scope, OpId(1), 0)); MAX_LOCAL_PORTS];
    validate_error(vec![excess], PlanError::LocalPortLimit);
}

fn fixture_mode(sim: &s::Simulation) -> Mode {
    Mode::Event {
        ticket: sim.agenda().peek_due(Instant::new(100)).unwrap().unwrap(),
        disposition: Disposition::Stop,
    }
}

#[test]
fn legacy_adapter_preserves_receipts_and_checkpoint_bytes() {
    let mut normal = save::decode(MID, None).unwrap();
    let mut composite = save::decode(MID, None).unwrap();
    for serial in 1..=3 {
        let mut plan = Plan::new(transaction(serial), entity(4), "legacy equivalence");
        if serial == 1 {
            plan.structural.push(match spawn(71) {
                Action::Structural(spawn) => spawn,
                _ => unreachable!(),
            });
            plan.queue.push(QueueIntent::Raw(Edit::Schedule(EventSpec {
                key: EventKey {
                    source: 89,
                    serial: 1,
                },
                at: Instant::new(101),
                phase: 1,
                kind: EventKind::Signal,
                subject: Some(entity(4)),
                repeat: None,
            })));
            plan.queue.push(QueueIntent::Inspect {
                key: EventKey {
                    source: 89,
                    serial: 2,
                },
                obligation: ObligationId(1),
                at: Instant::new(102),
                phase: 1,
            });
        } else if serial == 3 {
            plan.economy = Economy::Contract(c::Command {
                id: plan.id,
                actor: plan.actor,
                memo: "partial payment".into(),
                approvers: [entity(5)].into_iter().collect(),
                action: c::Action::Pay {
                    obligation: ObligationId(1),
                    from: AccountId(1),
                    to: AccountId(2),
                    amount: 20,
                    hold: None,
                },
            });
        }
        let adapted = CompositePlan::from_legacy(composite.key(), plan.clone()).unwrap();
        let receipt = normal
            .execute(normal.basis(), fixture_mode(&normal), plan)
            .unwrap();
        assert_eq!(
            composite
                .execute_composite(composite.basis(), fixture_mode(&composite), adapted)
                .unwrap(),
            receipt
        );
        assert_eq!(
            save::encode(&normal).unwrap(),
            save::encode(&composite).unwrap()
        );
    }
}

#[test]
fn rejected_graph_or_lowering_keeps_state_and_does_not_consume_tx_id() {
    let mut sim = save::decode(MID, None).unwrap();
    let before = save::encode(&sim).unwrap();
    let basis = sim.basis();
    let mode = fixture_mode(&sim);
    let mut foreign = envelope(vec![]);
    foreign.id.world = WorldKey::new(2);
    let economy = Action::Economy(Economy::None);
    for (plan, expected) in [
        (
            envelope(vec![op(1, &[1])]),
            ExecuteError::Plan(PlanError::Cycle),
        ),
        (foreign, ExecuteError::Simulation(s::Error::WorldMismatch)),
        (
            envelope(vec![
                Operation::new(OpId(1), economy.clone()),
                Operation::new(OpId(2), economy),
            ]),
            ExecuteError::Plan(PlanError::UnsupportedLegacy),
        ),
    ] {
        assert_eq!(sim.execute_composite(basis, mode, plan), Err(expected));
        assert_eq!(save::encode(&sim).unwrap(), before);
    }
    let mut invalid = envelope(vec![op(1, &[])]);
    invalid.actor = entity(7);
    assert_eq!(
        sim.execute_composite(basis, mode, invalid),
        Err(ExecuteError::Simulation(s::Error::Reference))
    );
    assert_eq!(save::encode(&sim).unwrap(), before);
    let receipt = sim
        .execute_composite(basis, mode, envelope(vec![op(1, &[])]))
        .unwrap();
    assert_eq!(receipt.id, transaction(1));
    let mut control = save::decode(MID, None).unwrap();
    let clean_receipt = control
        .execute_composite(
            control.basis(),
            fixture_mode(&control),
            envelope(vec![op(1, &[])]),
        )
        .unwrap();
    assert_eq!(receipt, clean_receipt);
    assert_eq!(save::encode(&sim).unwrap(), save::encode(&control).unwrap());
}

#[test]
fn legacy_zero_world_and_empty_plan_remain_representable() {
    let world_key = WorldKey::new(0);
    let mut world = World::new(world_key);
    let actor = world
        .spawn(
            Kind::Character,
            "Settler",
            Presence::Unknown,
            Instant::new(0),
        )
        .unwrap();
    let mut sim = s::Simulation::new(
        world,
        timeline::Agenda::new(16).unwrap(),
        ledger::Ledger::new(world_key).unwrap(),
        materials::Store::new(world_key).unwrap(),
        c::Book::new(world_key).unwrap(),
    )
    .unwrap();
    let legacy = Plan::new(transaction(1), actor, "advance time");
    let composite = CompositePlan::from_legacy(world_key, legacy).unwrap();
    assert_eq!(
        sim.execute_composite(
            sim.basis(),
            Mode::Idle {
                at: Instant::new(1)
            },
            composite
        )
        .unwrap()
        .at,
        Instant::new(1)
    );
}
