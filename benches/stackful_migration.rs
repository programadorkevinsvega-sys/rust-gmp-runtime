//! Measures actual Go-inspired stackful worker migration and per-dispatch costs.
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
use std::time::Instant;
const WORKERS: usize = 4;
const YIELDS: usize = 256;
fn main() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::go_inspired(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(WORKERS, 64, 64, 64)?;
    let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
    routine.publish()?;
    let sequence = Arc::new(Mutex::new(Vec::with_capacity(YIELDS + 1)));
    let observed = Arc::clone(&sequence);
    let stack_ok = Arc::new(AtomicBool::new(true));
    let valid = Arc::clone(&stack_ok);
    let address = Arc::new(AtomicUsize::new(0));
    let saved = Arc::clone(&address);
    let mut item = WorkItem::new(routine.clone(), move || {
        let local = 0x5a_u8;
        let expected = (&local as *const u8) as usize;
        saved.store(expected, Ordering::Release);
        for _ in 0..YIELDS {
            observed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(std::thread::current().id());
            if ExecutionPermit::yield_current().is_err() {
                std::process::abort();
            }
            if (&local as *const u8) as usize != expected {
                valid.store(false, Ordering::Release);
            }
        }
        observed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(std::thread::current().id());
    });
    let completion = item
        .take_completion_handle()
        .ok_or("missing migration completion handle")?;
    scheduler.submit(item)?;
    let mut latency = Vec::with_capacity(YIELDS + 1);
    let mut calls = Vec::with_capacity(YIELDS + 1);
    let mut bytes = Vec::with_capacity(YIELDS + 1);
    let mut reallocs = Vec::with_capacity(YIELDS + 1);
    migration_allocator::configure_allocation_counting();
    migration_allocator::reset();
    let started = Instant::now();
    for dispatch in 0..=YIELDS {
        let c0 = migration_allocator::ALLOCATION_CALLS.load(Ordering::Relaxed);
        let b0 = migration_allocator::ALLOCATION_BYTES.load(Ordering::Relaxed);
        let r0 = migration_allocator::REALLOCATION_CALLS.load(Ordering::Relaxed);
        let t = Instant::now();
        let completed = scheduler.run_until_idle(1)?;
        latency.push(t.elapsed().as_nanos());
        calls.push(
            migration_allocator::ALLOCATION_CALLS
                .load(Ordering::Relaxed)
                .saturating_sub(c0),
        );
        bytes.push(
            migration_allocator::ALLOCATION_BYTES
                .load(Ordering::Relaxed)
                .saturating_sub(b0),
        );
        reallocs.push(
            migration_allocator::REALLOCATION_CALLS
                .load(Ordering::Relaxed)
                .saturating_sub(r0),
        );
        if completed != 1 {
            return Err(
                format!("dispatch {dispatch}: expected one outcome, got {completed}").into(),
            );
        }
    }
    let elapsed = started.elapsed();
    completion.join()?;
    if !stack_ok.load(Ordering::Acquire) || address.load(Ordering::Acquire) == 0 {
        return Err("stack-local address did not survive migration".into());
    }
    let ids = sequence
        .lock()
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    if ids.len() != YIELDS + 1 {
        return Err(format!("worker observations {}, expected {}", ids.len(), YIELDS + 1).into());
    }
    let mut distribution = HashMap::new();
    for id in ids.iter() {
        *distribution.entry(*id).or_insert(0usize) += 1;
    }
    let transitions = ids.windows(2).filter(|pair| pair[0] != pair[1]).count();
    let same_worker = YIELDS.saturating_sub(transitions);
    let migration_allocations: usize = (1..=YIELDS)
        .filter(|i| ids[*i] != ids[*i - 1])
        .map(|i| calls[i])
        .sum();
    let migration_bytes: usize = (1..=YIELDS)
        .filter(|i| ids[*i] != ids[*i - 1])
        .map(|i| bytes[i])
        .sum();
    let migration_reallocs: usize = (1..=YIELDS)
        .filter(|i| ids[*i] != ids[*i - 1])
        .map(|i| reallocs[i])
        .sum();
    let mut migration_latency: Vec<u128> = (1..=YIELDS)
        .filter(|i| ids[*i] != ids[*i - 1])
        .map(|i| latency[i])
        .collect();
    let mut sorted = latency.clone();
    sorted.sort_unstable();
    migration_latency.sort_unstable();
    let percentile = |v: &[u128], p: usize| -> u128 {
        if v.is_empty() {
            0
        } else {
            v[(v.len() * p).div_ceil(100).saturating_sub(1)]
        }
    };
    let total_calls: usize = calls.iter().copied().sum();
    let total_bytes: usize = bytes.iter().sum();
    let total_reallocs: usize = reallocs.iter().sum();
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
        percentile(&sorted, 50),
        percentile(&sorted, 95),
        percentile(&sorted, 99),
        sorted.last().copied().unwrap_or(0),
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
        "stackful_migration_scheduler_metrics dispatches_attempted={} scheduler_dispatch_targets={:?} actual_worker_dispatches={worker_dispatches:?} worker_steals={worker_steals:?} scheduler_steal_attempted={} scheduler_steal_successful={} scheduler_steal_failed={} worker_steal_attempts={} worker_steal_successes={}",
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
