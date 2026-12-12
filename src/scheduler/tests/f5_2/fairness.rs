//! Regression coverage for worker-owned queue-source fairness.

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::published;

#[test]
fn workers_service_local_injection_and_global_queues() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let owner = *processors.first().ok_or("owner processor missing")?;
    let peer = *processors.get(1).ok_or("peer processor missing")?;

    let counts = (0..4)
        .map(|_| Arc::new(AtomicUsize::new(0)))
        .collect::<Vec<_>>();
    let mut completions = Vec::new();

    for (source, processor) in [(0, owner), (3, peer)] {
        let observed = Arc::clone(&counts[source]);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        scheduler.enqueue_local(processor, item)?;
    }

    for (source, publish) in [
        (1, SchedulerPublish::Injection),
        (2, SchedulerPublish::Global),
    ] {
        let observed = Arc::clone(&counts[source]);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        match publish {
            SchedulerPublish::Injection => scheduler.submit(item)?,
            SchedulerPublish::Global => scheduler.publish(item)?,
        }
    }

    assert_eq!(scheduler.run_until_idle(4)?, 4);

    for completion in completions {
        assert!(completion.join().is_ok());
    }
    for count in counts {
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
    assert_eq!(scheduler.queued_len()?, 0);
    Ok(())
}

#[test]
fn worker_owned_stealing_avoids_scheduler_processor_steals() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 64, 64, 64)?;
    let owner = scheduler
        .processor_ids()
        .next()
        .ok_or("owner processor missing")?;
    let executions = Arc::new(AtomicUsize::new(0));
    let mut completions = Vec::with_capacity(64);

    for _ in 0..64 {
        let observed = Arc::clone(&executions);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_micros(100));
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("completion handle missing")?,
        );
        scheduler.enqueue_local(owner, item)?;
    }

    assert_eq!(scheduler.run_until_idle(64)?, 64);
    for completion in completions {
        assert!(completion.join().is_ok());
    }

    let snapshot = scheduler.metrics_snapshot()?;
    let machines = scheduler.worker_snapshots()?;
    let worker_steals = machines
        .iter()
        .map(|worker| worker.steal_successes)
        .sum::<u64>();
    let worker_attempts = machines
        .iter()
        .map(|worker| worker.steal_attempts)
        .sum::<u64>();
    let worker_failures = machines
        .iter()
        .map(|worker| worker.steal_failures)
        .sum::<u64>();
    assert_eq!(executions.load(Ordering::SeqCst), 64);
    assert_eq!(
        snapshot.steals.attempted, worker_attempts,
        "scheduler snapshot must aggregate worker steal attempts"
    );
    assert!(
        worker_steals > 0,
        "workers must steal the queued WorkItems from peer runqueues"
    );
    assert_eq!(snapshot.steals.successful, worker_steals);
    assert_eq!(snapshot.steals.failed, worker_failures);
    assert_eq!(snapshot.selected.stealing, worker_steals);
    Ok(())
}

enum SchedulerPublish {
    Injection,
    Global,
}
