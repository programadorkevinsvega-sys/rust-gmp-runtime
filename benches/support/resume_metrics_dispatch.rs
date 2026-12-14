use std::error::Error;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::super::{RESUME_GATE, ROUTINES_COMPLETED, ROUTINES_RESUMED, ROUTINES_STARTED};
#[cfg(feature = "allocation-instrumentation")]
use crate::counting_allocator::maybe_start_allocation_trace;
use crate::counting_allocator::{ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS};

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
    sample: usize,
    routines: usize,
    expected_dispatches: usize,
    mut resume_latency_ns: Option<Vec<u128>>,
    serial: bool,
) -> Result<DispatchMetrics, Box<dyn Error>> {
    let total_resumes = expected_dispatches
        .checked_sub(routines)
        .ok_or("expected dispatch count is smaller than routine count")?;
    if expected_dispatches != routines.saturating_add(total_resumes) {
        return Err("yield-resume dispatch count overflowed".into());
    }

    #[cfg(feature = "allocation-instrumentation")]
    let mut allocation_trace_started = false;

    if serial {
        if routines != 1 {
            return Err("serial resume attribution requires exactly one routine".into());
        }

        // The routine is held at its entry gate until allocator baselines and
        // trace state are ready. Each subsequent gate release permits exactly
        // one saved-context resume; the routine parks at the gate again.
        let initial_calls_before = ALLOCATION_CALLS.load(Ordering::Relaxed);
        RESUME_GATE.store(1, Ordering::Release);
        wait_for_counter(&ROUTINES_STARTED, 1, "initial routine start")?;

        #[cfg(feature = "allocation-instrumentation")]
        maybe_start_allocation_trace(
            sample,
            1,
            routines,
            0,
            &mut allocation_trace_started,
        );

        let initial_allocation_calls = ALLOCATION_CALLS
            .load(Ordering::Relaxed)
            .saturating_sub(initial_calls_before);

        let mut resume_allocation_calls = 0usize;
        let mut nonterminal_allocation_calls = 0usize;
        let mut terminal_allocation_calls = 0usize;
        let mut nonterminal_allocation_bytes = 0usize;
        let mut terminal_allocation_bytes = 0usize;
        let mut nonterminal_reallocations = 0usize;
        let mut terminal_reallocations = 0usize;
        let mut resume_elapsed_ns = 0u128;

        for resume_index in 0..total_resumes {
            #[cfg(feature = "allocation-instrumentation")]
            maybe_start_allocation_trace(
                sample,
                1,
                routines,
                resume_index,
                &mut allocation_trace_started,
            );

            let calls_before = ALLOCATION_CALLS.load(Ordering::Relaxed);
            let bytes_before = ALLOCATION_BYTES.load(Ordering::Relaxed);
            let reallocations_before = REALLOCATION_CALLS.load(Ordering::Relaxed);
            let dispatch_started = Instant::now();

            RESUME_GATE.store(resume_index + 2, Ordering::Release);
            wait_for_counter(
                &ROUTINES_RESUMED,
                resume_index + 1,
                "saved-context resume",
            )?;
            let terminal = resume_index + 1 == total_resumes;
            if terminal {
                wait_for_counter(&ROUTINES_COMPLETED, routines, "terminal routine completion")?;
            }
            let latency = dispatch_started.elapsed().as_nanos();
            resume_elapsed_ns = resume_elapsed_ns.saturating_add(latency);

            let calls = ALLOCATION_CALLS
                .load(Ordering::Relaxed)
                .saturating_sub(calls_before);
            let bytes = ALLOCATION_BYTES
                .load(Ordering::Relaxed)
                .saturating_sub(bytes_before);
            let reallocations = REALLOCATION_CALLS
                .load(Ordering::Relaxed)
                .saturating_sub(reallocations_before);

            resume_allocation_calls = resume_allocation_calls.saturating_add(calls);
            if terminal {
                terminal_allocation_calls = terminal_allocation_calls.saturating_add(calls);
                terminal_allocation_bytes = terminal_allocation_bytes.saturating_add(bytes);
                terminal_reallocations = terminal_reallocations.saturating_add(reallocations);
            } else {
                nonterminal_allocation_calls =
                    nonterminal_allocation_calls.saturating_add(calls);
                nonterminal_allocation_bytes =
                    nonterminal_allocation_bytes.saturating_add(bytes);
                nonterminal_reallocations =
                    nonterminal_reallocations.saturating_add(reallocations);
            }
            if let Some(latencies) = resume_latency_ns.as_mut() {
                latencies.push(latency);
            }
        }

        return Ok(DispatchMetrics {
            initial_dispatches: 1,
            resumed_dispatches: total_resumes,
            initial_allocation_calls,
            resume_allocation_calls,
            nonterminal_allocation_calls,
            terminal_allocation_calls,
            nonterminal_allocation_bytes,
            terminal_allocation_bytes,
            nonterminal_reallocations,
            terminal_reallocations,
            terminal_dispatches: 1,
            resume_elapsed_ns,
            resume_latency_ns,
        });
    }

    // Concurrent runs deliberately report process-global allocator activity as
    // unclassified. A single process-wide counter cannot attribute allocations
    // to one of several simultaneously running routines. Completion counters
    // remain exact and are the correctness gate for the parallel workload.
    let started = Instant::now();
    RESUME_GATE.store(1, Ordering::Release);
    wait_for_counter(&ROUTINES_STARTED, routines, "parallel routine starts")?;
    wait_for_counter(&ROUTINES_RESUMED, total_resumes, "parallel routine resumes")?;
    wait_for_counter(&ROUTINES_COMPLETED, routines, "parallel routine completions")?;
    let elapsed = started.elapsed().as_nanos();

    Ok(DispatchMetrics {
        initial_dispatches: routines,
        resumed_dispatches: total_resumes,
        initial_allocation_calls: 0,
        resume_allocation_calls: 0,
        nonterminal_allocation_calls: 0,
        terminal_allocation_calls: 0,
        nonterminal_allocation_bytes: 0,
        terminal_allocation_bytes: 0,
        nonterminal_reallocations: 0,
        terminal_reallocations: 0,
        terminal_dispatches: routines,
        resume_elapsed_ns: elapsed,
        resume_latency_ns: None,
    })
}

fn wait_for_counter(
    counter: &std::sync::atomic::AtomicUsize,
    expected: usize,
    stage: &str,
) -> Result<(), Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(180);
    while counter.load(Ordering::Acquire) < expected {
        if Instant::now() >= deadline {
            return Err(format!(
                "timed out waiting for {stage}: observed={} expected={expected}",
                counter.load(Ordering::Relaxed)
            )
            .into());
        }
        std::hint::spin_loop();
    }
    Ok(())
}
