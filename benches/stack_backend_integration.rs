//! Compares Fixed and Go-inspired allocators through the Routine runtime path.
//!
//! Both backends receive identical stack sizes, worker counts, operation counts,
//! warmups, and repetitions. Each sample uses fresh native worker threads so
//! their backend-owned local caches are flushed at thread exit.

use std::error::Error;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rust_gmp_runtime::routine::{Routine, RoutineMetadata};
use rust_gmp_runtime::stack::{
    GoInspiredOptions, GoInspiredStackMetrics, StackBackend, StackConfig, StackManager,
    StackMetrics,
};

const SAMPLE_COUNT: usize = 10;
const WARMUP_OPERATIONS: usize = 256;
const OPERATIONS_PER_WORKER: usize = 2_000;
const STACK_SIZE: usize = 8 * 1024;

#[derive(Clone, Copy)]
struct Counters {
    allocations: u64,
    releases: u64,
    active: u64,
    cache_hits: u64,
    cache_misses: u64,
    cache_refills: u64,
    cache_refill_slots: u64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let commit = std::env::var("GIT_COMMIT").unwrap_or_else(|_| "unknown".to_owned());
    println!(
        "stack-backend-integration commit={commit} arch={} stack_bytes={STACK_SIZE} \
         samples={SAMPLE_COUNT} warmup_ops_per_worker={WARMUP_OPERATIONS} \
         ops_per_worker={OPERATIONS_PER_WORKER}",
        std::env::consts::ARCH
    );
    for workers in [1, 2, 4] {
        let fixed = StackBackend::fixed(StackManager::new(StackConfig::new(STACK_SIZE)?)?);
        let go = StackBackend::go_inspired_with_options(
            StackConfig::new(STACK_SIZE)?,
            GoInspiredOptions::default().with_slots_per_span(1_024),
        )?;
        benchmark_pair("fixed", &fixed, workers)?;
        benchmark_pair("go-inspired", &go, workers)?;
    }
    Ok(())
}

fn benchmark_pair(
    name: &str,
    backend: &StackBackend,
    workers: usize,
) -> Result<(), Box<dyn Error>> {
    let shared = Arc::new(backend.clone());
    let _warmup = run_batch(Arc::clone(&shared), workers, WARMUP_OPERATIONS)?;
    let before = counters(backend)?;
    let mut ns_per_operation = Vec::with_capacity(SAMPLE_COUNT);

    for sample in 0..SAMPLE_COUNT {
        let elapsed = run_batch(Arc::clone(&shared), workers, OPERATIONS_PER_WORKER)?;
        let operations = workers * OPERATIONS_PER_WORKER;
        let ns = elapsed.as_nanos() / operations as u128;
        let throughput = (operations as f64 * 1_000_000_000.0) / elapsed.as_nanos() as f64;
        ns_per_operation.push(ns);
        println!(
            "sample backend={name} workers={workers} sample={sample} operations={operations} \
             elapsed_ns={} ns_per_operation={ns} operations_per_second={throughput:.0}",
            elapsed.as_nanos()
        );
    }

    let after = counters(backend)?;
    ns_per_operation.sort_unstable();
    let p50 = ns_per_operation[ns_per_operation.len() / 2];
    let p95_index = ((ns_per_operation.len() - 1) * 95).div_ceil(100);
    let p95 = ns_per_operation[p95_index];
    let total_operations = (workers * OPERATIONS_PER_WORKER * SAMPLE_COUNT) as u64;
    let allocations = after.allocations.saturating_sub(before.allocations);
    let releases = after.releases.saturating_sub(before.releases);
    println!(
        "summary backend={name} workers={workers} operations={total_operations} \
         allocations={allocations} releases={releases} active={} cache_hits={} \
         cache_misses={} cache_refills={} cache_refill_slots={} \
         p50_ns_per_operation={p50} p95_ns_per_operation={p95}",
        after.active,
        after.cache_hits.saturating_sub(before.cache_hits),
        after.cache_misses.saturating_sub(before.cache_misses),
        after.cache_refills.saturating_sub(before.cache_refills),
        after
            .cache_refill_slots
            .saturating_sub(before.cache_refill_slots),
    );
    if allocations != total_operations || releases != total_operations || after.active != 0 {
        return Err(format!(
            "{name} accounting mismatch: expected {total_operations} allocations/releases, \
             got {allocations}/{releases}, active={}",
            after.active
        )
        .into());
    }
    Ok(())
}

fn run_batch(
    backend: Arc<StackBackend>,
    workers: usize,
    operations_per_worker: usize,
) -> Result<Duration, Box<dyn Error>> {
    let started = Instant::now();
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let backend = Arc::clone(&backend);
        handles.push(thread::spawn(move || -> Result<(), String> {
            for _ in 0..operations_per_worker {
                let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())
                    .map_err(|error| error.to_string())?;
                routine.publish().map_err(|error| error.to_string())?;
                routine.run_once(|| {}).map_err(|error| error.to_string())?;
                drop(routine);
            }
            Ok(())
        }));
    }
    for handle in handles {
        handle
            .join()
            .map_err(|payload| {
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("non-string panic payload");
                std::io::Error::other(format!("benchmark worker panicked: {message}"))
            })?
            .map_err(std::io::Error::other)?;
    }
    Ok(started.elapsed())
}

fn counters(backend: &StackBackend) -> Result<Counters, Box<dyn Error>> {
    match backend {
        StackBackend::Fixed(manager) => {
            let metrics: StackMetrics = manager.metrics()?;
            Ok(Counters {
                allocations: metrics.successful_allocations,
                releases: metrics.released_stacks,
                active: metrics.active_stacks,
                cache_hits: 0,
                cache_misses: 0,
                cache_refills: 0,
                cache_refill_slots: 0,
            })
        }
        StackBackend::GoInspired(manager) => {
            let metrics: GoInspiredStackMetrics = manager.metrics()?;
            Ok(Counters {
                allocations: metrics.allocations,
                releases: metrics.releases,
                active: metrics.active_stacks,
                cache_hits: metrics.cache_hits,
                cache_misses: metrics.cache_misses,
                cache_refills: metrics.cache_refills,
                cache_refill_slots: metrics.cache_refill_slots,
            })
        }
    }
}
