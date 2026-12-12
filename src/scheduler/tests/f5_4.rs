use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use crate::processor::ProcessorId;
use crate::queue::{WorkItem, WorkItemCompletionHandle};
use crate::scheduler::Scheduler;
use crate::stack::{StackBackend, StackConfig};

/// Exercises a deterministic sequential admission model while all workers are
/// held in-flight. Workers then autonomously drain the admitted work.
#[test]
fn seeded_sequential_model_preserves_every_routine_exactly_once() -> Result<(), Box<dyn Error>> {
    const SEED: u64 = 0x5eed_f504_cafe_babe;
    const RANDOM_OPERATIONS: usize = 252;
    const TOTAL_OPERATIONS: usize = RANDOM_OPERATIONS + 4;
    const WORKERS: usize = 4;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Scheduler::new(
        WORKERS,
        TOTAL_OPERATIONS,
        TOTAL_OPERATIONS,
        TOTAL_OPERATIONS,
    )?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    assert_eq!(processors.len(), WORKERS);

    // Block every worker in a known in-flight item. This keeps queue depths
    // stable while applying the deterministic admission trace without a pump.
    let release = Arc::new(AtomicBool::new(false));
    let (entered_tx, entered_rx) = mpsc::channel();
    let mut blocker_completions = Vec::with_capacity(WORKERS);
    for _ in 0..WORKERS {
        let release_worker = Arc::clone(&release);
        let entered_worker = entered_tx.clone();
        let mut blocker = WorkItem::new(super::published(&stacks)?, move || {
            entered_worker
                .send(())
                .expect("worker entry receiver remains connected");
            while !release_worker.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
        });
        blocker_completions.push(
            blocker
                .take_completion_handle()
                .ok_or("worker blocker completion missing")?,
        );
        scheduler.submit(blocker)?;
    }
    drop(entered_tx);
    for _ in 0..WORKERS {
        if entered_rx.recv_timeout(Duration::from_secs(5)).is_err() {
            release.store(true, Ordering::Release);
            return Err("not all workers entered the deterministic queue hold".into());
        }
    }
    assert_eq!(scheduler.queued_len()?, 0);

    let mut executions = Vec::with_capacity(TOTAL_OPERATIONS);
    let mut completions = Vec::with_capacity(TOTAL_OPERATIONS);
    let mut state = SEED;

    for source in [0usize, 0, 1, 2] {
        enqueue_model_item(
            &scheduler,
            &stacks,
            source,
            processors[0],
            &mut executions,
            &mut completions,
        )?;
        assert_eq!(scheduler.queued_len()?, completions.len());
    }

    for operation in 0..RANDOM_OPERATIONS {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let source = ((state >> 32) & 3) as usize;
        let target = processors[operation % processors.len()];

        enqueue_model_item(
            &scheduler,
            &stacks,
            source,
            target,
            &mut executions,
            &mut completions,
        )?;
        assert_eq!(
            scheduler.queued_len()?,
            completions.len(),
            "model queue depth diverged after admission {operation} (seed {SEED:#x})"
        );
    }
    assert_eq!(completions.len(), TOTAL_OPERATIONS);
    assert_eq!(scheduler.queued_len()?, TOTAL_OPERATIONS);

    // Releasing the blockers allows the worker-owned runqueues and global
    // admission source to execute the complete trace autonomously.
    release.store(true, Ordering::Release);
    for completion in blocker_completions {
        completion
            .join()
            .map_err(|error| format!("worker blocker failed: {error}"))?;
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
    assert_eq!(
        snapshot.dispatches.attempted,
        (TOTAL_OPERATIONS + WORKERS) as u64
    );
    assert_eq!(
        snapshot.dispatches.completed,
        (TOTAL_OPERATIONS + WORKERS) as u64
    );
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(snapshot.selected.local, 0);
    assert!(snapshot.selected.injection > 0);
    assert!(snapshot.selected.global > 0);
    assert_eq!(snapshot.selected.stealing, snapshot.steals.successful);
    assert_eq!(
        snapshot.selected.local
            + snapshot.selected.injection
            + snapshot.selected.global
            + snapshot.selected.continuations,
        (TOTAL_OPERATIONS + WORKERS) as u64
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
        _ => return Err("invalid deterministic source".into()),
    }
    Ok(())
}
