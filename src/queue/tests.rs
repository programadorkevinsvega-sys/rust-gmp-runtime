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
    let rejected = match queue.try_push(candidate) {
        Err(rejected) => rejected,
        Ok(()) => return Err("expected queue overflow".into()),
    };
    assert!(matches!(rejected.error(), QueueError::Full { capacity: 1 }));
    let recovered = rejected.into_item();
    let (routine, entry, completion) = recovered.into_parts();
    assert_eq!(routine.state()?, crate::routine::RoutineState::Runnable);
    entry();
    completion.send(Ok(()))?;
    completion_handle.join()?;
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
    let rejected = match queue.try_push(duplicate) {
        Err(rejected) => rejected,
        Ok(()) => return Err("expected duplicate admission rejection".into()),
    };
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
        handles.push(thread::spawn(move || -> Result<(), String> {
            let mut items = Vec::new();
            for _ in 0..EACH {
                items.push(item().map_err(|error| error.to_string())?);
            }
            barrier.wait();
            for item in items {
                match queue.try_push(item) {
                    Ok(()) => {}
                    Err(rejected) => {
                        let error = rejected.error().to_string();
                        drop(rejected.into_item());
                        return Err(format!("producer admission failed: {error}"));
                    }
                }
            }
            Ok(())
        }));
    }
    for handle in handles {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(error.into()),
            Err(payload) => {
                let message = if let Some(message) = payload.downcast_ref::<String>() {
                    message.clone()
                } else if let Some(message) = payload.downcast_ref::<&'static str>() {
                    (*message).to_owned()
                } else {
                    "non-string panic payload".into()
                };
                return Err(format!("producer thread panicked: {message}").into());
            }
        }
    }
    assert_eq!(queue.len()?, PRODUCERS * EACH);
    let mut seen = std::collections::HashSet::new();
    while let Some(item) = queue.try_pop()? {
        assert!(seen.insert(item.routine_id()));
    }
    assert_eq!(seen.len(), PRODUCERS * EACH);
    Ok(())
}
