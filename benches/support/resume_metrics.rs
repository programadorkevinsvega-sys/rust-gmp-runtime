use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItemCompletionHandle;
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::GoInspiredStackManager;

use crate::counting_allocator::{
    ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS, allocation_trace_requested,
    maybe_start_allocation_trace, print_allocation_traces,
};
use crate::stack_idle::wait_for_no_active_stacks;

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
    completions: Vec<WorkItemCompletionHandle>,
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
    let mut nonterminal_allocations = (sample == 0).then(|| Vec::with_capacity(total_resumes));
    let mut terminal_allocations = (sample == 0).then(|| Vec::with_capacity(routines));
    let _trace_requested = allocation_trace_requested();
    let allocation_baseline = ALLOCATION_CALLS.load(Ordering::Relaxed);
    let allocation_bytes_baseline = ALLOCATION_BYTES.load(Ordering::Relaxed);
    let reallocations_baseline = REALLOCATION_CALLS.load(Ordering::Relaxed);
    let started = Instant::now();
    let mut initial_dispatches = 0;
    let mut resumed_dispatches = 0;
    let mut initial_allocation_calls = 0usize;
    let mut resume_allocation_calls = 0usize;
    let mut nonterminal_allocation_calls = 0usize;
    let mut terminal_allocation_calls = 0usize;
    let mut nonterminal_allocation_bytes = 0usize;
    let mut terminal_allocation_bytes = 0usize;
    let mut nonterminal_reallocations = 0usize;
    let mut terminal_reallocations = 0usize;
    let mut terminal_dispatches = 0usize;
    let mut allocation_trace_started = false;
    let mut resume_elapsed_ns = 0u128;

    for dispatch in 0..expected_dispatches {
        let starts_before = ROUTINES_STARTED.load(Ordering::Relaxed);
        let resumes_before = ROUTINES_RESUMED.load(Ordering::Relaxed);
        let completed_before = ROUTINES_COMPLETED.load(Ordering::Relaxed);
        maybe_start_allocation_trace(
            sample,
            starts_before,
            routines,
            resumes_before,
            &mut allocation_trace_started,
        );
        let allocations_before = ALLOCATION_CALLS.load(Ordering::Relaxed);
        let bytes_before = ALLOCATION_BYTES.load(Ordering::Relaxed);
        let reallocations_before = REALLOCATION_CALLS.load(Ordering::Relaxed);
        let dispatch_started = Instant::now();
        let dispatched = scheduler.run_until_idle(1)?;
        let latency = dispatch_started.elapsed().as_nanos();
        let allocations = ALLOCATION_CALLS
            .load(Ordering::Relaxed)
            .saturating_sub(allocations_before);
        let allocated_bytes = ALLOCATION_BYTES
            .load(Ordering::Relaxed)
            .saturating_sub(bytes_before);
        let reallocations = REALLOCATION_CALLS
            .load(Ordering::Relaxed)
            .saturating_sub(reallocations_before);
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
            let terminal = ROUTINES_COMPLETED.load(Ordering::Relaxed) > completed_before;
            if terminal {
                terminal_dispatches += 1;
                terminal_allocation_calls =
                    terminal_allocation_calls.saturating_add(allocations);
                terminal_allocation_bytes =
                    terminal_allocation_bytes.saturating_add(allocated_bytes);
                terminal_reallocations =
                    terminal_reallocations.saturating_add(reallocations);
            } else {
                nonterminal_allocation_calls =
                    nonterminal_allocation_calls.saturating_add(allocations);
                nonterminal_allocation_bytes =
                    nonterminal_allocation_bytes.saturating_add(allocated_bytes);
                nonterminal_reallocations =
                    nonterminal_reallocations.saturating_add(reallocations);
            }
            if let Some(latencies) = resume_latency_ns.as_mut() {
                latencies.push(latency);
            }
            if let Some(counts) = resume_allocations.as_mut() {
                counts.push(allocations as u128);
            }
            if let Some(counts) = nonterminal_allocations.as_mut() {
                if !terminal {
                    counts.push(allocations as u128);
                }
            }
            if let Some(counts) = terminal_allocations.as_mut() {
                if terminal {
                    counts.push(allocations as u128);
                }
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
    let allocation_bytes = ALLOCATION_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(allocation_bytes_baseline);
    let reallocations = REALLOCATION_CALLS
        .load(Ordering::Relaxed)
        .saturating_sub(reallocations_baseline);
    let classified_allocations = initial_allocation_calls + resume_allocation_calls;
    let unclassified_allocations = allocation_calls.saturating_sub(classified_allocations);
    print_allocation_traces(sample);
    let completed = ROUTINES_COMPLETED.load(Ordering::Relaxed);
    if initial_dispatches != routines
        || resumed_dispatches != total_resumes
        || completed != routines
        || terminal_dispatches != routines
        || allocation_calls < classified_allocations
    {
        return Err(format!(
            "sample {sample}: starts={initial_dispatches}/{routines} resumes={resumed_dispatches}/{total_resumes} completed={completed}/{routines} allocator_calls={allocation_calls} classified={classified_allocations} unclassified={unclassified_allocations} terminal_dispatches={terminal_dispatches}/{routines}"
        )
        .into());
    }
    for completion in completions {
        completion.join()?;
    }
    wait_for_no_active_stacks(manager, "resume benchmark")?;

    let ns_per_resume = resume_elapsed_ns / total_resumes as u128;
    let metrics = manager.metrics()?;
    println!(
        "stackful_yield_resume sample={sample} elapsed_ns={} dispatches={} initial_dispatches={} resumes={} ns_per_dispatch={} ns_per_resume={} allocator_calls_total={} allocator_bytes_total={} reallocations_total={} initial_allocator_calls={} resume_allocator_calls={} allocator_calls_per_resume={:.6} nonterminal_resume_allocator_calls={} nonterminal_allocations_per_resume={:.6} nonterminal_allocated_bytes={} nonterminal_reallocations={} terminal_resume_allocator_calls={} terminal_allocations_per_terminal_resume={:.6} terminal_allocated_bytes={} terminal_reallocations={} unclassified_allocator_calls={} stack_allocations={} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={} retained_free_slots={}",
        elapsed.as_nanos(),
        expected_dispatches,
        initial_dispatches,
        resumed_dispatches,
        elapsed.as_nanos() / expected_dispatches as u128,
        ns_per_resume,
        allocation_calls,
        allocation_bytes,
        reallocations,
        initial_allocation_calls,
        resume_allocation_calls,
        resume_allocation_calls as f64 / total_resumes as f64,
        nonterminal_allocation_calls,
        nonterminal_allocation_calls as f64 / (total_resumes - routines) as f64,
        nonterminal_allocation_bytes,
        nonterminal_reallocations,
        terminal_allocation_calls,
        terminal_allocation_calls as f64 / routines as f64,
        terminal_allocation_bytes,
        terminal_reallocations,
        unclassified_allocations,
        metrics
            .allocations
            .saturating_sub(stack_allocation_baseline),
        metrics.active_stacks,
        metrics.reserved_virtual_bytes,
        metrics.accessible_virtual_bytes,
        metrics.global_free_slots + metrics.local_free_slots,
    );

    if let (Some(mut latencies), Some(mut allocations), Some(mut nonterminal), Some(mut terminal)) = (
        resume_latency_ns,
        resume_allocations,
        nonterminal_allocations,
        terminal_allocations,
    ) {
        latencies.sort_unstable();
        allocations.sort_unstable();
        nonterminal.sort_unstable();
        terminal.sort_unstable();
        println!(
            "stackful_yield_resume_resume_distribution sample={sample} count={} latency_unit=dispatch_ns percentile_method=nearest_rank p50={} p95={} p99={} max_latency_observed={} allocation_calls_p50={} allocation_calls_p95={} allocation_calls_p99={} allocation_calls_max={} nonterminal_allocation_calls_p50={} nonterminal_allocation_calls_p95={} nonterminal_allocation_calls_p99={} terminal_allocation_calls_p50={} terminal_allocation_calls_p95={} terminal_allocation_calls_p99={}",
            latencies.len(),
            percentile(&latencies, 50),
            percentile(&latencies, 95),
            percentile(&latencies, 99),
            latencies[latencies.len() - 1],
            percentile(&allocations, 50),
            percentile(&allocations, 95),
            percentile(&allocations, 99),
            allocations[allocations.len() - 1],
            percentile(&nonterminal, 50),
            percentile(&nonterminal, 95),
            percentile(&nonterminal, 99),
            percentile(&terminal, 50),
            percentile(&terminal, 95),
            percentile(&terminal, 99),
        );
    }
    Ok(ns_per_resume)
}
