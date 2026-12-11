use std::error::Error;
use std::time::Duration;

use rust_gmp_runtime::metrics::SchedulerMetricsSnapshot;
use rust_gmp_runtime::runtime::MachineProcessorSnapshot;

#[path = "reporting/validation.rs"]
mod validation;

use super::TASK_COUNT;
use super::metrics;

pub(super) struct WorkStealingSample {
    elapsed: Duration,
    steals: u64,
    steal_attempts: u64,
    steal_failures: u64,
    dispatches_by_worker: Vec<u64>,
}

pub(super) struct SampleMeasurement<'a> {
    pub(super) name: &'a str,
    pub(super) sample: usize,
    pub(super) duration: Duration,
    pub(super) dispatched: usize,
    pub(super) observed: usize,
    pub(super) after: &'a SchedulerMetricsSnapshot,
    pub(super) before: &'a SchedulerMetricsSnapshot,
    pub(super) after_workers: &'a [MachineProcessorSnapshot],
    pub(super) before_workers: &'a [MachineProcessorSnapshot],
}

pub(super) fn report_sample(
    measurement: SampleMeasurement<'_>,
) -> Result<WorkStealingSample, Box<dyn Error>> {
    let SampleMeasurement {
        name,
        sample,
        duration,
        dispatched,
        observed,
        after,
        before,
        after_workers,
        before_workers,
    } = measurement;
    let dispatches_by_worker = validation::worker_dispatches(before_workers, after_workers);
    let worker_total = dispatches_by_worker.iter().sum::<u64>();
    let migrated_dispatches =
        validation::sum_worker_metric(before_workers, after_workers, |worker| {
            worker.migrated_dispatches
        });
    let workers_served = dispatches_by_worker
        .iter()
        .filter(|count| **count > 0)
        .count();
    let minimum_worker_dispatches = dispatches_by_worker
        .iter()
        .copied()
        .min()
        .ok_or("work-stealing benchmark has no workers")?;
    let maximum_worker_dispatches = dispatches_by_worker
        .iter()
        .copied()
        .max()
        .ok_or("work-stealing benchmark has no workers")?;
    let mean_worker_dispatches = worker_total as f64 / dispatches_by_worker.len() as f64;
    let dispatch_variance = dispatches_by_worker
        .iter()
        .map(|count| (*count as f64 - mean_worker_dispatches).powi(2))
        .sum::<f64>()
        / dispatches_by_worker.len() as f64;
    let dispatch_stddev = dispatch_variance.sqrt();
    let dispatch_coefficient_of_variation = dispatch_stddev / mean_worker_dispatches.max(1.0);
    let (steals, attempted, successful, failed) = validation::steal_counts(before, after);
    let execution_time_ns_by_worker =
        validation::worker_execution_time_ns(before_workers, after_workers);
    let migrations_by_destination_and_origin =
        validation::worker_migration_matrix(before_workers, after_workers);
    let migration_matrix_total = migrations_by_destination_and_origin
        .iter()
        .flatten()
        .sum::<u64>();
    let runqueue_depth_by_worker = after_workers
        .iter()
        .map(|worker| worker.runqueue_depth)
        .collect::<Vec<_>>();
    let runqueue_high_watermark_by_worker = after_workers
        .iter()
        .map(|worker| worker.runqueue_high_watermark)
        .collect::<Vec<_>>();

    validation::validate_sample(
        name,
        sample,
        validation::SampleCounts {
            dispatched,
            observed,
            worker_total,
            migrated_dispatches,
            migration_matrix_total,
            stolen_work_items: validation::sum_worker_metric(
                before_workers,
                after_workers,
                |worker| worker.stolen_work_items,
            ),
            workers_served,
            dispatches_by_worker: &dispatches_by_worker,
            steals,
            steal_attempted: attempted,
            steal_successful: successful,
            steal_failed: failed,
        },
        before,
        after,
    )?;

    let worker_local_pops =
        validation::sum_worker_metric(before_workers, after_workers, |worker| {
            worker.local_queue_pops
        });
    let worker_injector_batches =
        validation::sum_worker_metric(before_workers, after_workers, |worker| {
            worker.injector_batches
        });
    let worker_steal_attempts =
        validation::sum_worker_metric(before_workers, after_workers, |worker| {
            worker.steal_attempts
        });
    let worker_steal_successes =
        validation::sum_worker_metric(before_workers, after_workers, |worker| {
            worker.steal_successes
        });
    let stolen_work_items =
        validation::sum_worker_metric(before_workers, after_workers, |worker| {
            worker.stolen_work_items
        });
    println!(
        "work_stealing scenario={name} sample={sample} elapsed_ns={} ns_per_task={} worker_steals={steals} worker_steal_attempted={attempted} worker_steal_successful={successful} worker_steal_failed={failed} worker_local_pops={worker_local_pops} worker_injector_batches={worker_injector_batches} worker_steal_attempts={worker_steal_attempts} worker_steal_successes={worker_steal_successes} stolen_work_items={stolen_work_items} workers_served={workers_served} min_worker_dispatches={minimum_worker_dispatches} max_worker_dispatches={maximum_worker_dispatches} dispatch_stddev={dispatch_stddev:.3} dispatch_cv={dispatch_coefficient_of_variation:.4} tasks_per_second={:.2} completed={} executed={} dispatches_by_worker={dispatches_by_worker:?} execution_time_ns_by_worker={execution_time_ns_by_worker:?} migration_matrix_destination_by_origin={migrations_by_destination_and_origin:?} runqueue_depth_by_worker={runqueue_depth_by_worker:?} runqueue_high_watermark_by_worker={runqueue_high_watermark_by_worker:?} migrated_dispatches={migrated_dispatches}",
        duration.as_nanos(),
        duration.as_nanos() / TASK_COUNT as u128,
        TASK_COUNT as f64 / duration.as_secs_f64(),
        after
            .dispatches
            .completed
            .saturating_sub(before.dispatches.completed),
        observed
    );
    metrics::print_queue_metrics(name, sample, after, before);
    Ok(WorkStealingSample {
        elapsed: duration,
        steals,
        steal_attempts: attempted,
        steal_failures: failed,
        dispatches_by_worker,
    })
}

pub(super) fn report_summary(
    name: &str,
    samples: &[WorkStealingSample],
) -> Result<(), Box<dyn Error>> {
    let mut elapsed = samples
        .iter()
        .map(|sample| sample.elapsed)
        .collect::<Vec<_>>();
    elapsed.sort_unstable();
    let p95 = (elapsed.len() * 95).div_ceil(100).saturating_sub(1);
    let p99 = (elapsed.len() * 99).div_ceil(100).saturating_sub(1);
    let total_steals = samples.iter().map(|sample| sample.steals).sum::<u64>();
    let total_attempts = samples
        .iter()
        .map(|sample| sample.steal_attempts)
        .sum::<u64>();
    let total_failures = samples
        .iter()
        .map(|sample| sample.steal_failures)
        .sum::<u64>();
    let worker_count = samples
        .first()
        .map(|sample| sample.dispatches_by_worker.len())
        .ok_or("work-stealing scenario produced no samples")?;
    let mut dispatches_by_worker_total = vec![0_u64; worker_count];
    for sample in samples {
        for (total, dispatches) in dispatches_by_worker_total
            .iter_mut()
            .zip(&sample.dispatches_by_worker)
        {
            *total = total.saturating_add(*dispatches);
        }
    }
    if dispatches_by_worker_total.iter().any(|count| *count == 0) {
        return Err(format!(
            "{name}: at least one worker made no progress across {} repetitions; aggregate dispatches_by_worker={dispatches_by_worker_total:?}",
            samples.len()
        )
        .into());
    }
    println!(
        "work_stealing summary scenario={name} samples={} median_ns={} p95_ns={} p99_ns={} max_observed_ns={} total_steals={total_steals} total_steal_attempts={total_attempts} total_steal_failures={total_failures} dispatches_by_worker_across_repeats={dispatches_by_worker_total:?}",
        elapsed.len(),
        elapsed[elapsed.len() / 2].as_nanos(),
        elapsed[p95].as_nanos(),
        elapsed[p99].as_nanos(),
        elapsed[elapsed.len() - 1].as_nanos()
    );
    Ok(())
}
