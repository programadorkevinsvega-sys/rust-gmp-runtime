use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::queue::WorkItem;
use crate::routine::{Routine, RoutineMetadata};
use crate::scheduler::Scheduler;
use crate::stack::{GoInspiredOptions, StackBackend, StackConfig};

#[test]
fn work_stealing_migrates_routine_and_reuses_receiving_worker_cache()
-> Result<(), Box<dyn Error>> {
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

    // This stack is allocated by the submitting thread, then its WorkItem is
    // stolen by the other Processor and its final Routine owner is dropped by
    // the receiving Machine worker.
    let first = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    first.publish()?;
    let mut first_item = WorkItem::new(first, || {});
    let first_completion = first_item
        .take_completion_handle()
        .ok_or("first completion handle missing")?;
    scheduler.enqueue_local(victim, first_item)?;
    assert_eq!(scheduler.run_until_idle(1)?, 1);
    first_completion.join()?;

    // The next item is dispatched to the same Machine. Its entry allocates a
    // fresh Routine on that worker, which must hit the cache populated when
    // the migrated first Routine was released.
    let nested_allocation_succeeded = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&nested_allocation_succeeded);
    let worker_backend = Arc::clone(&backend);
    let second = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    second.publish()?;
    let mut second_item = WorkItem::new(second, move || {
        if let Ok(nested) =
            Routine::new_with_backend(&worker_backend, RoutineMetadata::new())
        {
            drop(nested);
            observed.store(true, Ordering::Release);
        }
    });
    let second_completion = second_item
        .take_completion_handle()
        .ok_or("second completion handle missing")?;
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
