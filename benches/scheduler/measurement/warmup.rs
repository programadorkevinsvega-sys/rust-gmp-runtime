use std::error::Error;

use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::StackBackend;

use super::super::workload::{admit, prepare_work, verify_execution_count};
use super::watchdog::run_dispatch_with_watchdog;

pub(super) fn run_batch(
    scheduler: &Scheduler,
    stacks: &StackBackend,
    task_count: usize,
) -> Result<(), Box<dyn Error>> {
    eprintln!("scheduler progress stage=warmup-prepare-start tasks={task_count}");
    let prepared = prepare_work(scheduler, stacks, task_count)?;
    eprintln!("scheduler progress stage=warmup-admit-start tasks={task_count}");
    for (item, admission) in prepared.items {
        admit(scheduler, item, admission)?;
    }
    eprintln!("scheduler progress stage=warmup-dispatch-start tasks={task_count}");
    let dispatched = run_dispatch_with_watchdog(scheduler, task_count, "warmup")?;
    eprintln!(
        "scheduler progress stage=warmup-dispatch-complete tasks={task_count} dispatched={dispatched}"
    );
    if dispatched != task_count {
        return Err(format!("warm-up dispatched {dispatched}/{task_count} tasks").into());
    }
    eprintln!("scheduler progress stage=warmup-join-start tasks={task_count}");
    for completion in prepared.completions {
        completion.join()?;
    }
    eprintln!("scheduler progress stage=warmup-join-complete tasks={task_count}");
    verify_execution_count(&prepared.executions, task_count)
}
