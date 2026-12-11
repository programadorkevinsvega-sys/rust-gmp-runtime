use std::error::Error;

use crate::queue::{QueueError, WorkItem};
use crate::routine::RoutineState;
use crate::stack::{StackBackend, StackConfig};

use super::super::Scheduler;
use super::published;

#[test]
fn submit_publishes_to_bounded_worker_owned_ingress_and_preserves_rejection()
-> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Scheduler::new(2, 4, 4, 1)?;
    let accepted = published(&stacks)?;
    let rejected = published(&stacks)?;

    scheduler.submit(WorkItem::without_payload(accepted.clone()))?;
    assert_eq!(scheduler.queued_len()?, 1);

    let Err(rejected_item) = scheduler.submit(WorkItem::without_payload(rejected.clone())) else {
        return Err("worker ingress capacity was exceeded without backpressure".into());
    };
    assert!(matches!(
        rejected_item.error(),
        QueueError::WorkerUnavailable(_)
    ));
    let original = rejected_item.into_item();
    assert_eq!(original.routine().id(), rejected.id());
    assert_eq!(original.routine().state()?, RoutineState::Runnable);
    drop(original);

    scheduler.shutdown()?;
    assert_eq!(accepted.state()?, RoutineState::Dead);
    Ok(())
}

#[test]
fn enqueue_local_routes_to_worker_ingress_not_processor_queue() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Scheduler::new(2, 4, 4, 4)?;
    let routine = published(&stacks)?;
    let processor_id = scheduler
        .processors
        .iter()
        .next()
        .ok_or("scheduler has no Processor binding")?
        .id();

    scheduler.enqueue_local(processor_id, WorkItem::without_payload(routine.clone()))?;
    assert_eq!(scheduler.queued_len()?, 1);
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.queues.local, vec![0, 0]);
    assert_eq!(metrics.queues.injection, 1);

    scheduler.shutdown()?;
    assert_eq!(routine.state()?, RoutineState::Dead);
    Ok(())
}
