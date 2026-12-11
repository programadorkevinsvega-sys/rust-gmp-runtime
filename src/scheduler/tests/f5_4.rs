use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::processor::ProcessorId;
use crate::queue::{WorkItem, WorkItemCompletionHandle};
use crate::scheduler::Scheduler;
use crate::stack::{StackBackend, StackConfig};

/// Exercises a deterministic sequential reference model with a reproducible
/// admission/dispatch trace across all four Scheduler selection sources.
#[test]
fn seeded_sequential_model_preserves_every_routine_exactly_once() -> Result<(), Box<dyn Error>> {
    const SEED: u64 = 0x5eed_f504_cafe_babe;
    const RANDOM_OPERATIONS: usize = 252;
    const TOTAL_OPERATIONS: usize = RANDOM_OPERATIONS + 4;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Scheduler::new(4, TOTAL_OPERATIONS, TOTAL_OPERATIONS, TOTAL_OPERATIONS)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    assert_eq!(processors.len(), 4);

    let mut executions = Vec::with_capacity(TOTAL_OPERATIONS);
    let mut completions = Vec::with_capacity(TOTAL_OPERATIONS);
    let mut pending = 0usize;
    let mut dispatched = 0usize;

    // Seed the local queue on P0 with two items. The first dispatch takes
    // one locally; after injection and global dispatches, the fourth selection
    // starts at P3 and must steal the remaining item from P0.
    for _ in 0..2 {
        enqueue_model_item(
            &scheduler,
            &stacks,
            0,
            processors[0],
            &mut executions,
            &mut completions,
        )?;
        pending += 1;
    }
    assert_eq!(scheduler.queued_len()?, pending);
    model_dispatch(&scheduler, &mut pending, &mut dispatched)?;

    enqueue_model_item(
        &scheduler,
        &stacks,
        1,
        processors[0],
        &mut executions,
        &mut completions,
    )?;
    pending += 1;
    model_dispatch(&scheduler, &mut pending, &mut dispatched)?;

    enqueue_model_item(
        &scheduler,
        &stacks,
        2,
        processors[0],
        &mut executions,
        &mut completions,
    )?;
    pending += 1;
    model_dispatch(&scheduler, &mut pending, &mut dispatched)?;

    let mut state = SEED;
    for operation in 0..RANDOM_OPERATIONS {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let source = ((state >> 32) & 3) as usize;
        let local_index = dispatched % processors.len();
        let target = if source == 3 {
            processors[(local_index + 1) % processors.len()]
        } else {
            processors[local_index]
        };

        enqueue_model_item(
            &scheduler,
            &stacks,
            source,
            target,
            &mut executions,
            &mut completions,
        )?;
        pending += 1;
        assert_eq!(
            scheduler.queued_len()?,
            pending,
            "model queue depth diverged after admission {operation} (seed {SEED:#x})"
        );

        if state & 3 == 0 || operation % 3 == 2 {
            model_dispatch(&scheduler, &mut pending, &mut dispatched)?;
        }
    }

    while pending > 0 {
        model_dispatch(&scheduler, &mut pending, &mut dispatched)?;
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
    assert_eq!(snapshot.dispatches.attempted, TOTAL_OPERATIONS as u64);
    assert_eq!(snapshot.dispatches.completed, TOTAL_OPERATIONS as u64);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert!(snapshot.selected.local > 0);
    assert!(snapshot.selected.injection > 0);
    assert!(snapshot.selected.global > 0);
    assert_eq!(snapshot.selected.stealing, snapshot.steals.successful);
    assert_eq!(
        snapshot.selected.local
            + snapshot.selected.injection
            + snapshot.selected.global
            + snapshot.selected.continuations,
        TOTAL_OPERATIONS as u64
    );
    scheduler.shutdown()?;
    Ok(())
}

fn enqueue_model_item(
    scheduler: &Scheduler,
    stacks: &StackBackend,
    source: usize,
    processor: ProcessorId,
    executions: &mut Vec<Arc<AtomicUsize>>,
    completions: &mut Vec<WorkItemCompletionHandle>,
) -> Result<(), Box<dyn Error>> {
    let routine = super::published(stacks)?;
    let execution_count = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&execution_count);
    let mut item = WorkItem::new(routine, move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    completions.push(
        item.take_completion_handle()
            .ok_or("completion handle missing")?,
    );
    executions.push(execution_count);

    match source {
        0 | 3 => scheduler.enqueue_local(processor, item)?,
        1 => scheduler.submit(item)?,
        2 => scheduler.publish(item)?,
        4.. => return Err("invalid deterministic source".into()),
    }
    Ok(())
}

fn model_dispatch(
    scheduler: &Scheduler,
    pending: &mut usize,
    dispatched: &mut usize,
) -> Result<(), Box<dyn Error>> {
    if *pending == 0 {
        if scheduler.dispatch_one()? {
            return Err("Scheduler dispatched work absent from the reference model".into());
        }
    } else {
        if !scheduler.dispatch_one()? {
            return Err("Scheduler lost work present in the reference model".into());
        }
        *pending -= 1;
        *dispatched += 1;
    }
    assert_eq!(scheduler.queued_len()?, *pending);
    Ok(())
}
