use std::error::Error;

use crate::queue::{WorkItem, WorkItemError};
use crate::stack::{StackBackend, StackConfig};

use super::super::Scheduler;
use super::published;

#[test]
fn scheduler_suspends_and_wakes_a_stackful_routine() -> Result<(), Box<dyn Error>> {
    use crate::routine::{ExecutionPermit, WaitReason};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        observed.fetch_add(1, Ordering::SeqCst);
        ExecutionPermit::wait_current(WaitReason::Synchronization)
            .expect("routine must suspend until wake");
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    assert!(scheduler.dispatch_one()?);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Waiting);
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(scheduler.queued_len()?, 0);

    routine.wake()?;
    assert!(
        routine.wake().is_err(),
        "a second wake must not publish twice"
    );
    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 2);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn wake_racing_with_wait_registration_is_not_lost() -> Result<(), Box<dyn Error>> {
    use crate::routine::{ExecutionPermit, WaitReason};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let wake_target = routine.clone();
    let waker = std::thread::spawn(move || {
        loop {
            match wake_target.state() {
                Ok(crate::routine::RoutineState::Waiting) => {
                    wake_target
                        .wake()
                        .expect("wake racing with scheduler registration");
                    break;
                }
                Ok(crate::routine::RoutineState::Dead) => panic!("routine terminated before wait"),
                Err(error) => {
                    panic!("routine state unavailable while racing wait registration: {error}")
                }
                _ => std::thread::yield_now(),
            }
        }
    });
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        ExecutionPermit::wait_current(WaitReason::External).expect("external wait");
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    assert!(scheduler.dispatch_one()?);
    waker
        .join()
        .map_err(|error| format!("waker thread panicked: {error:?}"))?;
    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn scheduler_shutdown_cancels_waiting_routines_and_resolves_completion()
-> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{ExecutionPermit, RoutineState, WaitReason};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(1, 4, 4, 4)?;
    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {
        ExecutionPermit::wait_current(WaitReason::External).expect("external wait");
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;
    assert!(scheduler.dispatch_one()?);
    assert_eq!(routine.state()?, RoutineState::Waiting);

    scheduler.shutdown()?;
    assert!(matches!(
        completion.join(),
        Err(WorkItemError::Cancelled(_))
    ));
    assert_eq!(routine.state()?, RoutineState::Dead);
    Ok(())
}

#[test]
fn idle_scheduler_pump_is_notified_when_a_waiting_routine_wakes() -> Result<(), Box<dyn Error>> {
    use crate::routine::{ExecutionPermit, RoutineState, WaitReason};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Arc::new(Scheduler::new(2, 8, 8, 8)?);
    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {
        ExecutionPermit::wait_current(WaitReason::External).expect("external wait");
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    let pump_scheduler = Arc::clone(&scheduler);
    let pump = std::thread::spawn(move || pump_scheduler.run_until_shutdown());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while routine.state()? != RoutineState::Waiting && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(routine.state()?, RoutineState::Waiting);

    let (done_sender, done_receiver) = mpsc::channel();
    std::thread::spawn(move || {
        drop(done_sender.send(completion.join()));
    });
    routine.wake()?;
    assert!(done_receiver.recv_timeout(Duration::from_secs(5))?.is_ok());
    assert_eq!(routine.state()?, RoutineState::Dead);

    scheduler.shutdown()?;
    pump.join()
        .map_err(|error| format!("scheduler pump panicked: {error:?}"))??;
    Ok(())
}

#[test]
fn scheduler_captures_routine_panic_without_killing_worker() -> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{RoutineCompletion, RoutineState, RoutineRunError};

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
    assert_eq!(metrics.dispatches.attempted, YIELDS + 1);
    assert_eq!(metrics.queues.continuations, 0);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn wake_racing_with_shutdown_never_strands_a_runnable_continuation()
-> Result<(), Box<dyn Error>> {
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

    assert!(matches!(completion.join(), Err(WorkItemError::Cancelled(_))));
    assert_eq!(routine.state()?, RoutineState::Dead);
    assert_eq!(scheduler.queued_len()?, 0);
    Ok(())
}

#[test]
fn scheduler_stress_runs_many_routines_with_independent_continuations()
-> Result<(), Box<dyn Error>> {
    use crate::routine::ExecutionPermit;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const ROUTINES: usize = 128;
    const YIELDS_PER_ROUTINE: usize = 3;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 256, 256, 256)?;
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
        ROUTINES * (YIELDS_PER_ROUTINE + 1)
    );
    assert_eq!(metrics.queues.continuations, 0);
    scheduler.shutdown()?;
    Ok(())
}
