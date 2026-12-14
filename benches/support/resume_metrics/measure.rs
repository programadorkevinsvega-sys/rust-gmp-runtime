use std::error::Error;

use super::ROUTINES_COMPLETED;
use super::StackMetricsBaseline;

#[path = "../resume_metrics_cpu.rs"]
mod cpu;
#[path = "../resume_metrics_dispatch.rs"]
mod dispatch;
#[path = "../resume_metrics_validation.rs"]
mod validation;
use std::sync::atomic::Ordering;
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItemCompletionHandle;
use rust_gmp_runtime::stack::GoInspiredStackManager;

#[cfg(feature = "allocation-instrumentation")]
use crate::counting_allocator::set_measurement_enabled;



use crate::counting_allocator::{
    ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS, allocation_bytes_requested,
};
#[cfg(feature = "allocation-instrumentation")]
use crate::counting_allocator::{allocation_trace_requested, print_allocation_traces};
use crate::stack_idle::wait_for_no_active_stacks;

pub fn measure_sample(
    manager: &GoInspiredStackManager,
    completions: Vec<WorkItemCompletionHandle>,
    routines: usize,
    sample: usize,
    yields_per_routine: usize,
    serial: bool,
    baseline: StackMetricsBaseline,
) -> Result<u128, Box<dyn Error>> {
    let stack_allocation_baseline = baseline.allocations;
    let stack_mmap_baseline = baseline.mmap_calls;
    let stack_mprotect_baseline = baseline.mprotect_calls;
    #[cfg(feature = "allocation-instrumentation")]
    if !allocation_bytes_requested() {
        return Err(
            "allocation-instrumentation requires RUST_GMP_COUNT_ALLOCATION_BYTES=1 so calls and bytes are measured together"
                .into(),
        );
    }
    let expected_dispatches = routines * (yields_per_routine + 1);
    let total_resumes = routines * yields_per_routine;
    let resume_latency_ns = (sample == 0).then(|| Vec::with_capacity(total_resumes));
    #[cfg(feature = "allocation-instrumentation")]
    let _trace_requested = allocation_trace_requested();
    let cpu_hz = cpu::clock_ticks_per_second();
    let cpu_before = cpu::ticks();
    // Reset stage counters only after benchmark-owned buffers and CPU probes
    // are initialized, so the stage totals reconcile with the measured allocator.
    #[cfg(feature = "allocation-instrumentation")]
    rust_gmp_runtime::metrics::allocation_instrumentation::reset();
    let allocation_baseline = ALLOCATION_CALLS.load(Ordering::Relaxed);
    let allocation_bytes_baseline = ALLOCATION_BYTES.load(Ordering::Relaxed);
    let reallocations_baseline = REALLOCATION_CALLS.load(Ordering::Relaxed);
    #[cfg(feature = "allocation-instrumentation")]
    set_measurement_enabled(true);
    let started = Instant::now();
    let dispatch_metrics = dispatch::run_dispatches(
        sample,
        routines,
        expected_dispatches,
        resume_latency_ns,
        serial,
    )?;
    #[cfg(feature = "allocation-instrumentation")]
    set_measurement_enabled(false);
    let elapsed = started.elapsed();
    let dispatch::DispatchMetrics {
        initial_dispatches,
        resumed_dispatches,
        initial_allocation_calls,
        resume_allocation_calls,
        nonterminal_allocation_calls,
        terminal_allocation_calls,
        nonterminal_allocation_bytes,
        terminal_allocation_bytes,
        nonterminal_reallocations,
        terminal_reallocations,
        terminal_dispatches,
        resume_elapsed_ns,
        resume_latency_ns,
    } = dispatch_metrics;
    let cpu_after = cpu::ticks();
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
    #[cfg(feature = "allocation-instrumentation")]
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
    let resume_mmap_calls = metrics.mmap_calls.saturating_sub(stack_mmap_baseline);
    let resume_mprotect_calls = metrics
        .mprotect_calls
        .saturating_sub(stack_mprotect_baseline);
    println!(
        "stackful_resume_memory_syscalls sample={sample} mmap_calls_during_resume={resume_mmap_calls} mprotect_calls_during_resume={resume_mprotect_calls}"
    );
    if resume_mmap_calls != 0 || resume_mprotect_calls != 0 {
        return Err(format!(
            "nonterminal resume memory syscall invariant failed: mmap_calls={resume_mmap_calls} mprotect_calls={resume_mprotect_calls}"
        ).into());
    }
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
    if routines == 1 {
        validation::ensure_zero_nonterminal_allocations(
            sample,
            total_resumes,
            routines,
            nonterminal_allocation_calls,
            nonterminal_allocation_bytes,
            nonterminal_reallocations,
        )?;
        println!(
            "stackful_nonterminal_allocation_gate sample={sample} status=passed nonterminal_resumes={}",
            total_resumes - routines
        );
    } else {
        println!(
            "stackful_nonterminal_allocation_gate sample={sample} status=skipped reason=process_global_allocator_counters_cannot_be_attributed_across_concurrent_routines routines={routines}"
        );
    }
    Ok(ns_per_resume)
}
