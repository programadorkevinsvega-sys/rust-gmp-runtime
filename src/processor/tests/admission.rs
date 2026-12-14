use std::error::Error;
use std::thread;

use crate::processor::{ProcessorError, ProcessorPool};

#[test]
fn pool_count_and_processor_ids_are_stable() -> Result<(), Box<dyn Error>> {
    let pool = ProcessorPool::new(3)?;
    assert_eq!(pool.len(), 3);
    assert_eq!(
        pool.iter()
            .map(|processor| processor.id().index())
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(
        pool.get(pool.iter().nth(1).ok_or("missing Processor")?.id())
            .map(|p| p.id().index()),
        Some(1)
    );
    Ok(())
}

#[test]
fn empty_processor_pool_is_rejected() {
    assert!(matches!(
        ProcessorPool::new(0),
        Err(ProcessorError::EmptyPool)
    ));
}

#[test]
fn host_default_uses_reported_logical_parallelism() -> Result<(), Box<dyn Error>> {
    let expected = thread::available_parallelism()?.get();
    let pool = ProcessorPool::default_for_host()?;
    assert_eq!(pool.len(), expected);
    assert!(!pool.is_empty());
    Ok(())
}
