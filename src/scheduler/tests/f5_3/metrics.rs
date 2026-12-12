use std::error::Error;

use super::published;
use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

#[test]
fn metrics_report_worker_owned_ingress_and_peer_steals() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let ingress_owner = *processors.first().ok_or("worker ingress owner missing")?;

    // enqueue_local is a placement hint for a worker-owned Injector shard,
    // not publication into Processor::LocalQueue.
    scheduler.enqueue_local(
        ingress_owner,
        WorkItem::without_payload(published(&stacks)?),
    )?;
    scheduler.submit(WorkItem::without_payload(published(&stacks)?))?;
    scheduler.publish(WorkItem::without_payload(published(&stacks)?))?;

    let queued = scheduler.metrics_snapshot()?;
    assert_eq!(queued.queues.local, vec![0, 0]);
    assert_eq!(queued.queues.injection, 2);
    assert_eq!(queued.queues.global, 1);
    assert_eq!(queued.queues.total, 3);

    assert!(scheduler.dispatch_one()?);
    assert!(scheduler.dispatch_one()?);
    assert!(scheduler.dispatch_one()?);

    scheduler.enqueue_local(
        ingress_owner,
        WorkItem::without_payload(published(&stacks)?),
    )?;
    assert!(scheduler.dispatch_one()?);

    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.selected.local, 0);
    assert_eq!(snapshot.selected.injection, 3);
    assert_eq!(snapshot.selected.global, 1);
    assert_eq!(snapshot.selected.stealing, snapshot.steals.successful);
    assert_eq!(snapshot.dispatches.attempted, 4);
    assert_eq!(snapshot.dispatches.completed, 4);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(snapshot.dispatches_by_machine.iter().sum::<u64>(), 4);
    assert_eq!(snapshot.queues.total, 0);
    let workers = scheduler.worker_snapshots()?;
    assert_eq!(
        snapshot.steals.attempted,
        workers.iter().map(|worker| worker.steal_attempts).sum()
    );
    assert_eq!(
        snapshot.steals.successful,
        workers.iter().map(|worker| worker.steal_successes).sum()
    );
    assert_eq!(
        snapshot.steals.failed,
        workers.iter().map(|worker| worker.steal_failures).sum()
    );
    Ok(())
}
