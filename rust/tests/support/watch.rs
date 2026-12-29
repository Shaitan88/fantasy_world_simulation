use super::data;
use darkworld_kernel_probe::composite::{
    Action, Local, OpId, Operation, PlanId, Reference, WatchAt,
};

pub fn watch(
    plan: PlanId,
    id: u32,
    producer: u32,
    slot: u16,
    serial: u64,
    when: WatchAt,
) -> Operation {
    let source = OpId(producer);
    let mut op = data::operation(
        id,
        Action::Watch {
            key: data::event(serial, 0).key,
            obligation: Reference::Local(Local::new(plan, source, slot)),
            phase: 1,
            when,
        },
    );
    op.dependencies.push(source);
    op
}
