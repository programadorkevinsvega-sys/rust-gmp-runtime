use std::error::Error;
use std::sync::atomic::Ordering;
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItemCompletionHandle;
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::GoInspiredStackManager;

use super::{ROUTINES_COMPLETED, ROUTINES_RESUMED, ROUTINES_STARTED};
use crate::counting_allocator::{
    ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS, allocation_bytes_requested,
    allocation_trace_requested, maybe_start_allocation_trace, print_allocation_traces,
};
use crate::stack_idle::wait_for_no_active_stacks;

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
    if !allocation_bytes_requested() {
        return Err(
            "allocation-instrumentation requires RUST_GMP_COUNT_ALLOCATION_BYTES=1 so calls and bytes are measured together"
                .into(),
        );
    }
    let expected_dispatches = routines * (yields_per_routine + 1);
    let total_resumes = routines * yields_per_routine;
    let mut resume_latency_ns = (sample == 0).then(|| Vec::with_capacity(total_resumes));
    let _trace_requested = allocation_trace_requested();
    let cpu_hz = process_cpu_clock_ticks_per_second();
    let cpu_before = process_cpu_ticks();
    // Reset stage counters only after benchmark-owned buffers and CPU probes
    // are initialized, so the stage totals reconcile with the measured allocator.
    #[cfg(feature = "allocation-instrumentation")]
    rust_gmp_runtime::metrics::allocation_instrumentation::reset();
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
                // Continue collecting trace and attribution before failing.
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
    let cpu_after = process_cpu_ticks();
    let cpu_ticks = cpu_before
        .zip(cpu_after)
        .map(|(before, after)| after.saturating_sub(before));
    let cpu_time_ns = cpu_ticks
        .zip(cpu_hz)
        .map(|(ticks, hz)| ticks as u128 * 1_000_000_000 / hz as u128);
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
    crate::resume_report::print_allocation_attribution(
        sample,
        allocation_calls,
        allocation_bytes,
        reallocations,
    )?;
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
    crate::resume_report::print_sample_summary(crate::resume_report::SampleSummary {
        sample,
        elapsed_ns: elapsed.as_nanos(),
        cpu_ticks,
        cpu_time_ns,
        dispatches: expected_dispatches,
        initial_dispatches,
        resumes: resumed_dispatches,
        ns_per_dispatch: elapsed.as_nanos() / expected_dispatches as u128,
        ns_per_resume,
        allocation_calls,
        allocation_bytes,
        allocation_bytes_enabled: allocation_bytes_requested(),
        reallocations,
        initial_allocation_calls,
        resume_allocation_calls,
        total_resumes,
        nonterminal_allocation_calls,
        nonterminal_allocation_bytes,
        nonterminal_reallocations,
        terminal_allocation_calls,
        routines,
        terminal_allocation_bytes,
        terminal_reallocations,
        unclassified_allocations,
        stack_allocations: metrics
            .allocations
            .saturating_sub(stack_allocation_baseline),
        active_stacks: metrics.active_stacks,
        reserved_virtual_bytes: metrics.reserved_virtual_bytes,
        accessible_virtual_bytes: metrics.accessible_virtual_bytes,
        retained_free_slots: metrics.global_free_slots + metrics.local_free_slots,
        resume_latencies: resume_latency_ns,
    });
    if nonterminal_allocation_calls != 0
        || nonterminal_allocation_bytes != 0
        || nonterminal_reallocations != 0
    {
        return Err(format!(
            "P0 allocation invariant failed after warm-up: sample={sample} nonterminal_resumes={} nonterminal_allocation_calls={} nonterminal_allocated_bytes={} nonterminal_reallocations={}; required zero allocation calls, zero allocated bytes, and zero reallocations on every nonterminal resume",
            total_resumes - routines,
            nonterminal_allocation_calls,
            nonterminal_allocation_bytes,
            nonterminal_reallocations,
        ).into());
    }
    Ok(ns_per_resume)
}

fn process_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let fields = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .collect::<Vec<_>>();
    let user = fields.get(11)?.parse::<u64>().ok()?;
    let system = fields.get(12)?.parse::<u64>().ok()?;
    Some(user.saturating_add(system))
}

fn process_cpu_clock_ticks_per_second() -> Option<u64> {
    let output = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .ok()?;
    std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()
}
