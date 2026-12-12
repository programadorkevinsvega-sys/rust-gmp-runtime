use std::error::Error;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use super::published;
use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

#[test]
fn metrics_report_worker_owned_ingress_and_peer_steals() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;

    // Occupy both native workers so the queue-source snapshot is deterministic
    // even though the pool starts dispatching immediately after construction.
    let entered = Arc::new(Barrier::new(3));
    let release = Arc::new(Barrier::new(3));
    let mut blocker_completions = Vec::with_capacity(2);
    for _ in 0..2 {
        let task_entered = Arc::clone(&entered);
        let task_release = Arc::clone(&release);
        let mut blocker = WorkItem::new(published(&stacks)?, move || {
            task_entered.wait();
            task_release.wait();
        });
        blocker_completions.push(
            blocker
                .take_completion_handle()
                .ok_or("blocker completion missing")?,
        );
        scheduler.submit(blocker)?;
    }
    entered.wait();

    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let ingress_owner = *processors.first().ok_or("worker ingress owner missing")?;
    let before = scheduler.metrics_snapshot()?;
    let workers_before = scheduler.worker_snapshots()?;
    assert_eq!(before.queues.total, 0);

    // enqueue_local is a placement hint for a worker-owned Injector shard,
    // not publication into Processor::LocalQueue.
    let mut completions = Vec::with_capacity(3);
    let mut local_item = WorkItem::new(published(&stacks)?, || {});
    completions.push(
        local_item
            .take_completion_handle()
            .ok_or("completion missing")?,
    );
    scheduler.enqueue_local(ingress_owner, local_item)?;

    let mut injection_item = WorkItem::new(published(&stacks)?, || {});
    completions.push(
        injection_item
            .take_completion_handle()
            .ok_or("completion missing")?,
    );
    scheduler.submit(injection_item)?;

    let mut global_item = WorkItem::new(published(&stacks)?, || {});
    completions.push(
        global_item
            .take_completion_handle()
            .ok_or("completion missing")?,
    );
    scheduler.publish(global_item)?;

    let queued = scheduler.metrics_snapshot()?;
    assert_eq!(queued.queues.local, vec![0, 0]);
    assert_eq!(queued.queues.injection, 2);
    assert_eq!(queued.queues.global, 1);
    assert_eq!(queued.queues.total, 3);

    release.wait();
    for completion in blocker_completions {
        assert!(completion.join().is_ok());
    }
    for completion in completions {
        assert!(completion.join().is_ok());
    }
    wait_until_workers_parked(&scheduler, Duration::from_secs(5))?;

    let mut final_item = WorkItem::new(published(&stacks)?, || {});
    let final_completion = final_item
        .take_completion_handle()
        .ok_or("completion missing")?;
    scheduler.enqueue_local(ingress_owner, final_item)?;
    assert!(final_completion.join().is_ok());
    wait_until_workers_parked(&scheduler, Duration::from_secs(5))?;

    let snapshot = scheduler.metrics_snapshot()?;
    let workers_after = scheduler.worker_snapshots()?;
    assert_eq!(snapshot.selected.local, 0);
    assert_eq!(snapshot.selected.injection - before.selected.injection, 3);
    assert_eq!(snapshot.selected.global - before.selected.global, 1);
    assert_eq!(
        snapshot.selected.stealing - before.selected.stealing,
        snapshot.steals.successful - before.steals.successful
    );
    assert_eq!(
        snapshot.dispatches.attempted - before.dispatches.attempted,
        4
    );
    assert_eq!(
        snapshot.dispatches.completed - before.dispatches.completed,
        4
    );
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(
        snapshot.dispatches_by_machine.iter().sum::<u64>()
            - before.dispatches_by_machine.iter().sum::<u64>(),
        4
    );
    assert_eq!(snapshot.queues.total, 0);
    assert_eq!(
        snapshot.steals.attempted,
        workers_after
            .iter()
            .map(|worker| worker.steal_attempts)
            .sum()
    );
    assert_eq!(
        snapshot.steals.successful,
        workers_after
            .iter()
            .map(|worker| worker.steal_successes)
            .sum()
    );
    assert_eq!(
        snapshot.steals.failed,
        workers_after
            .iter()
            .map(|worker| worker.steal_failures)
            .sum()
    );
    assert_eq!(workers_before.len(), workers_after.len());
    Ok(())
}

fn wait_until_workers_parked(
    scheduler: &super::super::super::Scheduler,
    timeout: Duration,
) -> Result<(), Box<dyn Error>> {
    let expected_workers = scheduler.worker_snapshots()?.len();
    let deadline = Instant::now() + timeout;
    loop {
        let snapshot = scheduler.metrics_snapshot()?;
        if snapshot.workers.parked == expected_workers && snapshot.queues.total == 0 {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "workers did not return to idle: parked={} expected={} queued={}",
                snapshot.workers.parked, expected_workers, snapshot.queues.total
            )
            .into());
        }
        std::thread::yield_now();
    }
}
