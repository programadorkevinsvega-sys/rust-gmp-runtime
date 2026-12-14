use std::error::Error;

use super::published;

#[test]
fn parked_worker_wakes_executes_and_reports_consistent_metrics() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::queue::WorkItem;
    use crate::stack::{StackBackend, StackConfig};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(1, 4, 4, 4)?;
    let initial = scheduler.metrics_snapshot()?;
    assert_eq!(initial.workers.parked, 1);
    assert_eq!(initial.workers.park_transitions, 1);
    assert_eq!(initial.workers.wake_transitions, 0);
    assert_eq!(initial.queues.total, 0);

    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(published(&stacks)?, move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    // Publication wakes the parked worker and it executes the item
    // autonomously. Completion is the synchronization point.
    assert!(completion.join().is_ok());
    let parked_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while scheduler.metrics_snapshot()?.workers.parked != 1
        && std::time::Instant::now() < parked_deadline
    {
        std::thread::yield_now();
    }
    assert_eq!(executions.load(Ordering::SeqCst), 1);

    let completed = scheduler.metrics_snapshot()?;
    assert_eq!(completed.queues.total, 0);
    assert_eq!(completed.selected.injection, 1);
    assert_eq!(completed.dispatches.attempted, 1);
    assert_eq!(completed.dispatches.completed, 1);
    assert_eq!(completed.dispatches.failed, 0);
    assert_eq!(completed.dispatches_by_machine, vec![1]);
    assert_eq!(completed.workers.parked, 1);
    assert_eq!(completed.workers.park_transitions, 2);
    assert_eq!(completed.workers.wake_transitions, 1);
    assert_eq!(completed.workers.completed_dispatches, 1);
    Ok(())
}

#[test]
fn idle_scheduler_does_not_generate_worker_wakeups() -> Result<(), Box<dyn Error>> {
    let scheduler = super::super::super::Scheduler::new(2, 2, 2, 2)?;
    // Repeated observation of an idle pool must not manufacture wakeups.
    for _ in 0..16 {
        let observed = scheduler.metrics_snapshot()?;
        assert_eq!(observed.queues.total, 0);
        std::thread::yield_now();
    }
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.workers.parked, 2);
    assert_eq!(snapshot.workers.wake_transitions, 0);
    assert_eq!(snapshot.workers.park_transitions, 2);
    assert_eq!(snapshot.dispatches.attempted, 0);
    assert_eq!(snapshot.queues.total, 0);
    Ok(())
}

#[test]
fn shutdown_wakes_and_joins_parked_workers() -> Result<(), Box<dyn Error>> {
    let scheduler = super::super::super::Scheduler::new(2, 2, 2, 2)?;
    scheduler.shutdown()?;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.workers.parked, 0);
    assert_eq!(snapshot.workers.stopping_or_terminated, 2);
    assert_eq!(snapshot.workers.wake_transitions, 0);
    Ok(())
}
