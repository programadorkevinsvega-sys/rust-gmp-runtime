//! Measures actual Go-inspired stackful worker migration and per-resume costs.
#[path = "support/migration_allocator.rs"]
mod migration_allocator;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};
use std::error::Error;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Instant;

const WORKERS: usize = 4;
const YIELDS: usize = 256;

#[path = "support/migration_reporting.rs"]
mod migration_reporting;
use migration_reporting::ResumeSample;


fn main() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::go_inspired(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(WORKERS, 64, 64, 64)?;
    let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
    routine.publish()?;

    let sequence = Arc::new(Mutex::new(Vec::with_capacity(YIELDS + 1)));
    let observed_sequence = Arc::clone(&sequence);
    let samples = Arc::new(Mutex::new(Vec::with_capacity(YIELDS)));
    let observed_samples = Arc::clone(&samples);
    let stack_ok = Arc::new(AtomicBool::new(true));
    let valid_stack = Arc::clone(&stack_ok);
    let address = Arc::new(AtomicUsize::new(0));
    let saved_address = Arc::clone(&address);

    let mut item = WorkItem::new(routine.clone(), move || {
        let local = 0x5a_u8;
        let expected = (&local as *const u8) as usize;
        saved_address.store(expected, Ordering::Release);
        observed_sequence
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(std::thread::current().id());

        for _ in 0..YIELDS {
            let allocations_before = migration_allocator::ALLOCATION_CALLS.load(Ordering::Relaxed);
            let bytes_before = migration_allocator::ALLOCATION_BYTES.load(Ordering::Relaxed);
            let reallocations_before =
                migration_allocator::REALLOCATION_CALLS.load(Ordering::Relaxed);
            let resume_started = Instant::now();

            if ExecutionPermit::yield_current().is_err() {
                std::process::abort();
            }

            let worker = std::thread::current().id();
            observed_samples
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(ResumeSample {
                    worker,
                    latency_ns: resume_started.elapsed().as_nanos(),
                    allocation_calls: migration_allocator::ALLOCATION_CALLS
                        .load(Ordering::Relaxed)
                        .saturating_sub(allocations_before),
                    allocation_bytes: migration_allocator::ALLOCATION_BYTES
                        .load(Ordering::Relaxed)
                        .saturating_sub(bytes_before),
                    reallocations: migration_allocator::REALLOCATION_CALLS
                        .load(Ordering::Relaxed)
                        .saturating_sub(reallocations_before),
                });
            observed_sequence
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(worker);

            if (&local as *const u8) as usize != expected {
                valid_stack.store(false, Ordering::Release);
            }
        }
    });

    let completion = item
        .take_completion_handle()
        .ok_or("missing migration completion handle")?;
    migration_allocator::configure_allocation_counting();
    migration_allocator::reset();
    let started = Instant::now();
    scheduler.submit(item)?;
    completion.join()?;
    let elapsed = started.elapsed();

    if !stack_ok.load(Ordering::Acquire) || address.load(Ordering::Acquire) == 0 {
        return Err("stack-local address did not survive migration".into());
    }

    let ids = sequence
        .lock()
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    if ids.len() != YIELDS + 1 {
        return Err(format!("worker observations {}, expected {}", ids.len(), YIELDS + 1).into());
    }
    let samples = samples
        .lock()
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    if samples.len() != YIELDS {
        return Err(format!("resume observations {}, expected {YIELDS}", samples.len()).into());
    }

    migration_reporting::report(&ids, &samples, elapsed);

    let metrics = scheduler.metrics_snapshot()?;
    let workers = scheduler.worker_snapshots()?;
    let worker_dispatches = workers
        .iter()
        .map(|worker| worker.completed_dispatches)
        .collect::<Vec<_>>();
    let worker_steals = workers
        .iter()
        .map(|worker| worker.steal_successes)
        .collect::<Vec<_>>();
    println!(
        "stackful_migration_scheduler_metrics dispatches_attempted={} scheduler_dispatch_targets={:?} actual_worker_dispatches={worker_dispatches:?} worker_steals={worker_steals:?} worker_steal_attempted={} worker_steal_successful={} worker_steal_failed={} worker_steal_attempts={} worker_steal_successes={}",
        metrics.dispatches.attempted,
        metrics.dispatches_by_machine,
        metrics.steals.attempted,
        metrics.steals.successful,
        metrics.steals.failed,
        metrics.workers.steal_attempts,
        metrics.workers.steal_successes,
    );
    scheduler.shutdown()?;
    Ok(())
}
