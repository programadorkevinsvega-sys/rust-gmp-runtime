use std::error::Error;

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::super::Scheduler;
use super::super::published;

#[test]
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
fn scheduler_survives_high_cardinality_of_repeated_yields() -> Result<(), Box<dyn Error>> {
    use crate::routine::ExecutionPermit;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const YIELDS: usize = 256;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 64, 64, 64)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        for _ in 0..YIELDS {
            observed.fetch_add(1, Ordering::Relaxed);
            ExecutionPermit::yield_current().expect("repeated cooperative yield");
        }
        observed.fetch_add(1, Ordering::Relaxed);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("stress completion handle missing")?;
    scheduler.submit(item)?;

    assert_eq!(scheduler.run_until_idle(YIELDS + 1)?, YIELDS + 1);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::Relaxed), YIELDS + 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.dispatches.attempted, (YIELDS + 1) as u64);
    assert_eq!(metrics.queues.continuations, 0);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn wake_racing_with_shutdown_never_strands_a_runnable_continuation() -> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{ExecutionPermit, RoutineState, WaitReason};
    use std::sync::{Arc, Barrier};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Arc::new(Scheduler::new(2, 8, 8, 8)?);
    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {
        ExecutionPermit::wait_current(WaitReason::External).expect("external wait");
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
        wake_routine.wake().is_ok()
    });
    let shutdown_scheduler = Arc::clone(&scheduler);
    let shutdown_barrier = Arc::clone(&barrier);
    let shutdown = std::thread::spawn(move || {
        shutdown_barrier.wait();
        shutdown_scheduler.shutdown()
    });

    barrier.wait();
    let _wake_won = waker
        .join()
        .map_err(|error| format!("waker thread panicked: {error:?}"))?;
    shutdown
        .join()
        .map_err(|error| format!("shutdown thread panicked: {error:?}"))??;

    assert!(matches!(
        completion.join(),
        Err(WorkItemError::Cancelled(_))
    ));
    assert_eq!(routine.state()?, RoutineState::Dead);
    assert_eq!(scheduler.queued_len()?, 0);
    Ok(())
}

#[test]
fn scheduler_stress_runs_many_routines_with_independent_continuations() -> Result<(), Box<dyn Error>>
{
    use crate::routine::ExecutionPermit;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const ROUTINES: usize = 1024;
    const YIELDS_PER_ROUTINE: usize = 3;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 2048, 2048, 2048)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let mut routines = Vec::with_capacity(ROUTINES);
    let mut completions = Vec::with_capacity(ROUTINES);

    for _ in 0..ROUTINES {
        let routine = published(&stacks)?;
        let observed = Arc::clone(&executions);
        let mut item = WorkItem::new(routine.clone(), move || {
            for _ in 0..YIELDS_PER_ROUTINE {
                observed.fetch_add(1, Ordering::Relaxed);
                ExecutionPermit::yield_current().expect("routine continuation yield");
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


#[test]
fn shutdown_cancels_one_thousand_live_stackful_waiters_without_leaks()
-> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{ExecutionPermit, RoutineMetadata, RoutineState, WaitReason};
    use crate::stack::StackBackend;
    use std::sync::Arc;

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
    assert!(routines.iter().all(|routine| routine.state().ok() == Some(RoutineState::Waiting)));
    scheduler.shutdown()?;

    for completion in completions {
        assert!(matches!(completion.join(), Err(WorkItemError::Cancelled(_))));
    }
    assert!(routines.iter().all(|routine| routine.state().ok() == Some(RoutineState::Dead)));
    assert_eq!(scheduler.queued_len()?, 0);
    drop(routines);
    Ok(())
}
