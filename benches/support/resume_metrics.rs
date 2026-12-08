use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItemCompletionHandle;
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::GoInspiredStackManager;

use crate::counting_allocator::{
    ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS, allocation_bytes_requested,
    allocation_trace_requested, maybe_start_allocation_trace, print_allocation_traces,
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
    #[cfg(feature = "allocation-instrumentation")]
    rust_gmp_runtime::metrics::allocation_instrumentation::reset();
    let expected_dispatches = routines * (yields_per_routine + 1);
    let total_resumes = routines * yields_per_routine;
    let mut resume_latency_ns = (sample == 0).then(|| Vec::with_capacity(total_resumes));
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
                terminal_allocation_calls = terminal_allocation_calls.saturating_add(allocations);
                terminal_allocation_bytes =
                    terminal_allocation_bytes.saturating_add(allocated_bytes);
                terminal_reallocations = terminal_reallocations.saturating_add(reallocations);
            } else {
                nonterminal_allocation_calls =
                    nonterminal_allocation_calls.saturating_add(allocations);
                nonterminal_allocation_bytes =
                    nonterminal_allocation_bytes.saturating_add(allocated_bytes);
                nonterminal_reallocations = nonterminal_reallocations.saturating_add(reallocations);
                // Keep the sample running so tracing and per-thread counters can
                // collect evidence from every remaining resume before failing.
            }
            if let Some(latencies) = resume_latency_ns.as_mut() {
                latencies.push(latency);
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
    print_allocation_attribution(sample);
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
        "stackful_yield_resume sample={sample} elapsed_ns={} dispatches={} initial_dispatches={} resumes={} ns_per_dispatch={} ns_per_resume={} allocator_calls_total={} allocator_bytes_total={} allocation_bytes_enabled={} reallocations_total={} initial_allocator_calls={} resume_allocator_calls={} allocator_calls_per_resume={:.6} nonterminal_resume_allocator_calls={} nonterminal_allocations_per_resume={:.6} nonterminal_allocated_bytes={} nonterminal_reallocations={} terminal_resume_allocator_calls={} terminal_allocations_per_terminal_resume={:.6} terminal_allocated_bytes={} terminal_reallocations={} unclassified_allocator_calls={} stack_allocations={} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={} retained_free_slots={}",
        elapsed.as_nanos(),
        expected_dispatches,
        initial_dispatches,
        resumed_dispatches,
        elapsed.as_nanos() / expected_dispatches as u128,
        ns_per_resume,
        allocation_calls,
        allocation_bytes,
        allocation_bytes_requested(),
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
    if let Some(mut latencies) = resume_latency_ns {
        latencies.sort_unstable();
        println!(
            "stackful_yield_resume_resume_distribution sample={sample} count={} latency_unit=dispatch_ns percentile_method=nearest_rank p50={} p95={} p99={} max_latency_observed={}",
            latencies.len(),
            percentile(&latencies, 50),
            percentile(&latencies, 95),
            percentile(&latencies, 99),
            latencies[latencies.len() - 1],
        );
    }
    if nonterminal_allocation_calls != 0 || nonterminal_reallocations != 0 {
        return Err(format!(
            "P0 allocation invariant failed after warm-up: sample={sample} nonterminal_resumes={} nonterminal_allocation_calls={} nonterminal_allocated_bytes={} nonterminal_reallocations={}; required zero allocations and reallocations on every nonterminal resume",
            total_resumes - routines,
            nonterminal_allocation_calls,
            nonterminal_allocation_bytes,
            nonterminal_reallocations,
        ).into());
    }
    Ok(ns_per_resume)
}

#[cfg(feature = "allocation-instrumentation")]
fn print_allocation_attribution(sample: usize) {
    if let Some(attribution) = rust_gmp_runtime::metrics::allocation_instrumentation::snapshot() {
        for (stage, counters) in [
            ("scheduler_selection", attribution.scheduler_stages[0]),
            ("continuation_publication", attribution.scheduler_stages[1]),
        ] {
            println!(
                "stackful_allocation_thread sample={sample} thread=scheduler stage={stage} calls={} bytes={} reallocations={}",
                counters.calls,
                counters.bytes,
                counters.reallocations,
            );
        }
        for worker in attribution.workers {
            for (stage, counters) in [
                ("worker_dispatch", worker.stages[2]),
                ("routine_start", worker.stages[3]),
                ("routine_resume", worker.stages[4]),
                ("outcome_publication", worker.stages[5]),
            ] {
                println!(
                    "stackful_allocation_thread sample={sample} thread=worker-{} stage={stage} calls={} bytes={} reallocations={}",
                    worker.worker_index,
                    counters.calls,
                    counters.bytes,
                    counters.reallocations,
                );
            }
        }
        println!(
            "stackful_allocation_thread sample={sample} thread=unclassified stage=outside_dispatch calls={} bytes={} reallocations={}",
            attribution.unclassified.calls,
            attribution.unclassified.bytes,
            attribution.unclassified.reallocations,
        );
    }
}

#[cfg(not(feature = "allocation-instrumentation"))]
fn print_allocation_attribution(_sample: usize) {}
