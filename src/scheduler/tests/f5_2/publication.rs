//! Stale-entry and concurrent publication coverage for F5.2.

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::published;

#[test]
fn stale_routine_entry_is_consumed_without_running_its_payload() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(1, 2, 2, 2)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(routine.clone(), move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item.take_completion_handle().ok_or("completion missing")?;

    scheduler.submit(item)?;
    routine.discard()?;
    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_err());
    assert_eq!(executions.load(Ordering::SeqCst), 0);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn concurrent_producers_publish_without_losing_work() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::super::Scheduler::new(2, 16, 16, 16)?);
    let executions = Arc::new(AtomicUsize::new(0));
    let mut publishers = Vec::new();
    let mut completions = Vec::new();

    for _ in 0..8 {
        let observed = Arc::clone(&executions);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        let producer = Arc::clone(&scheduler);
        publishers.push(std::thread::spawn(move || producer.submit(item)));
    }

    for publisher in publishers {
        assert!(
            publisher
                .join()
                .map_err(|payload| {
                    format!("publisher panicked: {}", super::panic_message(payload))
                })?
                .is_ok()
        );
    }
    assert_eq!(scheduler.run_until_idle(8)?, 8);
    for completion in completions {
        assert!(completion.join().is_ok());
    }
    assert_eq!(executions.load(Ordering::SeqCst), 8);
    Ok(())
}

#[test]
fn worker_ingress_overflow_returns_the_original_runnable_item() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(1, 1, 1, 1)?;
    let ingress_owner = scheduler
        .processor_ids()
        .next()
        .ok_or("worker ingress owner missing")?;
    let first = published(&stacks)?;
    let second = published(&stacks)?;

    scheduler.enqueue_local(ingress_owner, WorkItem::without_payload(first.clone()))?;
    let Err(rejection) =
        scheduler.enqueue_local(ingress_owner, WorkItem::without_payload(second.clone()))
    else {
        return Err("worker ingress overflow did not reject the work item".into());
    };
    assert!(matches!(
        rejection.error(),
        crate::queue::QueueError::WorkerUnavailable(message)
            if message.contains("worker ingress capacity is exhausted")
    ));
    assert_eq!(
        rejection.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );
    assert_eq!(scheduler.queued_len()?, 1);
    assert!(scheduler.dispatch_one()?);
    assert_eq!(first.state()?, crate::routine::RoutineState::Dead);
    assert_eq!(second.state()?, crate::routine::RoutineState::Runnable);
    Ok(())
}

#[test]
fn scheduler_pump_dispatches_concurrently_up_to_machine_capacity() -> Result<(), Box<dyn Error>> {
    use std::sync::Barrier;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;
    let barrier = Arc::new(Barrier::new(2));
    let mut completions = Vec::new();

    for _ in 0..2 {
        let rendezvous = Arc::clone(&barrier);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            rendezvous.wait();
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        scheduler.submit(item)?;
    }

    assert_eq!(scheduler.run_until_idle(2)?, 2);
    for completion in completions {
        assert!(completion.join().is_ok());
    }
    Ok(())
}
