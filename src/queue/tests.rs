use std::error::Error;
use std::sync::{Arc, Barrier};
use std::thread;

use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

use super::{GlobalQueue, InjectionQueue, QueueError, WorkItem, WorkQueue};

fn item() -> Result<WorkItem, Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(WorkItem::new(routine, || {}))
}

#[test]
fn zero_capacity_is_rejected() {
    assert!(matches!(
        WorkQueue::new(0),
        Err(QueueError::InvalidCapacity)
    ));
}

#[test]
fn overflow_returns_original_item_payload_and_completion() -> Result<(), Box<dyn Error>> {
    let queue = WorkQueue::new(1)?;
    queue.try_push(item()?)?;
    let marker = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let captured = Arc::clone(&marker);
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let routine = Routine::new(&stacks, RoutineMetadata::new())?;
    routine.publish()?;
    let mut candidate = WorkItem::new(routine, move || {
        captured.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let completion_handle = candidate
        .take_completion_handle()
        .ok_or("missing completion handle")?;
    let rejected = queue.try_push(candidate).unwrap_err();
    assert!(matches!(rejected.error(), QueueError::Full { capacity: 1 }));
    let recovered = rejected.into_item();
    let (routine, entry, completion) = recovered.into_parts()?;
    assert_eq!(routine.state()?, crate::routine::RoutineState::Runnable);
    entry();
    completion.send(Ok(()))?;
    assert!(completion_handle.join().is_ok());
    assert_eq!(marker.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(queue.len()?, 1);
    Ok(())
}

#[test]
fn duplicate_admission_returns_the_second_item() -> Result<(), Box<dyn Error>> {
    let queue = WorkQueue::new(2)?;
    let first = item()?;
    let duplicate = WorkItem::new(first.routine().clone(), || {});
    queue.try_push(first)?;
    let rejected = queue.try_push(duplicate).unwrap_err();
    assert!(matches!(rejected.error(), QueueError::DuplicateRoutine(_)));
    drop(rejected.into_item());
    Ok(())
}

#[test]
fn global_and_injection_queues_are_fifo_and_independent() -> Result<(), Box<dyn Error>> {
    let global = GlobalQueue::new(2)?;
    let injection = InjectionQueue::new(2)?;
    let first = item()?;
    let first_id = first.routine_id();
    global.try_push(first)?;
    injection.try_push(item()?)?;
    assert_eq!(
        global.try_pop()?.ok_or("missing global item")?.routine_id(),
        first_id
    );
    assert!(global.is_empty()?);
    assert_eq!(injection.len()?, 1);
    Ok(())
}

#[test]
fn concurrent_producers_admit_unique_items_without_loss() -> Result<(), Box<dyn Error>> {
    const PRODUCERS: usize = 8;
    const EACH: usize = 8;
    let queue = Arc::new(WorkQueue::new(PRODUCERS * EACH)?);
    let barrier = Arc::new(Barrier::new(PRODUCERS));
    let mut handles = Vec::new();
    for _ in 0..PRODUCERS {
        let queue = Arc::clone(&queue);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            let mut items = Vec::new();
            for _ in 0..EACH {
                items.push(item().expect("construct work item"));
            }
            barrier.wait();
            for item in items {
                queue.try_push(item).expect("capacity is sufficient");
            }
        }));
    }
    for handle in handles {
        handle.join().expect("producer thread");
    }
    assert_eq!(queue.len()?, PRODUCERS * EACH);
    let mut seen = std::collections::HashSet::new();
    while let Some(item) = queue.try_pop()? {
        assert!(seen.insert(item.routine_id()));
    }
    assert_eq!(seen.len(), PRODUCERS * EACH);
    Ok(())
}

#[cfg(feature = "scheduler-instrumentation")]
#[test]
fn queue_metrics_count_operations_and_keep_wait_separate() -> Result<(), Box<dyn Error>> {
    let queue = WorkQueue::new(2)?;
    queue.try_push(item()?)?;
    let popped = queue.try_pop()?.ok_or("missing queued item")?;
    drop(popped);

    let metrics = queue.lock_metrics_snapshot();
    assert_eq!(metrics.push_operations, 1);
    assert_eq!(metrics.pop_operations, 1);
    assert_eq!(metrics.steal_operations, 0);
    assert!(metrics.acquisitions >= 2);
    assert_eq!(metrics.contended_acquisitions, 0);
    Ok(())
}
