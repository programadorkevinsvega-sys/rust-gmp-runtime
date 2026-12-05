//! Measures actual stackful yield/resume through the production Scheduler.
//!
//! Unlike context_switching, each measured dispatch after the first resumes the
//! saved instruction pointer and stack of the same Routine.
#![expect(
    unsafe_code,
    reason = "the benchmark counts allocator calls via the GlobalAlloc contract"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::error::Error;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};

struct CountingSystem;

static ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: This allocator forwards every operation unchanged to System and only
// adds a relaxed atomic counter for successful allocation/reallocation calls.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Forward the allocator contract and layout unchanged to System.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: The pointer and layout are passed back unchanged to System.
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: Forward the original allocation, layout, and requested size.
        let replacement = unsafe { System.realloc(pointer, layout, new_size) };
        if !replacement.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        replacement
    }
}

#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;

const SAMPLES: usize = 101;
const DEFAULT_ROUTINES: usize = 1024;
const MAX_ROUTINES: usize = 100_000;
const YIELDS_PER_ROUTINE: usize = 32;
const STACK_BYTES: usize = 64 * 1024;
const WORKERS: usize = 4;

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
                for _ in 0..YIELDS_PER_ROUTINE {
                    if ExecutionPermit::yield_current().is_err() {
                        std::process::abort();
                    }
                    black_box(());
                }
            });
            completions.push(
                item.take_completion_handle()
                    .ok_or("missing completion handle")?,
            );
            scheduler.submit(item)?;
        }

        // Warm the allocator and worker dispatch paths outside the timed window.
        let expected_dispatches = routines * (YIELDS_PER_ROUTINE + 1);
        let mut dispatch_latency_ns =
            (sample == 0).then(|| Vec::with_capacity(expected_dispatches));
        let allocation_baseline = ALLOCATION_CALLS.load(Ordering::Relaxed);
        let started = Instant::now();
        for dispatch in 0..expected_dispatches {
            let dispatch_started = Instant::now();
            let dispatched = scheduler.run_until_idle(1)?;
            let latency = dispatch_started.elapsed().as_nanos();
            if dispatched != 1 {
                return Err(format!(
                    "sample {sample}: dispatch {dispatch} produced {dispatched} completions"
                )
                .into());
            }
            if let Some(latencies) = dispatch_latency_ns.as_mut() {
                latencies.push(latency);
            }
        }
        let elapsed = started.elapsed();
        let dispatched = expected_dispatches;
        let allocation_calls = ALLOCATION_CALLS
            .load(Ordering::Relaxed)
            .saturating_sub(allocation_baseline);
        for completion in completions {
            completion.join()?;
        }

        let total_resumes = routines * YIELDS_PER_ROUTINE;
        let ns_per_resume_sample = elapsed.as_nanos() / total_resumes as u128;
        ns_per_resume.push(ns_per_resume_sample);
        let metrics = manager.metrics()?;
        println!(
            "stackful_yield_resume sample={sample} elapsed_ns={} dispatches={} resumes={} ns_per_dispatch={} ns_per_resume={} allocator_calls={} allocator_calls_per_resume={:.6} stack_allocations={} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={} retained_free_slots={}",
            elapsed.as_nanos(),
            dispatched,
            total_resumes,
            elapsed.as_nanos() / dispatched as u128,
            ns_per_resume_sample,
            allocation_calls,
            allocation_calls as f64 / total_resumes as f64,
            metrics
                .allocations
                .saturating_sub(stack_allocation_baseline),
            metrics.active_stacks,
            metrics.reserved_virtual_bytes,
            metrics.accessible_virtual_bytes,
            metrics.global_free_slots + metrics.local_free_slots,
        );

        scheduler.shutdown()?;
        if let Some(mut latencies) = dispatch_latency_ns {
            latencies.sort_unstable();
            let p50 = percentile(&latencies, 50);
            let p95 = percentile(&latencies, 95);
            let p99 = percentile(&latencies, 99);
            let max_observed = latencies[latencies.len() - 1];
            println!(
                "stackful_yield_resume_dispatch_latency sample={sample} unit=dispatch_ns count={} percentile_method=nearest_rank p50={p50} p95={p95} p99={p99} max_observed={max_observed}",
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
