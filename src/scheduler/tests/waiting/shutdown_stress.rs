use std::error::Error;

use crate::queue::WorkItem;
use crate::routine::{ExecutionPermit, RoutineMetadata, RoutineState, WaitReason};
use crate::stack::{StackBackend, StackConfig};

use super::super::super::Scheduler;

#[test]
fn shutdown_cancels_one_thousand_live_stackful_waiters_without_leaks() -> Result<(), Box<dyn Error>>
{
    use crate::queue::WorkItemError;

    const WAITERS: usize = 1_000;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 2_048, 2_048, 2_048)?;
    let mut routines = Vec::with_capacity(WAITERS);
    let mut completions = Vec::with_capacity(WAITERS);

    for _ in 0..WAITERS {
        let routine = crate::routine::Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let mut item = WorkItem::new(routine.clone(), || {
            ExecutionPermit::wait_current(WaitReason::External)
                .expect("routine must enter stackful Waiting");
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("waiting completion handle missing")?,
        );
        scheduler.submit(item)?;
        routines.push(routine);
    }

    assert_eq!(scheduler.run_until_idle(WAITERS)?, WAITERS);
    assert!(
        routines
            .iter()
            .all(|routine| routine.state().ok() == Some(RoutineState::Waiting))
    );
    scheduler.shutdown()?;

    for completion in completions {
        assert!(matches!(
            completion.join(),
            Err(WorkItemError::Cancelled(_))
        ));
    }
    assert!(
        routines
            .iter()
            .all(|routine| routine.state().ok() == Some(RoutineState::Dead))
    );
    assert_eq!(scheduler.queued_len()?, 0);
    drop(routines);
    Ok(())
}
