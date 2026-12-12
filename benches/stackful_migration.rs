//! Measures actual Go-inspired stackful worker migration and per-resume costs.
#[path = "support/migration_allocator.rs"]
mod migration_allocator;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};
use std::collections::HashMap;
use std::error::Error;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread::ThreadId;
use std::time::Instant;

const WORKERS: usize = 4;
const YIELDS: usize = 256;

struct ResumeSample {
    worker: ThreadId,
    latency_ns: u128,
    allocation_calls: usize,
    allocation_bytes: usize,
    reallocations: usize,
}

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
            let allocations_before =
                migration_allocator::ALLOCATION_CALLS.load(Ordering::Relaxed);
            let bytes_before =
                migration_allocator::ALLOCATION_BYTES.load(Ordering::Relaxed);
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
                    worker: worker.clone(),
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
        return Err(format!(
            "worker observations {}, expected {}",
            ids.len(),
            YIELDS + 1
        )
        .into());
    }
    let samples = samples
        .lock()
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    if samples.len() != YIELDS {
        return Err(format!(
            "resume observations {}, expected {YIELDS}",
            samples.len()
        )
        .into());
    }

    let mut distribution = HashMap::new();
    for id in ids.iter() {
        *distribution.entry(id.clone()).or_insert(0usize) += 1;
    }
    let transitions = ids.windows(2).filter(|pair| pair[0] != pair[1]).count();
    let same_worker = YIELDS.saturating_sub(transitions);

    let is_migration = |index: usize, sample: &ResumeSample| {
        ids.get(index + 1)
            .is_some_and(|previous_resume_worker| previous_resume_worker != &sample.worker)
    };
    let migration_allocations: usize = samples
        .iter()
        .enumerate()
        .filter_map(|(index, sample)| {
            is_migration(index, sample).then_some(sample.allocation_calls)
        })
        .sum();
    let migration_bytes: usize = samples
        .iter()
        .enumerate()
        .filter_map(|(index, sample)| {
            is_migration(index, sample).then_some(sample.allocation_bytes)
        })
        .sum();
    let migration_reallocs: usize = samples
        .iter()
        .enumerate()
        .filter_map(|(index, sample)| {
            is_migration(index, sample).then_some(sample.reallocations)
        })
        .sum();
    let mut migration_latency: Vec<u128> = samples
        .iter()
        .enumerate()
        .filter_map(|(index, sample)| {
            is_migration(index, sample).then_some(sample.latency_ns)
        })
        .collect();
    let mut resume_latency: Vec<u128> =
        samples.iter().map(|sample| sample.latency_ns).collect();
    resume_latency.sort_unstable();
    migration_latency.sort_unstable();

    let percentile = |values: &[u128], p: usize| -> u128 {
        if values.is_empty() {
            0
        } else {
            values[(values.len() * p).div_ceil(100).saturating_sub(1)]
        }
    };
    let total_calls = migration_allocator::ALLOCATION_CALLS.load(Ordering::Relaxed);
    let total_bytes = migration_allocator::ALLOCATION_BYTES.load(Ordering::Relaxed);
    let total_reallocs = migration_allocator::REALLOCATION_CALLS.load(Ordering::Relaxed);

    println!(
        "stackful_migration backend=GoInspired workers_available={WORKERS} workers_used={} routines=1 dispatches={} migration_opportunities={} worker_changes_successful={} resumes_same_worker={} migration_failures=not_exposed_by_scheduler migrations_per_routine={} elapsed_ns={} ns_per_dispatch={} migration_latency_p50_ns={} migration_latency_p95_ns={} migration_latency_p99_ns={} migration_latency_max_ns={} dispatch_latency_p50_ns={} dispatch_latency_p95_ns={} dispatch_latency_p99_ns={} dispatch_latency_max_ns={} allocations_total={} bytes_total={} reallocations_total={} allocations_on_migration_dispatches={} bytes_on_migration_dispatches={} reallocations_on_migration_dispatches={} stack_local_survived=true worker_distribution={:?}",
        distribution.len(),
        YIELDS + 1,
        YIELDS,
        transitions,
        same_worker,
        transitions,
        elapsed.as_nanos(),
        elapsed.as_nanos() / (YIELDS + 1) as u128,
        percentile(&migration_latency, 50),
        percentile(&migration_latency, 95),
        percentile(&migration_latency, 99),
        migration_latency.last().copied().unwrap_or(0),
        percentile(&resume_latency, 50),
        percentile(&resume_latency, 95),
        percentile(&resume_latency, 99),
        resume_latency.last().copied().unwrap_or(0),
        total_calls,
        total_bytes,
        total_reallocs,
        migration_allocations,
        migration_bytes,
        migration_reallocs,
        distribution
    );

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
