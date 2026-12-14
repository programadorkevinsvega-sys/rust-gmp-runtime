use std::error::Error;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::queue::{WorkItem, WorkItemError};
use crate::routine::{
    ExecutionPermit, Routine, RoutineCompletion, RoutineMetadata, RoutineRunError, RoutineState,
};
use crate::scheduler::Scheduler;
use crate::stack::{StackBackend, StackConfig};

#[test]
#[expect(
    clippy::panic,
    reason = "intentional resumed-routine panic verifies terminal panic handling"
)]
fn resumed_panics_are_terminal_and_do_not_strand_neighbor_continuations()
-> Result<(), Box<dyn Error>> {
    const ROUTINES: usize = 100;
    const YIELDS: usize = 2;
    const PANIC_EVERY: usize = 10;

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 256, 256, 256)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let yield_errors = Arc::new(Mutex::new(Vec::new()));
    let mut routines = Vec::with_capacity(ROUTINES);
    let mut completions = Vec::with_capacity(ROUTINES);

    for index in 0..ROUTINES {
        let routine = Routine::new_production(&stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let observed = Arc::clone(&executions);
        let observed_yield_errors = Arc::clone(&yield_errors);
        let should_panic = index % PANIC_EVERY == 0;
        let mut item = WorkItem::new(routine.clone(), move || {
            for _ in 0..YIELDS {
                observed.fetch_add(1, Ordering::Relaxed);
                if let Err(error) = ExecutionPermit::yield_current() {
                    match observed_yield_errors.lock() {
                        Ok(mut errors) => errors.push(error.to_string()),
                        Err(poison) => poison.into_inner().push(error.to_string()),
                    }
                }
            }
            observed.fetch_add(1, Ordering::Relaxed);
            if should_panic {
                std::panic::panic_any("panic after stackful continuation resume");
            }
        });
        completions.push((
            should_panic,
            item.take_completion_handle().ok_or("missing completion")?,
        ));
        scheduler.submit(item)?;
        routines.push(routine);
    }

    let expected_dispatches = ROUTINES * (YIELDS + 1);
    // Terminal completion handles synchronize the panic/resume stress; the
    // worker pool autonomously dispatches every resumed continuation.
    let recorded_errors = match yield_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "routine yields returned errors: {recorded_errors:?}"
    );

    let mut panicked = 0;
    let mut completed = 0;
    for (should_panic, completion) in completions {
        match completion.join() {
            Err(WorkItemError::Execution(RoutineRunError::Panicked(_))) if should_panic => {
                panicked += 1;
            }
            Ok(()) if !should_panic => completed += 1,
            other => return Err(format!("unexpected completion outcome: {other:?}").into()),
        }
    }

    assert_eq!(panicked, ROUTINES / PANIC_EVERY);
    assert_eq!(completed, ROUTINES - ROUTINES / PANIC_EVERY);
    assert_eq!(executions.load(Ordering::Relaxed), expected_dispatches);
    assert!(
        routines
            .iter()
            .all(|routine| routine.state().ok() == Some(RoutineState::Dead))
    );
    assert!(
        routines
            .iter()
            .filter(|routine| routine.completion().ok() == Some(Some(RoutineCompletion::Panicked)))
            .count()
            == panicked
    );
    assert_eq!(scheduler.queued_len()?, 0);
    scheduler.shutdown()?;
    Ok(())
}
