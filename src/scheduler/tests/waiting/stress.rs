use std::error::Error;

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::super::Scheduler;
use super::super::published;

#[test]
#[expect(
    clippy::panic,
    reason = "intentional routine panic verifies scheduler panic recovery"
)]
fn scheduler_captures_routine_panic_without_killing_worker() -> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{RoutineCompletion, RoutineRunError, RoutineState};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(2, 8, 8, 8)?;
    let panicked = published(&stacks)?;
    let mut panic_item = WorkItem::new(panicked.clone(), || {
        std::panic::panic_any("intentional resumable routine panic");
    });
    let panic_completion = panic_item
        .take_completion_handle()
        .ok_or("panic completion handle missing")?;
    scheduler.submit(panic_item)?;
    assert!(scheduler.dispatch_one()?);
    assert!(matches!(
        panic_completion.join(),
        Err(WorkItemError::Execution(RoutineRunError::Panicked(_)))
    ));
    assert_eq!(panicked.state()?, RoutineState::Dead);
    assert_eq!(panicked.completion()?, Some(RoutineCompletion::Panicked));

    let recovered = published(&stacks)?;
    let mut recovery_item = WorkItem::new(recovered.clone(), || {});
    let recovery_completion = recovery_item
        .take_completion_handle()
        .ok_or("recovery completion handle missing")?;
    scheduler.submit(recovery_item)?;
    assert!(scheduler.dispatch_one()?);
    assert!(recovery_completion.join().is_ok());
    assert_eq!(recovered.state()?, RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn wake_racing_with_shutdown_never_strands_a_runnable_continuation() -> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{ExecutionPermit, RoutineError, RoutineState, WaitReason};
    use std::sync::{Arc, Barrier, Mutex};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Arc::new(Scheduler::new(2, 8, 8, 8)?);
    let routine = published(&stacks)?;
    let wait_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_wait_errors = Arc::clone(&wait_errors);
    let mut item = WorkItem::new(routine.clone(), move || {
        if let Err(error) = ExecutionPermit::wait_current(WaitReason::External) {
            match observed_wait_errors.lock() {
                Ok(mut errors) => errors.push(error.to_string()),
                Err(poison) => poison.into_inner().push(error.to_string()),
            }
        }
    });
    let completion = item
        .take_completion_handle()
        .ok_or("shutdown-race completion handle missing")?;
    scheduler.submit(item)?;
    assert!(scheduler.dispatch_one()?);
    assert_eq!(routine.state()?, RoutineState::Waiting);

    let barrier = Arc::new(Barrier::new(3));
    let wake_routine = routine.clone();
    let wake_barrier = Arc::clone(&barrier);
    let waker = std::thread::spawn(move || {
        wake_barrier.wait();
        match wake_routine.wake() {
            Ok(()) => Ok(true),
            Err(RoutineError::InvalidTransition {
                current: RoutineState::Dead,
                requested: RoutineState::Runnable,
            }) => Ok(false),
            Err(error) => Err(format!("wake failed during shutdown race: {error}")),
        }
    });
    let shutdown_scheduler = Arc::clone(&scheduler);
    let shutdown_barrier = Arc::clone(&barrier);
    let shutdown = std::thread::spawn(move || {
        shutdown_barrier.wait();
        shutdown_scheduler.shutdown()
    });

    barrier.wait();
    let wake_won = waker
        .join()
        .map_err(|payload| format!("waker thread panicked: {payload:?}"))?
        .map_err(std::io::Error::other)?;
    shutdown
        .join()
        .map_err(|error| format!("shutdown thread panicked: {error:?}"))??;

    assert!(matches!(
        completion.join(),
        Err(WorkItemError::Cancelled(_))
    ));
    assert_eq!(
        routine.state()?,
        RoutineState::Dead,
        "shutdown did not complete after wake_won={wake_won}"
    );
    let recorded_errors = match wait_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "shutdown-race waits returned errors: {recorded_errors:?}"
    );
    assert_eq!(scheduler.queued_len()?, 0);
    Ok(())
}

#[test]
fn scheduler_stress_runs_many_routines_with_independent_continuations() -> Result<(), Box<dyn Error>>
{
    use crate::routine::ExecutionPermit;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    const ROUTINES: usize = 1024;
    const YIELDS_PER_ROUTINE: usize = 3;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 2048, 2048, 2048)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let yield_errors = Arc::new(Mutex::new(Vec::new()));
    let mut routines = Vec::with_capacity(ROUTINES);
    let mut completions = Vec::with_capacity(ROUTINES);

    for _ in 0..ROUTINES {
        let routine = published(&stacks)?;
        let observed = Arc::clone(&executions);
        let observed_yield_errors = Arc::clone(&yield_errors);
        let mut item = WorkItem::new(routine.clone(), move || {
            for _ in 0..YIELDS_PER_ROUTINE {
                observed.fetch_add(1, Ordering::Relaxed);
                if let Err(error) = ExecutionPermit::yield_current() {
                    match observed_yield_errors.lock() {
                        Ok(mut errors) => errors.push(error.to_string()),
                        Err(poison) => poison.into_inner().push(error.to_string()),
                    }
                }
            }
            observed.fetch_add(1, Ordering::Relaxed);
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("routine completion handle missing")?,
        );
        scheduler.submit(item)?;
        routines.push(routine);
    }

    assert_eq!(
        scheduler.run_until_idle(ROUTINES * (YIELDS_PER_ROUTINE + 1))?,
        ROUTINES * (YIELDS_PER_ROUTINE + 1)
    );
    for completion in completions {
        assert!(completion.join().is_ok());
    }
    assert_eq!(
        executions.load(Ordering::Relaxed),
        ROUTINES * (YIELDS_PER_ROUTINE + 1)
    );
    let recorded_errors = match yield_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "stress yields returned errors: {recorded_errors:?}"
    );
    for routine in routines {
        assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    }
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(
        metrics.dispatches.attempted,
        (ROUTINES * (YIELDS_PER_ROUTINE + 1)) as u64
    );
    assert_eq!(metrics.queues.continuations, 0);
    scheduler.shutdown()?;
    Ok(())
}
