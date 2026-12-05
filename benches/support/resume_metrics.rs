use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rust_gmp_runtime::machine::RoutineJoinHandle;
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::GoInspiredStackManager;

use crate::counting_allocator::ALLOCATION_CALLS;

pub static ROUTINES_STARTED: AtomicUsize = AtomicUsize::new(0);
pub static ROUTINES_RESUMED: AtomicUsize = AtomicUsize::new(0);
pub static ROUTINES_COMPLETED: AtomicUsize = AtomicUsize::new(0);

pub fn percentile(sorted: &[u128], percentile: usize) -> u128 {
    let rank = sorted.len().saturating_mul(percentile).div_ceil(100);
    sorted[rank.saturating_sub(1)]
}

pub fn measure_sample(
    scheduler: &Scheduler,
    manager: &GoInspiredStackManager,
    completions: Vec<RoutineJoinHandle>,
    routines: usize,
    sample: usize,
    yields_per_routine: usize,
    stack_allocation_baseline: u64,
) -> Result<u128, Box<dyn Error>> {
    ROUTINES_STARTED.store(0, Ordering::Relaxed);
    ROUTINES_RESUMED.store(0, Ordering::Relaxed);
    ROUTINES_COMPLETED.store(0, Ordering::Relaxed);
    let expected_dispatches = routines * (yields_per_routine + 1);
    let total_resumes = routines * yields_per_routine;
    let mut resume_latency_ns = (sample == 0).then(|| Vec::with_capacity(total_resumes));
    let mut resume_allocations = (sample == 0).then(|| Vec::with_capacity(total_resumes));
    let allocation_baseline = ALLOCATION_CALLS.load(Ordering::Relaxed);
    let started = Instant::now();
    let mut initial_dispatches = 0;
    let mut resumed_dispatches = 0;
    let mut initial_allocation_calls = 0usize;
    let mut resume_allocation_calls = 0usize;
    let mut resume_elapsed_ns = 0u128;

    for dispatch in 0..expected_dispatches {
        let starts_before = ROUTINES_STARTED.load(Ordering::Relaxed);
        let resumes_before = ROUTINES_RESUMED.load(Ordering::Relaxed);
        let allocations_before = ALLOCATION_CALLS.load(Ordering::Relaxed);
        let dispatch_started = Instant::now();
        let dispatched = scheduler.run_until_idle(1)?;
        let latency = dispatch_started.elapsed().as_nanos();
        let allocations = ALLOCATION_CALLS
            .load(Ordering::Relaxed)
            .saturating_sub(allocations_before);
        if dispatched != 1 {
            return Err(format!(
                "sample {sample}: dispatch {dispatch} produced {dispatched} completions"
            )
            .into());
        }
        if ROUTINES_RESUMED.load(Ordering::Relaxed) > resumes_before {
            resumed_dispatches += 1;
            resume_elapsed_ns += latency;
            resume_allocation_calls = resume_allocation_calls.saturating_add(allocations);
            if let Some(latencies) = resume_latency_ns.as_mut() {
                latencies.push(latency);
            }
            if let Some(counts) = resume_allocations.as_mut() {
                counts.push(allocations as u128);
            }
        } else if ROUTINES_STARTED.load(Ordering::Relaxed) > starts_before {
            initial_dispatches += 1;
            initial_allocation_calls = initial_allocation_calls.saturating_add(allocations);
        } else {
            return Err(format!(
                "sample {sample}: dispatch {dispatch} was neither a start nor a resume"
            )
            .into());
        }
    }

    let elapsed = started.elapsed();
    let allocation_calls = ALLOCATION_CALLS
        .load(Ordering::Relaxed)
        .saturating_sub(allocation_baseline);
    let classified_allocations = initial_allocation_calls + resume_allocation_calls;
    let completed = ROUTINES_COMPLETED.load(Ordering::Relaxed);
    if initial_dispatches != routines
        || resumed_dispatches != total_resumes
        || completed != routines
        || allocation_calls != classified_allocations
    {
        return Err(format!(
            "sample {sample}: starts={initial_dispatches}/{routines} resumes={resumed_dispatches}/{total_resumes} completed={completed}/{routines} allocator_calls={allocation_calls} classified={classified_allocations}"
        )
        .into());
    }
    for completion in completions {
        completion.join()?;
    }
    let cleanup_started = Instant::now();
    while manager.metrics()?.active_stacks != 0 {
        if cleanup_started.elapsed() > Duration::from_secs(10) {
            return Err("completed routines did not release their stack leases".into());
        }
        std::thread::yield_now();
    }

    let ns_per_resume = resume_elapsed_ns / total_resumes as u128;
    let metrics = manager.metrics()?;
    println!(
        "stackful_yield_resume sample={sample} elapsed_ns={} dispatches={} initial_dispatches={} resumes={} ns_per_dispatch={} ns_per_resume={} allocator_calls_total={} initial_allocator_calls={} resume_allocator_calls={} allocator_calls_per_resume={:.6} stack_allocations={} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={} retained_free_slots={}",
        elapsed.as_nanos(),
        expected_dispatches,
        initial_dispatches,
        resumed_dispatches,
        elapsed.as_nanos() / expected_dispatches as u128,
        ns_per_resume,
        allocation_calls,
        initial_allocation_calls,
        resume_allocation_calls,
        resume_allocation_calls as f64 / total_resumes as f64,
        metrics.allocations.saturating_sub(stack_allocation_baseline),
        metrics.active_stacks,
        metrics.reserved_virtual_bytes,
        metrics.accessible_virtual_bytes,
        metrics.global_free_slots + metrics.local_free_slots,
    );

    if let (Some(mut latencies), Some(mut allocations)) =
        (resume_latency_ns, resume_allocations)
    {
        latencies.sort_unstable();
        allocations.sort_unstable();
        println!(
            "stackful_yield_resume_resume_distribution sample={sample} count={} latency_unit=dispatch_ns percentile_method=nearest_rank p50={} p95={} p99={} max_latency_observed={} allocation_calls_p50={} allocation_calls_p95={} allocation_calls_p99={} allocation_calls_max={}",
            latencies.len(),
            percentile(&latencies, 50),
            percentile(&latencies, 95),
            percentile(&latencies, 99),
            latencies[latencies.len() - 1],
            percentile(&allocations, 50),
            percentile(&allocations, 95),
            percentile(&allocations, 99),
            allocations[allocations.len() - 1],
        );
    }
    Ok(ns_per_resume)
}
