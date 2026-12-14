use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::thread::ThreadId;

use super::{YIELDS, WORKERS};

use super::migration_allocator;

pub(super) struct ResumeSample {
    pub(super) worker: ThreadId,
    pub(super) latency_ns: u128,
    pub(super) allocation_calls: usize,
    pub(super) allocation_bytes: usize,
    pub(super) reallocations: usize,
}

pub(super) fn report(ids: &[std::thread::ThreadId], samples: &[ResumeSample], elapsed: Duration) {
        let mut distribution = HashMap::new();
        for id in ids.iter() {
            *distribution.entry(*id).or_insert(0usize) += 1;
        }
        let transitions = ids.windows(2).filter(|pair| pair[0] != pair[1]).count();
        let same_worker = YIELDS.saturating_sub(transitions);
    
        let is_migration = |index: usize, sample: &ResumeSample| {
            ids.get(index + 1)
                .is_some_and(|previous_resume_worker| previous_resume_worker != &sample.worker)
        };
        let migration_allocations: usize = samples
            .iter()
            .enumerate()
            .filter_map(|(index, sample)| {
                is_migration(index, sample).then_some(sample.allocation_calls)
            })
            .sum();
        let migration_bytes: usize = samples
            .iter()
            .enumerate()
            .filter_map(|(index, sample)| {
                is_migration(index, sample).then_some(sample.allocation_bytes)
            })
            .sum();
        let migration_reallocs: usize = samples
            .iter()
            .enumerate()
            .filter_map(|(index, sample)| is_migration(index, sample).then_some(sample.reallocations))
            .sum();
        let mut migration_latency: Vec<u128> = samples
            .iter()
            .enumerate()
            .filter_map(|(index, sample)| is_migration(index, sample).then_some(sample.latency_ns))
            .collect();
        let mut resume_latency: Vec<u128> = samples.iter().map(|sample| sample.latency_ns).collect();
        resume_latency.sort_unstable();
        migration_latency.sort_unstable();
    
        let percentile = |values: &[u128], p: usize| -> u128 {
            if values.is_empty() {
                0
            } else {
                values[(values.len() * p).div_ceil(100).saturating_sub(1)]
            }
        };
        let total_calls = migration_allocator::ALLOCATION_CALLS.load(Ordering::Relaxed);
        let total_bytes = migration_allocator::ALLOCATION_BYTES.load(Ordering::Relaxed);
        let total_reallocs = migration_allocator::REALLOCATION_CALLS.load(Ordering::Relaxed);
    
        println!(
            "stackful_migration backend=GoInspired workers_available={WORKERS} workers_used={} routines=1 dispatches={} migration_opportunities={} worker_changes_successful={} resumes_same_worker={} migration_failures=not_exposed_by_scheduler migrations_per_routine={} elapsed_ns={} ns_per_dispatch={} migration_latency_p50_ns={} migration_latency_p95_ns={} migration_latency_p99_ns={} migration_latency_max_ns={} dispatch_latency_p50_ns={} dispatch_latency_p95_ns={} dispatch_latency_p99_ns={} dispatch_latency_max_ns={} allocations_total={} bytes_total={} reallocations_total={} allocations_on_migration_dispatches={} bytes_on_migration_dispatches={} reallocations_on_migration_dispatches={} stack_local_survived=true worker_distribution={:?}",
            distribution.len(),
            YIELDS + 1,
            YIELDS,
            transitions,
            same_worker,
            transitions,
            elapsed.as_nanos(),
            elapsed.as_nanos() / (YIELDS + 1) as u128,
            percentile(&migration_latency, 50),
            percentile(&migration_latency, 95),
            percentile(&migration_latency, 99),
            migration_latency.last().copied().unwrap_or(0),
            percentile(&resume_latency, 50),
            percentile(&resume_latency, 95),
            percentile(&resume_latency, 99),
            resume_latency.last().copied().unwrap_or(0),
            total_calls,
            total_bytes,
            total_reallocs,
            migration_allocations,
            migration_bytes,
            migration_reallocs,
            distribution
        );
}
