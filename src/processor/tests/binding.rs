use std::error::Error;
use std::sync::Arc;
use std::thread;

use crate::processor::{ProcessorError, ProcessorPool, ProcessorState};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

fn runnable_routine() -> Result<Routine, Box<dyn Error>> {
    let manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let routine = Routine::new(&manager, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn binding_is_exclusive_and_released_with_its_guard() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(1)?;
    let processor = pool.iter().next().ok_or("empty pool")?;
    let binding = processor.bind_current()?;
    assert!(matches!(processor.state()?, ProcessorState::Owned { .. }));
    assert!(matches!(
        processor.bind_current(),
        Err(ProcessorError::AlreadyOwned)
    ));
    drop(binding);
    assert_eq!(processor.state()?, ProcessorState::Unowned);
    Ok(())
}

#[test]
fn local_queue_accepts_only_unique_runnable_routines() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(1)?;
    let processor = pool.iter().next().ok_or("empty pool")?;
    let routine = runnable_routine()?;
    let mut binding = processor.bind_current()?;
    processor.enqueue(&routine)?;
    assert_eq!(binding.queue_len()?, 1);
    assert!(matches!(
        processor.enqueue(&routine),
        Err(ProcessorError::DuplicateRoutine(_))
    ));
    let dequeued = binding.dequeue()?.ok_or("expected queued routine")?;
    assert_eq!(dequeued.id(), routine.id());
    assert_eq!(binding.queue_len()?, 0);
    Ok(())
}

#[test]
fn local_queue_rejects_routines_before_publication() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(1)?;
    let processor = pool.iter().next().ok_or("empty pool")?;
    let manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let routine = Routine::new(&manager, RoutineMetadata::new())?;
    let binding = processor.bind_current()?;
    assert!(matches!(
        processor.enqueue(&routine),
        Err(ProcessorError::RoutineNotRunnable { .. })
    ));
    assert_eq!(binding.queue_len()?, 0);
    Ok(())
}

#[test]
fn processor_pool_can_be_shared_between_threads() -> Result<(), Box<dyn Error>> {
    let pool = Arc::new(ProcessorPool::new(1)?);
    let other_pool = Arc::clone(&pool);
    let handle = thread::spawn(move || {
        let processor = other_pool.iter().next().ok_or(ProcessorError::EmptyPool)?;
        let _binding = processor.bind_current()?;
        Ok::<(), ProcessorError>(())
    });
    match handle.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(Box::new(error)),
        Err(payload) => std::panic::resume_unwind(payload),
    }
    let processor = pool.iter().next().ok_or("empty pool")?;
    assert_eq!(processor.state()?, ProcessorState::Unowned);
    Ok(())
}

#[test]
fn a_processor_cannot_be_bound_from_two_threads_at_once() -> Result<(), Box<dyn Error>> {
    let pool = Arc::new(ProcessorPool::new(1)?);
    let processor = pool.iter().next().ok_or("empty pool")?;
    let binding = processor.bind_current()?;
    let other_pool = Arc::clone(&pool);
    let handle = thread::spawn(move || {
        let Some(processor) = other_pool.iter().next() else {
            return false;
        };
        matches!(processor.bind_current(), Err(ProcessorError::AlreadyOwned))
    });
    let rejected = match handle.join() {
        Ok(result) => result,
        Err(payload) => std::panic::resume_unwind(payload),
    };
    assert!(rejected);
    drop(binding);
    assert_eq!(processor.state()?, ProcessorState::Unowned);
    Ok(())
}

#[test]
fn producer_thread_can_enqueue_while_processor_is_bound() -> Result<(), Box<dyn Error>> {
    let pool = Arc::new(ProcessorPool::new(1)?);
    let processor = pool.iter().next().ok_or("empty pool")?;
    let routine = runnable_routine()?;
    let routine_id = routine.id();
    let mut binding = processor.bind_current()?;
    let producer_pool = Arc::clone(&pool);
    let producer = thread::spawn(move || {
        let processor = producer_pool
            .iter()
            .next()
            .ok_or(ProcessorError::EmptyPool)?;
        processor.enqueue(&routine)
    });
    match producer.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(Box::new(error)),
        Err(payload) => std::panic::resume_unwind(payload),
    }
    assert_eq!(binding.queue_len()?, 1);
    let dequeued = binding.dequeue()?.ok_or("expected remote item")?;
    assert_eq!(dequeued.id(), routine_id);
    assert_eq!(binding.queue_len()?, 0);
    drop(binding);
    Ok(())
}
