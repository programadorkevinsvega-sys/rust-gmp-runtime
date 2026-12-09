use std::error::Error;
use std::sync::atomic::Ordering;
use std::time::Instant;

use rust_gmp_runtime::scheduler::Scheduler;

use super::super::{ROUTINES_COMPLETED, ROUTINES_RESUMED, ROUTINES_STARTED};
use crate::counting_allocator::{ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS};
#[cfg(feature = "allocation-instrumentation")]
use crate::counting_allocator::maybe_start_allocation_trace;

pub(super) struct DispatchMetrics {
    pub(super) initial_dispatches: usize,
    pub(super) resumed_dispatches: usize,
    pub(super) initial_allocation_calls: usize,
    pub(super) resume_allocation_calls: usize,
    pub(super) nonterminal_allocation_calls: usize,
    pub(super) terminal_allocation_calls: usize,
    pub(super) nonterminal_allocation_bytes: usize,
    pub(super) terminal_allocation_bytes: usize,
    pub(super) nonterminal_reallocations: usize,
    pub(super) terminal_reallocations: usize,
    pub(super) terminal_dispatches: usize,
    pub(super) resume_elapsed_ns: u128,
    pub(super) resume_latency_ns: Option<Vec<u128>>,
}

pub(super) fn run_dispatches(
    scheduler: &Scheduler,
    sample: usize,
    routines: usize,
    expected_dispatches: usize,
    mut resume_latency_ns: Option<Vec<u128>>,
) -> Result<DispatchMetrics, Box<dyn Error>> {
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
    #[cfg(feature = "allocation-instrumentation")]
    let mut allocation_trace_started = false;
    let mut resume_elapsed_ns = 0u128;

    for dispatch in 0..expected_dispatches {
        let starts_before = ROUTINES_STARTED.load(Ordering::Relaxed);
        #[cfg(feature = "allocation-instrumentation")]
        let resumes_before = ROUTINES_RESUMED.load(Ordering::Relaxed);
        let completed_before = ROUTINES_COMPLETED.load(Ordering::Relaxed);
        #[cfg(feature = "allocation-instrumentation")]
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

    Ok(DispatchMetrics {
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
    })
}
