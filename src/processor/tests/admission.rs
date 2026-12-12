use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::processor::{ProcessorError, ProcessorPool};
use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

fn runnable_routine() -> Result<Routine, Box<dyn Error>> {
    let manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let routine = Routine::new(&manager, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn pool_count_and_queue_capacity_are_configurable() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(3)?;
    assert_eq!(pool.len(), 3);
    assert_eq!(
        pool.iter().map(|p| p.id().index()).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(matches!(
        ProcessorPool::new(0),
        Err(ProcessorError::EmptyPool)
    ));
    assert!(matches!(
        ProcessorPool::new_with_queue_capacity(1, 0),
        Err(ProcessorError::Queue(QueueError::InvalidCapacity))
    ));
    Ok(())
}

#[test]
fn local_queue_overflow_returns_the_original_work_item() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new_with_queue_capacity(1, 1)?;
    let processor = pool.iter().next().ok_or("empty pool")?;
    processor.enqueue_work_item(WorkItem::without_payload(runnable_routine()?))?;
    let rejected = match processor.enqueue_work_item(WorkItem::without_payload(runnable_routine()?))
    {
        Err(rejected) => rejected,
        Ok(()) => {
            return Err(
                std::io::Error::other("second queue admission unexpectedly succeeded").into(),
            );
        }
    };
    assert!(matches!(rejected.error(), QueueError::Full { capacity: 1 }));
    assert_eq!(
        rejected.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );
    Ok(())
}

#[test]
fn work_item_payload_and_completion_survive_local_queue() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(1)?;
    let processor = pool.iter().next().ok_or("empty pool")?;
    let completed = Arc::new(AtomicUsize::new(0));
    let marker = Arc::clone(&completed);
    let mut item = WorkItem::new(runnable_routine()?, move || {
        marker.fetch_add(1, Ordering::SeqCst);
    });
    let completion_handle = item
        .take_completion_handle()
        .ok_or("missing completion handle")?;
    processor.enqueue_work_item(item)?;
    let mut binding = processor.bind_current()?;
    let item = binding.dequeue_work_item()?.ok_or("missing item")?;
    let (_routine, entry, completion) = item.into_parts()?;
    entry();
    completion.send(Ok(()))?;
    assert!(completion_handle.join().is_ok());
    assert_eq!(completed.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn host_default_uses_reported_logical_parallelism() -> Result<(), Box<dyn Error>> {
    let expected = thread::available_parallelism()?.get();
    let pool = ProcessorPool::default_for_host()?;
    assert_eq!(pool.len(), expected);
    assert!(!pool.is_empty());
    Ok(())
}
