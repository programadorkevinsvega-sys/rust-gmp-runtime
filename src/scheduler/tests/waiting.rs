use std::error::Error;

use crate::queue::WorkItem;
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

#[path = "waiting/stress.rs"]
mod stress;

#[path = "waiting/migration.rs"]
mod migration;

#[path = "waiting/shutdown_stress.rs"]
mod shutdown_stress;

#[path = "waiting/resumable_panic_stress.rs"]
mod resumable_panic_stress;
