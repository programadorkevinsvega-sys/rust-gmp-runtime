//! Measures actual stackful yield/resume through the production Scheduler.
//!
//! Unlike context_switching, each measured dispatch after the first resumes the
//! saved instruction pointer and stack of the same Routine.
#[path = "support/counting_allocator.rs"]
mod counting_allocator;
#[path = "support/resume_metrics.rs"]
mod resume_metrics;

use resume_metrics::{ROUTINES_COMPLETED, ROUTINES_RESUMED, ROUTINES_STARTED, percentile};
use std::error::Error;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};

const SAMPLES: usize = 101;
const DEFAULT_ROUTINES: usize = 1024;
const MAX_ROUTINES: usize = 100_000;
const YIELDS_PER_ROUTINE: usize = 32;
const STACK_BYTES: usize = 64 * 1024;
const WORKERS: usize = 4;

static ROUTINES_STARTED: AtomicUsize = AtomicUsize::new(0);
static ROUTINES_RESUMED: AtomicUsize = AtomicUsize::new(0);
static ROUTINES_COMPLETED: AtomicUsize = AtomicUsize::new(0);

fn percentile(sorted: &[u128], percentile: usize) -> u128 {
    let rank = sorted.len().saturating_mul(percentile).div_ceil(100);
    sorted[rank.saturating_sub(1)]
}

fn main() -> Result<(), Box<dyn Error>> {
    let routines = std::env::var("RUST_GMP_YIELD_RESUME_ROUTINES")
        .map(|value| value.parse::<usize>())
        .unwrap_or(Ok(DEFAULT_ROUTINES))?;
    if !(1..=MAX_ROUTINES).contains(&routines) {
        return Err(format!("routine count must be in 1..={MAX_ROUTINES}").into());
    }

    println!(
        "stackful_yield_resume arch={} os={} workers={WORKERS} routines={routines} yields_per_routine={YIELDS_PER_ROUTINE} stack_bytes={STACK_BYTES} samples={SAMPLES} workload=production_scheduler_resume",
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let mut ns_per_resume = Vec::with_capacity(SAMPLES);
    for sample in 0..SAMPLES {
        let manager = GoInspiredStackManager::new(StackConfig::new(STACK_BYTES)?)?;
        let backend = StackBackend::GoInspired(manager.clone());
        let scheduler = Scheduler::new(
            WORKERS,
            routines.saturating_add(8),
            routines.saturating_add(8),
            routines.saturating_add(8),
        )?;

        // Warm the same scheduler, worker stacks, allocator and continuation path.
        let warm_routine = Routine::new_production(&backend, RoutineMetadata::new())?;
        warm_routine.publish()?;
        let mut warm_item = WorkItem::new(warm_routine.clone(), || {
            for _ in 0..2 {
                if ExecutionPermit::yield_current().is_err() {
                    std::process::abort();
                }
            }
        });
        let warm_completion = warm_item
            .take_completion_handle()
            .ok_or("missing warm-up completion handle")?;
        scheduler.submit(warm_item)?;
        if scheduler.run_until_idle(3)? != 3 {
            return Err("stackful warm-up did not complete three dispatches".into());
        }
        warm_completion.join()?;
        drop(warm_routine);
        let stack_allocation_baseline = manager.metrics()?.allocations;

        let mut completions = Vec::with_capacity(routines);
        for _ in 0..routines {
            let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
            routine.publish()?;
            let mut item = WorkItem::new(routine, || {
                ROUTINES_STARTED.fetch_add(1, Ordering::Relaxed);
                for _ in 0..YIELDS_PER_ROUTINE {
                    if ExecutionPermit::yield_current().is_err() {
                        std::process::abort();
                    }
                    ROUTINES_RESUMED.fetch_add(1, Ordering::Relaxed);
                    black_box(());
                }
                ROUTINES_COMPLETED.fetch_add(1, Ordering::Relaxed);
            });
            completions.push(
                item.take_completion_handle()
                    .ok_or("missing completion handle")?,
            );
            scheduler.submit(item)?;
        }

        let ns_per_resume_sample = resume_metrics::measure_sample(
            &scheduler,
            &manager,
            completions,
            routines,
            sample,
            YIELDS_PER_ROUTINE,
            stack_allocation_baseline,
        )?;
        ns_per_resume.push(ns_per_resume_sample);

        scheduler.shutdown()?;
        if let (Some(mut latencies), Some(mut allocations)) =
            (resume_latency_ns, resume_allocations)
        {
            latencies.sort_unstable();
            allocations.sort_unstable();
            let p50 = percentile(&latencies, 50);
            let p95 = percentile(&latencies, 95);
            let p99 = percentile(&latencies, 99);
            let max_observed = latencies[latencies.len() - 1];
            let alloc_p50 = percentile(&allocations, 50);
            let alloc_p95 = percentile(&allocations, 95);
            let alloc_p99 = percentile(&allocations, 99);
            let alloc_max = allocations[allocations.len() - 1];
            println!(
                "stackful_yield_resume_resume_distribution sample={sample} count={} latency_unit=dispatch_ns percentile_method=nearest_rank p50={p50} p95={p95} p99={p99} max_latency_observed={max_observed} allocation_calls_p50={alloc_p50} allocation_calls_p95={alloc_p95} allocation_calls_p99={alloc_p99} allocation_calls_max={alloc_max}",
                latencies.len()
            );
        }
    }

    ns_per_resume.sort_unstable();
    let p50 = percentile(&ns_per_resume, 50);
    let p95 = percentile(&ns_per_resume, 95);
    let p99 = percentile(&ns_per_resume, 99);
    let maximum = ns_per_resume[ns_per_resume.len() - 1];
    let minimum = ns_per_resume[0];
    println!(
        "stackful_yield_resume_summary unit=batch_ns_per_resume samples={SAMPLES} percentile_method=nearest_rank p50={p50} p95={p95} p99={p99} max_observed={maximum} min={minimum} spread={}",
        maximum - minimum
    );
    Ok(())
}
