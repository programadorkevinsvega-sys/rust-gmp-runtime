use crate::resume_metrics::percentile;

/// Complete sample summary, assembled after the measured interval.
pub struct SampleSummary {
    pub sample: usize,
    pub elapsed_ns: u128,
    pub cpu_ticks: Option<u64>,
    pub cpu_time_ns: Option<u128>,
    pub dispatches: usize,
    pub initial_dispatches: usize,
    pub resumes: usize,
    pub ns_per_dispatch: u128,
    pub ns_per_resume: u128,
    pub allocation_calls: usize,
    pub allocation_bytes: usize,
    pub allocation_bytes_enabled: bool,
    pub reallocations: usize,
    pub initial_allocation_calls: usize,
    pub resume_allocation_calls: usize,
    pub total_resumes: usize,
    pub nonterminal_allocation_calls: usize,
    pub nonterminal_allocation_bytes: usize,
    pub nonterminal_reallocations: usize,
    pub terminal_allocation_calls: usize,
    pub routines: usize,
    pub terminal_allocation_bytes: usize,
    pub terminal_reallocations: usize,
    pub unclassified_allocations: usize,
    pub stack_allocations: u64,
    pub active_stacks: u64,
    pub reserved_virtual_bytes: u64,
    pub accessible_virtual_bytes: u64,
    pub retained_free_slots: u64,
    pub resume_latencies: Option<Vec<u128>>,
}

pub fn print_sample_summary(mut summary: SampleSummary) {
    println!(
        "stackful_yield_resume sample={} elapsed_ns={} cpu_ticks={:?} cpu_time_ns={:?} cpu_cores_utilized_percent={:.3} dispatches={} initial_dispatches={} resumes={} ns_per_dispatch={} ns_per_resume={} dispatches_per_second={:.3} resumes_per_second={:.3} allocator_calls_total={} allocator_bytes_total={} allocation_bytes_enabled={} reallocations_total={} initial_allocator_calls={} resume_allocator_calls={} allocator_calls_per_resume={:.6} nonterminal_resume_allocator_calls={} nonterminal_allocations_per_resume={:.6} nonterminal_allocated_bytes={} nonterminal_reallocations={} terminal_resume_allocator_calls={} terminal_allocations_per_terminal_resume={:.6} terminal_allocated_bytes={} terminal_reallocations={} unclassified_allocator_calls={} stack_allocations={} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={} retained_free_slots={}",
        summary.sample,
        summary.elapsed_ns,
        summary.cpu_ticks,
        summary.cpu_time_ns,
        summary
            .cpu_time_ns
            .map(|cpu| cpu as f64 * 100.0 / summary.elapsed_ns.max(1) as f64)
            .unwrap_or(0.0),
        summary.dispatches,
        summary.initial_dispatches,
        summary.resumes,
        summary.ns_per_dispatch,
        summary.ns_per_resume,
        summary.dispatches as f64 * 1_000_000_000.0 / summary.elapsed_ns.max(1) as f64,
        summary.resumes as f64 * 1_000_000_000.0 / summary.elapsed_ns.max(1) as f64,
        summary.allocation_calls,
        summary.allocation_bytes,
        summary.allocation_bytes_enabled,
        summary.reallocations,
        summary.initial_allocation_calls,
        summary.resume_allocation_calls,
        summary.resume_allocation_calls as f64 / summary.total_resumes as f64,
        summary.nonterminal_allocation_calls,
        summary.nonterminal_allocation_calls as f64
            / (summary.total_resumes - summary.routines) as f64,
        summary.nonterminal_allocation_bytes,
        summary.nonterminal_reallocations,
        summary.terminal_allocation_calls,
        summary.terminal_allocation_calls as f64 / summary.routines as f64,
        summary.terminal_allocation_bytes,
        summary.terminal_reallocations,
        summary.unclassified_allocations,
        summary.stack_allocations,
        summary.active_stacks,
        summary.reserved_virtual_bytes,
        summary.accessible_virtual_bytes,
        summary.retained_free_slots,
    );
    if let Some(latencies) = summary.resume_latencies.as_mut() {
        latencies.sort_unstable();
        println!(
            "stackful_yield_resume_resume_distribution sample={} count={} latency_unit=dispatch_ns percentile_method=nearest_rank p50={} p95={} p99={} max_latency_observed={}",
            summary.sample,
            latencies.len(),
            percentile(latencies, 50),
            percentile(latencies, 95),
            percentile(latencies, 99),
            latencies[latencies.len() - 1],
        );
    }
}

#[cfg(feature = "allocation-instrumentation")]
pub fn print_allocation_attribution(
    sample: usize,
    expected_calls: usize,
    expected_bytes: usize,
    expected_reallocations: usize,
) -> Result<(), String> {
    if let Some(attribution) = rust_gmp_runtime::metrics::allocation_instrumentation::snapshot() {
        let mut total_calls = 0usize;
        let mut total_bytes = 0usize;
        let mut total_reallocations = 0usize;
        for counters in attribution
            .scheduler_stages
            .iter()
            .chain(
                attribution
                    .workers
                    .iter()
                    .flat_map(|worker| worker.stages.iter()),
            )
            .chain(std::iter::once(&attribution.unclassified))
        {
            total_calls = total_calls.saturating_add(counters.calls);
            total_bytes = total_bytes.saturating_add(counters.bytes);
            total_reallocations = total_reallocations.saturating_add(counters.reallocations);
        }
        println!(
            "stackful_allocation_reconciliation sample={sample} allocator_calls={expected_calls} attributed_calls={total_calls} allocator_bytes={expected_bytes} attributed_bytes={total_bytes} allocator_reallocations={expected_reallocations} attributed_reallocations={total_reallocations} exact_match={}",
            total_calls == expected_calls
                && total_bytes == expected_bytes
                && total_reallocations == expected_reallocations,
        );
        if total_calls != expected_calls
            || total_bytes != expected_bytes
            || total_reallocations != expected_reallocations
        {
            return Err(format!(
                "sample {sample}: allocation attribution mismatch: allocator=({expected_calls},{expected_bytes},{expected_reallocations}) attributed=({total_calls},{total_bytes},{total_reallocations})"
            ));
        }
        for (stage, counters) in [
            ("scheduler_selection", attribution.scheduler_stages[0]),
            ("continuation_publication", attribution.scheduler_stages[1]),
        ] {
            println!(
                "stackful_allocation_thread sample={sample} thread=scheduler stage={stage} calls={} bytes={} reallocations={}",
                counters.calls, counters.bytes, counters.reallocations,
            );
        }
        for worker in attribution.workers {
            for (stage, counters) in [
                ("worker_dispatch", worker.stages[2]),
                ("routine_start", worker.stages[3]),
                ("routine_resume", worker.stages[4]),
                ("outcome_publication", worker.stages[5]),
                ("yield_event_construction", worker.stages[6]),
                ("yield_event_send", worker.stages[7]),
                ("completion_event_send", worker.stages[8]),
                ("yield_sender_release", worker.stages[9]),
                ("waiting_sender_release", worker.stages[10]),
                ("permit_release", worker.stages[11]),
                ("dispatch_task_drop", worker.stages[12]),
                ("completion_sender_release", worker.stages[13]),
                ("waiting_event_send", worker.stages[14]),
                ("yield_send_error_recovery", worker.stages[15]),
                ("outcome_failure_handling", worker.stages[16]),
                ("routine_field_release", worker.stages[17]),
                ("entry_field_release", worker.stages[18]),
            ] {
                println!(
                    "stackful_allocation_thread sample={sample} thread=worker-{} stage={stage} calls={} bytes={} reallocations={}",
                    worker.worker_index, counters.calls, counters.bytes, counters.reallocations,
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
    Ok(())
}

#[cfg(not(feature = "allocation-instrumentation"))]
pub fn print_allocation_attribution(
    _sample: usize,
    _expected_calls: usize,
    _expected_bytes: usize,
    _expected_reallocations: usize,
) -> Result<(), String> {
    Ok(())
}
