use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::queue::WorkItem;
use crate::routine::{ExecutionPermit, Routine, RoutineMetadata, RoutineState, WaitReason};
use crate::scheduler::Scheduler;
use crate::stack::{GoInspiredOptions, StackBackend, StackConfig};

#[test]
fn work_stealing_migrates_routine_and_reuses_receiving_worker_cache() -> Result<(), Box<dyn Error>>
{
    let config = StackConfig::new(32 * 1024)?;
    let backend = Arc::new(StackBackend::go_inspired_with_options(
        config,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?);
    let manager = match backend.as_ref() {
        StackBackend::GoInspired(manager) => manager.clone(),
        StackBackend::Fixed(_) => return Err("expected Go-inspired backend".into()),
    };
    let scheduler = Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let victim = *processors.get(1).ok_or("victim Processor missing")?;

    let first = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    first.publish()?;
    let mut first_item = WorkItem::new(first, || {});
    let first_completion = first_item.take_completion_handle().ok_or("first completion handle missing")?;
    scheduler.enqueue_local(victim, first_item)?;
    assert_eq!(scheduler.run_until_idle(1)?, 1);
    first_completion.join()?;

    let nested_allocation_succeeded = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&nested_allocation_succeeded);
    let worker_backend = Arc::clone(&backend);
    let second = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    second.publish()?;
    let mut second_item = WorkItem::new(second, move || {
        if let Ok(nested) = Routine::new_with_backend(&worker_backend, RoutineMetadata::new()) {
            drop(nested);
            observed.store(true, Ordering::Release);
        }
    });
    let second_completion = second_item.take_completion_handle().ok_or("second completion handle missing")?;
    scheduler.submit(second_item)?;
    assert_eq!(scheduler.run_until_idle(1)?, 1);
    second_completion.join()?;
    assert!(nested_allocation_succeeded.load(Ordering::Acquire));

    let snapshot = scheduler.metrics_snapshot()?;
    assert!(snapshot.selected.stealing >= 1);
    scheduler.shutdown()?;

    let metrics = manager.metrics()?;
    assert_eq!(metrics.active_stacks, 0);
    assert!(metrics.cache_hits >= 1);
    Ok(())
}

#[test]
fn wake_racing_with_wait_registration_is_published_once() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Scheduler::new(2, 8, 8, 8)?;
    let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    routine.publish()?;

    let observed_routine = routine.clone();
    let executions = Arc::new(AtomicUsize::new(0));
    let observed_executions = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        ExecutionPermit::wait_current(WaitReason::External).expect("stackful wait");
        observed_executions.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    let waker_routine = routine.clone();
    let waker = std::thread::spawn(move || -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match waker_routine.state().map_err(|error| error.to_string())? {
                RoutineState::Waiting => return waker_routine.wake().map_err(|error| error.to_string()),
                RoutineState::Dead => return Err("routine completed before entering Waiting".into()),
                _ if Instant::now() < deadline => std::thread::yield_now(),
                state => return Err(format!("routine did not enter Waiting; last state: {state:?}")),
            }
        }
    });

    assert_eq!(scheduler.run_until_idle(1)?, 1);
    waker.join().map_err(|_| "wake thread panicked")??;
    assert_eq!(routine.state()?, RoutineState::Runnable);
    assert_eq!(scheduler.run_until_idle(1)?, 1);
    completion.join()?;
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(observed_routine.state()?, RoutineState::Dead);
    assert!(observed_routine.wake().is_err(), "a second wake must not republish a completed routine");
    assert_eq!(scheduler.queued_len()?, 0);
    scheduler.shutdown()?;
    Ok(())
}


#[test]
fn idle_pump_cannot_miss_a_wakeup_notification() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(Scheduler::new(2, 8, 8, 8)?);
    let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    routine.publish()?;

    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        ExecutionPermit::wait_current(WaitReason::External).expect("stackful wait");
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item.take_completion_handle().ok_or("completion handle missing")?;

    let runner_scheduler = Arc::clone(&scheduler);
    let runner = std::thread::spawn(move || runner_scheduler.run_until_shutdown());
    let waker_routine = routine.clone();
    let waker = std::thread::spawn(move || -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match waker_routine.state().map_err(|error| error.to_string())? {
                RoutineState::Waiting => return waker_routine.wake().map_err(|error| error.to_string()),
                RoutineState::Dead => return Err("routine completed before entering Waiting".into()),
                _ if Instant::now() < deadline => std::thread::yield_now(),
                state => return Err(format!("routine did not enter Waiting; last state: {state:?}")),
            }
        }
    });

    scheduler.submit(item)?;
    completion.join()?;
    waker.join().map_err(|_| "wake thread panicked")??;
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, RoutineState::Dead);
    scheduler.shutdown()?;
    runner.join().map_err(|_| "idle pump panicked")??;
    Ok(())
}
