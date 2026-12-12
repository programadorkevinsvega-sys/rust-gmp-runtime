use std::error::Error;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

fn join_thread<T>(
    handle: std::thread::JoinHandle<Result<T, String>>,
    thread_name: &str,
) -> Result<T, String> {
    match handle.join() {
        Ok(result) => result,
        Err(payload) => {
            let message = if let Some(message) = payload.downcast_ref::<String>() {
                message.as_str()
            } else if let Some(message) = payload.downcast_ref::<&'static str>() {
                *message
            } else {
                "non-string panic payload"
            };
            Err(format!("{thread_name} panicked: {message}"))
        }
    }
}

use crate::queue::WorkItem;
use crate::routine::{ExecutionPermit, Routine, RoutineMetadata, RoutineState, WaitReason};
use crate::scheduler::Scheduler;
use crate::stack::{StackBackend, StackConfig};

#[test]
fn wake_racing_with_wait_registration_is_published_once() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Scheduler::new(2, 8, 8, 8)?;
    let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    routine.publish()?;

    let observed_routine = routine.clone();
    let executions = Arc::new(AtomicUsize::new(0));
    let observed_executions = Arc::clone(&executions);
    let wait_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_wait_errors = Arc::clone(&wait_errors);
    let mut item = WorkItem::new(routine.clone(), move || {
        if let Err(error) = ExecutionPermit::wait_current(WaitReason::External) {
            match observed_wait_errors.lock() {
                Ok(mut errors) => errors.push(error.to_string()),
                Err(poison) => poison.into_inner().push(error.to_string()),
            }
        }
        observed_executions.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    let waker_routine = routine.clone();
    let waker = std::thread::spawn(move || -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match waker_routine.state().map_err(|error| format!("{error}"))? {
                RoutineState::Waiting => {
                    waker_routine.wake().map_err(|error| format!("{error}"))?;
                    return Ok(());
                }
                RoutineState::Dead => {
                    return Err("routine completed before entering Waiting".into());
                }
                RoutineState::Created
                | RoutineState::Runnable
                | RoutineState::Running
                | RoutineState::Syscall
                    if Instant::now() < deadline =>
                {
                    std::thread::yield_now();
                }
                state @ RoutineState::Created
                | state @ RoutineState::Runnable
                | state @ RoutineState::Running
                | state @ RoutineState::Syscall => {
                    return Err(format!(
                        "routine did not enter Waiting; last state: {state:?}"
                    ));
                }
            }
        }
    });

    assert_eq!(scheduler.run_until_idle(1)?, 1);
    join_thread(waker, "wake thread").map_err(std::io::Error::other)?;
    let recorded_wait_errors = match wait_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_wait_errors.is_empty(),
        "stackful waits returned errors: {recorded_wait_errors:?}"
    );
    assert_eq!(routine.state()?, RoutineState::Runnable);
    assert_eq!(scheduler.run_until_idle(1)?, 1);
    completion.join()?;
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(observed_routine.state()?, RoutineState::Dead);
    assert!(
        observed_routine.wake().is_err(),
        "a second wake must not republish a completed routine"
    );
    assert_eq!(scheduler.queued_len()?, 0);
    scheduler.shutdown()?;
    Ok(())
}
