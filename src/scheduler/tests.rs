use std::error::Error;

use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

use super::AdmissionQueues;

fn published(stacks: &StackManager) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn scheduler_admission_owns_separate_global_and_injection_capacity() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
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
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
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

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::Scheduler::new(1, 4, 4, 4)?;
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
fn local_queue_is_selected_and_dispatched() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::Scheduler::new(2, 4, 4, 4)?;
    let processor = scheduler.processor_ids().next().ok_or("processor missing")?;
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
    let scheduler = super::Scheduler::new(2, 4, 4, 4)?;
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
    use std::sync::{Arc, Barrier};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::Scheduler::new(2, 4, 4, 4)?);
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));

    let first_count = Arc::clone(&executions);
    let mut first = WorkItem::new(routine.clone(), move || {
        first_count.fetch_add(1, Ordering::SeqCst);
    });
    let first_completion = first.take_completion_handle().ok_or("first completion missing")?;
    scheduler.enqueue_local(scheduler.processor_ids().next().ok_or("processor missing")?, first)?;

    let second_count = Arc::clone(&executions);
    let mut second = WorkItem::new(routine.clone(), move || {
        second_count.fetch_add(1, Ordering::SeqCst);
    });
    let second_completion = second.take_completion_handle().ok_or("second completion missing")?;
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
    assert!(first_thread.join().map_err(|_| "first dispatcher panicked")??);
    assert!(second_thread.join().map_err(|_| "second dispatcher panicked")??);
    let outcomes = [first_completion.join(), second_completion.join()];
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn shutdown_closes_admission_and_is_idempotent() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let mut scheduler = super::Scheduler::new(1, 2, 2, 2)?;
    scheduler.shutdown()?;
    scheduler.shutdown()?;

    let routine = published(&stacks)?;
    let item = WorkItem::without_payload(routine);
    let rejection = scheduler.submit(item).unwrap_err();
    assert!(matches!(rejection.error(), QueueError::SchedulerClosed));
    assert!(matches!(scheduler.dispatch_one(), Err(super::SchedulerError::Shutdown)));
    Ok(())
}


#[test]
fn rotating_queue_sources_prevent_global_work_starvation() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::Scheduler::new(1, 4, 4, 4)?;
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
