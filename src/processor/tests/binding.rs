use std::error::Error;
use std::sync::Arc;
use std::sync::Barrier;
use std::thread;

use crate::processor::{ProcessorError, ProcessorPool, ProcessorState};

#[test]
fn binding_is_exclusive_and_released_with_its_guard() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(1)?;
    let processor = pool.iter().next().ok_or("empty pool")?;
    let binding = processor.bind_current()?;
    assert!(matches!(processor.state()?, ProcessorState::Owned { .. }));
    assert_eq!(binding.processor().id(), processor.id());
    assert!(matches!(
        processor.bind_current(),
        Err(ProcessorError::AlreadyOwned)
    ));
    drop(binding);
    assert_eq!(processor.state()?, ProcessorState::Unowned);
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
fn one_processor_cannot_be_bound_from_two_threads_at_once() -> Result<(), Box<dyn Error>> {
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
fn distinct_processors_can_be_bound_by_distinct_worker_threads() -> Result<(), Box<dyn Error>> {
    let pool = Arc::new(ProcessorPool::new(2)?);
    let rendezvous = Arc::new(Barrier::new(3));
    let mut workers = Vec::new();
    for index in 0..2 {
        let pool = Arc::clone(&pool);
        let rendezvous = Arc::clone(&rendezvous);
        workers.push(thread::spawn(move || -> Result<usize, ProcessorError> {
            let processor = pool.iter().nth(index).ok_or(ProcessorError::EmptyPool)?;
            let binding = processor.bind_current()?;
            let id = binding.processor().id().index();
            rendezvous.wait();
            drop(binding);
            Ok(id)
        }));
    }
    rendezvous.wait();
    let mut ids = Vec::new();
    for worker in workers {
        ids.push(match worker.join() {
            Ok(Ok(id)) => id,
            Ok(Err(error)) => return Err(Box::new(error)),
            Err(payload) => std::panic::resume_unwind(payload),
        });
    }
    ids.sort_unstable();
    assert_eq!(ids, [0, 1]);
    for processor in pool.iter() {
        assert_eq!(processor.state()?, ProcessorState::Unowned);
    }
    Ok(())
}
