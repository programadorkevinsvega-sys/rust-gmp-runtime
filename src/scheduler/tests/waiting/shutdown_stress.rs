use std::error::Error;

use crate::queue::WorkItem;
use crate::routine::{ExecutionPermit, RoutineMetadata, RoutineState, WaitReason};
use crate::stack::{StackBackend, StackConfig};

use super::super::super::Scheduler;

#[test]
fn shutdown_cancels_one_thousand_live_stackful_waiters_without_leaks() -> Result<(), Box<dyn Error>>
{
    use crate::queue::WorkItemError;
    use std::sync::{Arc, Mutex};

    const WAITERS: usize = 1_000;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 2_048, 2_048, 2_048)?;
    let mut routines = Vec::with_capacity(WAITERS);
    let mut completions = Vec::with_capacity(WAITERS);
    let wait_errors = Arc::new(Mutex::new(Vec::new()));

    for _ in 0..WAITERS {
        let routine = crate::routine::Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let observed_wait_errors = Arc::clone(&wait_errors);
        let mut item = WorkItem::new(routine.clone(), move || {
            if let Err(error) = ExecutionPermit::wait_current(WaitReason::External) {
                match observed_wait_errors.lock() {
                    Ok(mut errors) => errors.push(error.to_string()),
                    Err(poison) => poison.into_inner().push(error.to_string()),
                }
            }
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("waiting completion handle missing")?,
        );
        scheduler.submit(item)?;
        routines.push(routine);
    }

    // Wait for every routine to reach Waiting on the actual worker path.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        if routines
            .iter()
            .all(|routine| routine.state().ok() == Some(RoutineState::Waiting))
        {
            break;
        }
        std::thread::yield_now();
    }
    assert!(
        routines
            .iter()
            .all(|routine| routine.state().ok() == Some(RoutineState::Waiting)),
        "not every submitted routine reached Waiting before shutdown"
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
    let recorded_errors = match wait_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "shutdown stress waits returned errors: {recorded_errors:?}"
    );
    drop(routines);
    Ok(())
}
