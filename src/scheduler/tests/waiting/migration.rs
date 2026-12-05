use std::error::Error;

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::super::super::Scheduler;
use super::super::published;

#[test]
fn scheduler_migrates_a_stackful_continuation_between_workers_without_moving_its_stack()
-> Result<(), Box<dyn Error>> {
    use crate::routine::ExecutionPermit;
    use std::collections::HashSet;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    const YIELDS: usize = 256;
    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 64, 64, 64)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let worker_ids = Arc::new(Mutex::new(HashSet::with_capacity(4)));
    let observed_workers = Arc::clone(&worker_ids);
    let stack_address = Arc::new(AtomicUsize::new(0));
    let observed_stack_address = Arc::clone(&stack_address);
    let mut item = WorkItem::new(routine.clone(), move || {
        let stack_local = 0x5a_u8;
        let address = (&stack_local as *const u8) as usize;
        observed_stack_address.store(address, Ordering::Release);
        for _ in 0..YIELDS {
            observed_workers
                .lock()
                .expect("worker identity set")
                .insert(std::thread::current().id());
            observed.fetch_add(1, Ordering::Relaxed);
            ExecutionPermit::yield_current().expect("repeated cooperative yield");
            assert_eq!((&stack_local as *const u8) as usize, address);
        }
        observed_workers
            .lock()
            .expect("worker identity set")
            .insert(std::thread::current().id());
        observed.fetch_add(1, Ordering::Relaxed);
        assert_eq!((&stack_local as *const u8) as usize, address);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("stress completion handle missing")?;
    scheduler.submit(item)?;

    assert_eq!(scheduler.run_until_idle(YIELDS + 1)?, YIELDS + 1);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::Relaxed), YIELDS + 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    assert_ne!(stack_address.load(Ordering::Acquire), 0);
    let distinct_workers = worker_ids
        .lock()
        .map_err(|error| std::io::Error::other(error.to_string()))?
        .len();
    assert!(
        distinct_workers >= 2,
        "the same suspended Routine must resume on a different native worker"
    );
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.dispatches.attempted, (YIELDS + 1) as u64);
    assert_eq!(metrics.queues.continuations, 0);
    scheduler.shutdown()?;
    Ok(())
}
