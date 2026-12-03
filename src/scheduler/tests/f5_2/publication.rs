//! Stale-entry and concurrent publication coverage for F5.2.

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::queue::WorkItem;
use crate::stack::{StackConfig, StackManager};

use super::super::published;

#[test]
fn stale_routine_entry_is_consumed_without_running_its_payload() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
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
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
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
        assert!(publisher.join().map_err(|_| "publisher panicked")?.is_ok());
    }
    assert_eq!(scheduler.run_until_idle(8)?, 8);
    for completion in completions {
        assert!(completion.join().is_ok());
    }
    assert_eq!(executions.load(Ordering::SeqCst), 8);
    Ok(())
}
