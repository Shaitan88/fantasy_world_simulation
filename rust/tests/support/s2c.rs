use crate::data;
use darkworld_kernel_probe::composite::{CompositePlan, WatchAt};
use darkworld_kernel_probe::timeline::EventKey;

#[path = "watch.rs"]
mod watch_action;
pub use watch_action::watch;

pub fn mixed_with_deadline(units: u64) -> (CompositePlan, EventKey) {
    let mut plan = data::mixed(units);
    plan.operations
        .push(watch(plan.id, 3, 12, 1, 3, WatchAt::Deadline));
    (plan, data::event(3, 0).key)
}
