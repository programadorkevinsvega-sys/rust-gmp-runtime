use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::queue::WorkItem;
use crate::stack::{StackConfig, StackManager};

use super::published;

/// Exercises a deterministic source-admission trace against a sequential
/// reference model. The fixed seed makes any failure reproducible.
#[test]
fn seeded_sequential_model_preserves_every_routine_exactly_once() -> Result<(), Box<dyn Error>> {
    const SEED: u64 = 0x5eed_f5_04_cafe_babe;
    const OPERATIONS: usize = 256;

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(4, OPERATIONS, OPERATIONS, OPERATIONS)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    assert_eq!(processors.len(), 4);

    let mut state = SEED;
    let mut expected_source_counts = [0usize; 4];
    let mut executions = Vec::with_capacity(OPERATIONS);
    let mut completions = Vec::with_capacity(OPERATIONS);

    for operation in 0..OPERATIONS {
        // Force one operation per source before using the seeded PRNG.
        let source = if operation < 4 {
            operation
        } else {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 32) & 3) as usize
        };
        expected_source_counts[source] += 1;

        let execution_count = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&execution_count);
        let mut item = WorkItem::new(published(&stacks)?, move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("completion handle missing")?,
        );
        executions.push(execution_count);

        let local_index = operation % processors.len();
        match source {
            0 => scheduler.enqueue_local(processors[local_index], item)?,
            1 => scheduler.submit(item)?,
            2 => scheduler.publish(item)?,
            3 => {
                // Place work on a different P: it can only be reached by stealing.
                let victim_index = (local_index + 1) % processors.len();
                scheduler.enqueue_local(processors[victim_index], item)?;
            }
            _ => return Err("invalid deterministic source".into()),
        }

        assert!(
            scheduler.dispatch_one()?,
            "seeded operation {operation} was not dispatched"
        );
    }

    for (index, completion) in completions.into_iter().enumerate() {
        completion
            .join()
            .map_err(|error| format!("completion {index} failed for seed {SEED:#x}: {error}"))?;
    }
    for (index, execution) in executions.iter().enumerate() {
        assert_eq!(
            execution.load(Ordering::SeqCst),
            1,
            "routine {index} did not execute exactly once (seed {SEED:#x})"
        );
    }

    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.queues.total, 0);
    assert_eq!(snapshot.dispatches.attempted, OPERATIONS as u64);
    assert_eq!(snapshot.dispatches.completed, OPERATIONS as u64);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(
        [
            snapshot.selected.local,
            snapshot.selected.injection,
            snapshot.selected.global,
            snapshot.selected.stealing,
        ],
        expected_source_counts.map(|count| count as u64)
    );
    scheduler.shutdown()?;
    Ok(())
}
