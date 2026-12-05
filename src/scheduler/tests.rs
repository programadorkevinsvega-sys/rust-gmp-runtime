use std::error::Error;

use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackBackend, StackConfig};

use super::AdmissionQueues;

fn published(stacks: &StackBackend) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn scheduler_admission_owns_separate_global_and_injection_capacity() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let first = published(&stacks)?;
    let second = published(&stacks)?;
    admission.admit_global(WorkItem::without_payload(first))?;
    admission.admit_injection(WorkItem::without_payload(second))?;
    assert_eq!(admission.global_len()?, 1);
    assert_eq!(admission.injection_len()?, 1);
    assert!(admission.take_global()?.is_some());
    assert!(admission.take_injection()?.is_some());
    Ok(())
}

#[test]
fn global_and_injection_overflow_return_the_original_work_item() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    admission.admit_global(WorkItem::without_payload(published(&stacks)?))?;
    admission.admit_injection(WorkItem::without_payload(published(&stacks)?))?;

    let global_rejection = admission
        .admit_global(WorkItem::without_payload(published(&stacks)?))
        .unwrap_err();
    assert!(matches!(
        global_rejection.error(),
        QueueError::Full { capacity: 1 }
    ));
    assert_eq!(
        global_rejection.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );

    let injection_rejection = admission
        .admit_injection(WorkItem::without_payload(published(&stacks)?))
        .unwrap_err();
    assert!(matches!(
        injection_rejection.error(),
        QueueError::Full { capacity: 1 }
    ));
    assert_eq!(
        injection_rejection.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );
    Ok(())
}

#[test]
fn scheduler_claims_and_dispatches_one_shot_work_to_a_machine() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::Scheduler::new(1, 4, 4, 4)?;
    assert_eq!(scheduler.worker_count(), 1);
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle should be available")?;

    scheduler.submit(item)?;
    assert_eq!(scheduler.queued_len()?, 1);
    assert!(scheduler.dispatch_one()?);
    assert!(!scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn scheduler_requeues_yields_once_and_migrates_continuations_between_workers() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use crate::routine::ExecutionPermit;

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = super::Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        for _ in 0..4 {
            observed.fetch_add(1, Ordering::SeqCst);
            if observed.load(Ordering::SeqCst) < 4 {
                ExecutionPermit::yield_current().expect("cooperative scheduler yield");
            }
        }
    });
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    assert!(scheduler.dispatch_one()?);
    let duplicate = WorkItem::new(routine.clone(), || {});
    let rejected = scheduler.submit(duplicate).unwrap_err();
    assert!(matches!(rejected.error(), QueueError::DuplicateRoutine(_) | QueueError::RoutineAlreadyStarted(_)));

    assert_eq!(scheduler.run_until_idle(8)?, 3);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 4);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.queues.continuations, 0);
    assert_eq!(metrics.dispatches.attempted, 4);
    assert!(metrics.selected.continuations >= 3);
    assert!(metrics.dispatches_by_machine.iter().filter(|count| **count > 0).count() >= 2);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn scheduler_suspends_and_wakes_a_stackful_routine() -> Result<(), Box<dyn Error>> {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use crate::routine::{ExecutionPermit, WaitReason};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = super::Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        observed.fetch_add(1, Ordering::SeqCst);
        ExecutionPermit::wait_current(WaitReason::Synchronization)
            .expect("routine must suspend until wake");
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    assert!(scheduler.dispatch_one()?);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Waiting);
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(scheduler.queued_len()?, 0);

    routine.wake()?;
    assert!(routine.wake().is_err(), "a second wake must not publish twice");
    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 2);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn wake_racing_with_wait_registration_is_not_lost() -> Result<(), Box<dyn Error>> {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use crate::routine::{ExecutionPermit, WaitReason};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = super::Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let wake_target = routine.clone();
    let waker = std::thread::spawn(move || {
        loop {
            match wake_target.state() {
                Ok(crate::routine::RoutineState::Waiting) => {
                    wake_target.wake().expect("wake racing with scheduler registration");
                    break;
                }
                Ok(crate::routine::RoutineState::Dead) => panic!("routine terminated before wait"),
                Err(error) => panic!("routine state unavailable while racing wait registration: {error}"),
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
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    assert!(scheduler.dispatch_one()?);
    waker.join().map_err(|error| format!("waker thread panicked: {error:?}"))?;
    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}


#[test]
fn scheduler_shutdown_cancels_waiting_routines_and_resolves_completion() -> Result<(), Box<dyn Error>> {
    use crate::routine::{ExecutionPermit, WaitReason, RoutineState};
    use crate::queue::WorkItemError;

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = super::Scheduler::new(1, 4, 4, 4)?;
    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {
        ExecutionPermit::wait_current(WaitReason::External).expect("external wait");
    });
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;
    scheduler.submit(item)?;
    assert!(scheduler.dispatch_one()?);
    assert_eq!(routine.state()?, RoutineState::Waiting);

    scheduler.shutdown()?;
    assert!(matches!(completion.join(), Err(WorkItemError::Cancelled(_))));
    assert_eq!(routine.state()?, RoutineState::Dead);
    Ok(())
}


#[test]
fn idle_scheduler_pump_is_notified_when_a_waiting_routine_wakes() -> Result<(), Box<dyn Error>> {
    use std::sync::{mpsc, Arc};
    use std::time::Duration;
    use crate::routine::{ExecutionPermit, WaitReason, RoutineState};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Arc::new(super::Scheduler::new(2, 8, 8, 8)?);
    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {
        ExecutionPermit::wait_current(WaitReason::External).expect("external wait");
    });
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;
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
    pump.join().map_err(|error| format!("scheduler pump panicked: {error:?}"))??;
    Ok(())
}

#[test]
fn scheduler_for_host_uses_reported_parallelism() -> Result<(), Box<dyn Error>> {
    let expected_workers = std::thread::available_parallelism()?.get();
    let scheduler = super::Scheduler::for_host(1, 1, 1)?;

    assert_eq!(scheduler.worker_count(), expected_workers);
    scheduler.shutdown()?;
    Ok(())
}

#[path = "tests/f5_2.rs"]
mod f5_2;

#[path = "tests/f5_3.rs"]
mod f5_3;

#[path = "tests/f5_4.rs"]
mod f5_4;

#[path = "tests/stack_backend.rs"]
mod stack_backend;
