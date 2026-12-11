use std::error::Error;

use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackBackend, StackConfig};

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_owned()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn published(stacks: &StackBackend) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn local_queue_is_selected_and_dispatched() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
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
    assert_eq!(scheduler.queued_len()?, 1);
    assert_eq!(scheduler.run_until_idle(4)?, 1);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn worker_pool_executes_processor_local_work_exactly_once() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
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
    let workers = scheduler.worker_snapshots()?;
    let completed = workers
        .iter()
        .map(|worker| worker.completed_dispatches)
        .sum::<u64>();
    assert_eq!(
        completed, 1,
        "processor-local work must complete exactly once, whether run by its owner or stolen by a peer"
    );
    Ok(())
}

#[test]
fn concurrent_duplicate_routine_entries_execute_exactly_once() -> Result<(), Box<dyn Error>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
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
        first_thread.join().map_err(|payload| format!(
            "first dispatcher panicked: {}",
            panic_message(payload)
        ))??
    );
    assert!(
        second_thread.join().map_err(|payload| format!(
            "second dispatcher panicked: {}",
            panic_message(payload)
        ))??
    );
    let outcomes = [first_completion.join(), second_completion.join()];
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn shutdown_closes_admission_and_is_idempotent() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(1, 2, 2, 2)?;
    scheduler.shutdown()?;
    scheduler.shutdown()?;

    let routine = published(&stacks)?;
    let item = WorkItem::without_payload(routine);
    let Err(rejection) = scheduler.submit(item) else {
        return Err("shutdown admission accepted a work item".into());
    };
    assert!(matches!(rejection.error(), QueueError::AdmissionClosed));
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

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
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

#[path = "f5_2/fairness.rs"]
mod fairness;
#[path = "f5_2/publication.rs"]
mod publication;
#[path = "f5_2/shutdown.rs"]
mod shutdown;
