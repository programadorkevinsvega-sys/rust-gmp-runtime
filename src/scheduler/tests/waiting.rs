use std::error::Error;

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::Scheduler;
use super::published;

#[test]
fn wake_racing_with_wait_registration_is_not_lost() -> Result<(), Box<dyn Error>> {
    use crate::routine::{ExecutionPermit, WaitReason};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let wake_target = routine.clone();
    let waker = std::thread::spawn(move || -> Result<(), String> {
        loop {
            match wake_target.state() {
                Ok(crate::routine::RoutineState::Waiting) => {
                    wake_target.wake().map_err(|error| {
                        format!("wake racing with registration failed: {error}")
                    })?;
                    return Ok(());
                }
                Ok(crate::routine::RoutineState::Dead) => {
                    return Err("routine terminated before wait".into());
                }
                Ok(crate::routine::RoutineState::Created)
                | Ok(crate::routine::RoutineState::Runnable)
                | Ok(crate::routine::RoutineState::Running)
                | Ok(crate::routine::RoutineState::Syscall) => {
                    std::thread::yield_now();
                }
                Err(error) => {
                    return Err(format!(
                        "routine state unavailable while racing wait registration: {error}"
                    ));
                }
            }
        }
    });
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let wait_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_wait_errors = Arc::clone(&wait_errors);
    let mut item = WorkItem::new(routine.clone(), move || {
        if let Err(error) = ExecutionPermit::wait_current(WaitReason::External) {
            match observed_wait_errors.lock() {
                Ok(mut errors) => errors.push(error.to_string()),
                Err(poison) => poison.into_inner().push(error.to_string()),
            }
        }
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    assert!(scheduler.dispatch_one()?);
    waker.join().map_err(waiting_support::panic_message)??;
    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    let recorded_errors = match wait_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "racing external waits returned errors: {recorded_errors:?}"
    );
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn scheduler_shutdown_cancels_waiting_routines_and_resolves_completion()
-> Result<(), Box<dyn Error>> {
    use crate::queue::WorkItemError;
    use crate::routine::{ExecutionPermit, RoutineState, WaitReason};
    use std::sync::{Arc, Mutex};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(1, 4, 4, 4)?;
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
    let recorded_errors = match wait_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "shutdown waits returned errors: {recorded_errors:?}"
    );
    Ok(())
}

#[test]
fn autonomous_worker_pool_runs_submissions_and_wakeups_without_a_scheduler_pump()
-> Result<(), Box<dyn Error>> {
    use crate::routine::{ExecutionPermit, RoutineState, WaitReason};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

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
        .ok_or("completion handle missing")?;

    let worker_scheduler = Arc::clone(&scheduler);
    let worker_loop = std::thread::spawn(move || worker_scheduler.run_until_shutdown());
    // Publish after the worker pool has entered its continuous run mode. This
    // must wake workers directly; no caller-side run_until_idle pump is involved.
    scheduler.submit(item)?;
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
    let recorded_errors = match wait_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "pump waits returned errors: {recorded_errors:?}"
    );
    worker_loop
        .join()
        .map_err(|error| format!("worker loop panicked: {error:?}"))??;
    Ok(())
}

#[path = "waiting/stress.rs"]
mod stress;

#[path = "waiting/support.rs"]
mod waiting_support;

#[path = "waiting/migration.rs"]
mod migration;

#[path = "waiting/shutdown_stress.rs"]
mod shutdown_stress;

#[path = "waiting/resumable_panic_stress.rs"]
mod resumable_panic_stress;
