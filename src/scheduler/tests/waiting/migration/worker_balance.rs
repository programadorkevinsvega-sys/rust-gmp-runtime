use std::error::Error;
use std::thread::ThreadId;

use crate::runtime::MachineProcessorSnapshot;

pub(super) fn report_and_assert(
    workers: &[MachineProcessorSnapshot],
    initial_workers: &[MachineProcessorSnapshot],
) {
    let dispatches_by_worker = workers
        .iter()
        .zip(initial_workers)
        .map(|(after, before)| {
            after
                .completed_dispatches
                .saturating_sub(before.completed_dispatches)
        })
        .collect::<Vec<_>>();
    let execution_time_ns_by_worker = workers
        .iter()
        .zip(initial_workers)
        .map(|(after, before)| {
            after
                .execution_time_ns
                .saturating_sub(before.execution_time_ns)
        })
        .collect::<Vec<_>>();
    let total_dispatches = dispatches_by_worker.iter().sum::<u64>();
    let mean = total_dispatches as f64 / workers.len() as f64;
    let stddev = (dispatches_by_worker
        .iter()
        .map(|count| (*count as f64 - mean).powi(2))
        .sum::<f64>()
        / workers.len() as f64)
        .sqrt();
    let cv = stddev / mean.max(1.0);
    let minimum = dispatches_by_worker.iter().copied().min().unwrap_or(0);
    let maximum = dispatches_by_worker.iter().copied().max().unwrap_or(0);
    let steal_attempts = workers
        .iter()
        .zip(initial_workers)
        .map(|(after, before)| {
            after.steal_attempts.saturating_sub(before.steal_attempts)
        })
        .collect::<Vec<_>>();
    let steal_successes = workers
        .iter()
        .zip(initial_workers)
        .map(|(after, before)| {
            after.steal_successes.saturating_sub(before.steal_successes)
        })
        .collect::<Vec<_>>();
    let stolen_items = workers
        .iter()
        .zip(initial_workers)
        .map(|(after, before)| {
            after
                .stolen_work_items
                .saturating_sub(before.stolen_work_items)
        })
        .collect::<Vec<_>>();
    println!(
        "stackful_migration_balance dispatches_by_worker={dispatches_by_worker:?} execution_time_ns_by_worker={execution_time_ns_by_worker:?} dispatch_stddev={stddev:.3} dispatch_cv={cv:.4} min_dispatches={minimum} max_dispatches={maximum} steal_attempts_by_worker={steal_attempts:?} steal_successes_by_worker={steal_successes:?} stolen_work_items_by_worker={stolen_items:?}"
    );
    assert!(
        minimum > 0 && maximum <= minimum.saturating_mul(2),
        "sustained four-worker continuation load is unbalanced: dispatches_by_worker={dispatches_by_worker:?}, stddev={stddev:.3}, CV={cv:.4}, min={minimum}, max={maximum}"
    );
}

pub(super) fn assert_migration_matrix(
    workers: &[MachineProcessorSnapshot],
    workers_by_routine: &[Vec<ThreadId>],
) -> Result<(), Box<dyn Error>> {
    let mut expected = vec![vec![0_u64; workers.len()]; workers.len()];
    for sequence in workers_by_routine {
        for pair in sequence.windows(2).filter(|pair| pair[0] != pair[1]) {
            let origin = workers
                .iter()
                .position(|worker| worker.thread_id == Some(pair[0]))
                .ok_or("origin worker thread was absent from worker snapshots")?;
            let destination = workers
                .iter()
                .position(|worker| worker.thread_id == Some(pair[1]))
                .ok_or("destination worker thread was absent from worker snapshots")?;
            expected[destination][origin] += 1;
        }
    }
    let recorded = workers
        .iter()
        .map(|worker| worker.migrations_from_workers.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        recorded, expected,
        "origin-to-destination counters must match observed continuation transitions"
    );
    Ok(())
}
