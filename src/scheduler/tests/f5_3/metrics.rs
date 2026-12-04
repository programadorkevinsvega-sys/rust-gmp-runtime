use std::error::Error;

use super::published;
use crate::queue::WorkItem;
use crate::stack::{StackConfig, StackManager};

#[test]
fn metrics_distinguish_all_four_scheduler_sources() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let local_owner = *processors.first().ok_or("local Processor missing")?;

    scheduler.enqueue_local(
        local_owner,
        WorkItem::without_payload(published(&stacks)?),
    )?;
    scheduler.submit(WorkItem::without_payload(published(&stacks)?))?;
    scheduler.publish(WorkItem::without_payload(published(&stacks)?))?;

    let queued = scheduler.metrics_snapshot()?;
    assert_eq!(queued.queues.local, vec![1, 0]);
    assert_eq!(queued.queues.injection, 1);
    assert_eq!(queued.queues.global, 1);
    assert_eq!(queued.queues.total, 3);

    assert!(scheduler.dispatch_one()?);
    assert!(scheduler.dispatch_one()?);
    assert!(scheduler.dispatch_one()?);

    // Three selections rotate the next source to stealing and the next
    // Processor to index 1, making Processor 0 the deterministic victim.
    scheduler.enqueue_local(
        local_owner,
        WorkItem::without_payload(published(&stacks)?),
    )?;
    assert!(scheduler.dispatch_one()?);

    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.selected.local, 1);
    assert_eq!(snapshot.selected.injection, 1);
    assert_eq!(snapshot.selected.global, 1);
    assert_eq!(snapshot.selected.stealing, 1);
    assert_eq!(snapshot.dispatches.attempted, 4);
    assert_eq!(snapshot.dispatches.completed, 4);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(snapshot.dispatches_by_machine.iter().sum::<u64>(), 4);
    assert_eq!(snapshot.queues.total, 0);
    Ok(())
}
