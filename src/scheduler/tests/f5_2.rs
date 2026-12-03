use std::error::Error;

use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

fn published(stacks: &StackManager) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn local_queue_is_selected_and_dispatched() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(2, 4, 4, 4)?;
    let processor = scheduler
        .processor_ids()
        .next()
        .ok_or("processor missing")?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item.take_completion_handle().ok_or("completion missing")?;

    scheduler.enqueue_local(processor, item)?;
    assert_eq!(scheduler.run_until_idle(4)?, 1);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn idle_processor_steals_one_item_from_another_local_queue() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let victim = *processors.get(1).ok_or("victim processor missing")?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine, move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item.take_completion_handle().ok_or("completion missing")?;

    scheduler.enqueue_local(victim, item)?;
    assert_eq!(scheduler.run_until_idle(1)?, 1);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn concurrent_duplicate_routine_entries_execute_exactly_once() -> Result<(), Box<dyn Error>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::Scheduler::new(2, 4, 4, 4)?);
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));

    let first_count = Arc::clone(&executions);
    let mut first = WorkItem::new(routine.clone(), move || {
        first_count.fetch_add(1, Ordering::SeqCst);
    });
    let first_completion = first
        .take_completion_handle()
        .ok_or("first completion missing")?;
    scheduler.enqueue_local(
        scheduler
            .processor_ids()
            .next()
            .ok_or("processor missing")?,
        first,
    )?;

    let second_count = Arc::clone(&executions);
    let mut second = WorkItem::new(routine.clone(), move || {
        second_count.fetch_add(1, Ordering::SeqCst);
    });
    let second_completion = second
        .take_completion_handle()
        .ok_or("second completion missing")?;
    scheduler.submit(second)?;

    let barrier = Arc::new(Barrier::new(3));
    let first_scheduler = Arc::clone(&scheduler);
    let first_barrier = Arc::clone(&barrier);
    let first_thread = std::thread::spawn(move || {
        first_barrier.wait();
        first_scheduler.dispatch_one()
    });
    let second_scheduler = Arc::clone(&scheduler);
    let second_barrier = Arc::clone(&barrier);
    let second_thread = std::thread::spawn(move || {
        second_barrier.wait();
        second_scheduler.dispatch_one()
    });

    barrier.wait();
    assert!(
        first_thread
            .join()
            .map_err(|_| "first dispatcher panicked")??
    );
    assert!(
        second_thread
            .join()
            .map_err(|_| "second dispatcher panicked")??
    );
    let outcomes = [first_completion.join(), second_completion.join()];
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn shutdown_closes_admission_and_is_idempotent() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(1, 2, 2, 2)?;
    scheduler.shutdown()?;
    scheduler.shutdown()?;

    let routine = published(&stacks)?;
    let item = WorkItem::without_payload(routine);
    let rejection = scheduler.submit(item).unwrap_err();
    assert!(matches!(rejection.error(), QueueError::SchedulerClosed));
    assert!(matches!(
        scheduler.dispatch_one(),
        Err(super::super::SchedulerError::Shutdown)
    ));
    Ok(())
}

#[test]
fn rotating_queue_sources_prevent_global_work_starvation() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(1, 4, 4, 4)?;
    let global_executions = Arc::new(AtomicUsize::new(0));

    for _ in 0..2 {
        let routine = published(&stacks)?;
        let item = WorkItem::new(routine, || {});
        scheduler.submit(item)?;
    }

    let observed = Arc::clone(&global_executions);
    let global = WorkItem::new(published(&stacks)?, move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    scheduler.publish(global)?;

    assert_eq!(scheduler.run_until_idle(3)?, 3);
    assert_eq!(global_executions.load(Ordering::SeqCst), 1);
    Ok(())
}



#[test]
fn shutdown_waits_for_in_flight_dispatch_before_stopping_workers() -> Result<(), Box<dyn Error>> {
    use std::sync::{Arc, Barrier, mpsc};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::Scheduler::new(1, 2, 2, 2)?);
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));

    let task_entered = Arc::clone(&entered);
    let task_release = Arc::clone(&release);
    let item = WorkItem::new(published(&stacks)?, move || {
        task_entered.wait();
        task_release.wait();
    });
    scheduler.submit(item)?;

    let dispatch_scheduler = Arc::clone(&scheduler);
    let dispatch_thread = std::thread::spawn(move || dispatch_scheduler.dispatch_one());
    entered.wait();

    let (shutdown_sender, shutdown_receiver) = mpsc::channel();
    let shutdown_scheduler = Arc::clone(&scheduler);
    let shutdown_thread = std::thread::spawn(move || {
        let result = shutdown_scheduler.shutdown();
        drop(shutdown_sender.send(result));
    });

    assert!(shutdown_receiver.try_recv().is_err());
    release.wait();
    assert!(
        dispatch_thread
            .join()
            .map_err(|_| "dispatcher panicked")??
    );
    shutdown_thread
        .join()
        .map_err(|_| "shutdown thread panicked")?;
    assert!(shutdown_receiver.recv()?.is_ok());
    Ok(())
}
