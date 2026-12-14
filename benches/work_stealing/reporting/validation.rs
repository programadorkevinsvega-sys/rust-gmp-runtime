use std::error::Error;

use rust_gmp_runtime::metrics::SchedulerMetricsSnapshot;
use rust_gmp_runtime::runtime::MachineProcessorSnapshot;

use crate::TASK_COUNT;

pub(super) struct SampleCounts<'a> {
    pub(super) dispatched: usize,
    pub(super) observed: usize,
    pub(super) worker_total: u64,
    pub(super) migrated_dispatches: u64,
    pub(super) migration_matrix_total: u64,
    pub(super) stolen_work_items: u64,
    pub(super) workers_served: usize,
    pub(super) dispatches_by_worker: &'a [u64],
    pub(super) steals: u64,
    pub(super) steal_attempted: u64,
    pub(super) steal_successful: u64,
    pub(super) steal_failed: u64,
}

pub(super) fn validate_sample(
    name: &str,
    sample: usize,
    counts: SampleCounts<'_>,
    before: &SchedulerMetricsSnapshot,
    after: &SchedulerMetricsSnapshot,
) -> Result<(), Box<dyn Error>> {
    let completed = after
        .dispatches
        .completed
        .saturating_sub(before.dispatches.completed);
    let attempted = after
        .dispatches
        .attempted
        .saturating_sub(before.dispatches.attempted);
    let failed = after
        .dispatches
        .failed
        .saturating_sub(before.dispatches.failed);
    let migration_required = name != "balanced";
    if counts.worker_total != TASK_COUNT as u64
        || (migration_required && counts.migrated_dispatches == 0)
        || counts.migration_matrix_total != counts.migrated_dispatches
    {
        return Err(format!(
            "{name} sample {sample}: dispatches_by_worker={:?}, migrated_dispatches={}, workers_served={}, migration_matrix_total={}, expected complete origin-to-destination accounting and all tasks dispatched; per-worker progress is validated across all repetitions of each saturation scenario",
            counts.dispatches_by_worker, counts.migrated_dispatches, counts.workers_served, counts.migration_matrix_total
        )
        .into());
    }
    if name == "burst_100_0" {
        let minimum = counts
            .dispatches_by_worker
            .iter()
            .copied()
            .min()
            .unwrap_or(0);
        let maximum = counts
            .dispatches_by_worker
            .iter()
            .copied()
            .max()
            .unwrap_or(0);
        if minimum == 0 || maximum > minimum.saturating_mul(2) {
            return Err(format!(
                "{name} sample {sample}: worker distribution is not balanced despite participation; dispatches_by_worker={:?}, min={minimum}, max={maximum}",
                counts.dispatches_by_worker
            )
            .into());
        }
    }
    if counts.dispatched != TASK_COUNT
        || completed != TASK_COUNT as u64
        || attempted != TASK_COUNT as u64
        || failed != 0
        || counts.observed != TASK_COUNT
        || counts.steal_attempted != counts.steal_successful + counts.steal_failed
        || counts.stolen_work_items < counts.steal_successful
        || counts.steals != counts.steal_successful
    {
        return Err(format!(
            "{name} sample {sample}: dispatched={}, attempted={attempted}, completed={completed}, failed={failed}, executed={}, steal_attempted={}, steal_successful={}, steal_failed={}, stolen_work_items={}",
            counts.dispatched,
            counts.observed,
            counts.steal_attempted,
            counts.steal_successful,
            counts.steal_failed,
            counts.stolen_work_items
        )
        .into());
    }
    Ok(())
}

pub(super) fn worker_dispatches(
    before: &[MachineProcessorSnapshot],
    after: &[MachineProcessorSnapshot],
) -> Vec<u64> {
    after
        .iter()
        .zip(before)
        .map(|(after, before)| {
            after
                .completed_dispatches
                .saturating_sub(before.completed_dispatches)
        })
        .collect()
}

pub(super) fn sum_worker_metric(
    before: &[MachineProcessorSnapshot],
    after: &[MachineProcessorSnapshot],
    metric: impl Fn(&MachineProcessorSnapshot) -> u64,
) -> u64 {
    after
        .iter()
        .zip(before)
        .map(|(after, before)| metric(after).saturating_sub(metric(before)))
        .sum()
}

pub(super) fn worker_execution_time_ns(
    before: &[MachineProcessorSnapshot],
    after: &[MachineProcessorSnapshot],
) -> Vec<u64> {
    after
        .iter()
        .zip(before)
        .map(|(after, before)| {
            after
                .execution_time_ns
                .saturating_sub(before.execution_time_ns)
        })
        .collect()
}

pub(super) fn worker_migration_matrix(
    before: &[MachineProcessorSnapshot],
    after: &[MachineProcessorSnapshot],
) -> Vec<Vec<u64>> {
    after
        .iter()
        .zip(before)
        .map(|(after, before)| {
            after
                .migrations_from_workers
                .iter()
                .zip(&before.migrations_from_workers)
                .map(|(after, before)| after.saturating_sub(*before))
                .collect()
        })
        .collect()
}

pub(super) fn steal_counts(
    before: &SchedulerMetricsSnapshot,
    after: &SchedulerMetricsSnapshot,
) -> (u64, u64, u64, u64) {
    (
        after
            .selected
            .stealing
            .saturating_sub(before.selected.stealing),
        after
            .steals
            .attempted
            .saturating_sub(before.steals.attempted),
        after
            .steals
            .successful
            .saturating_sub(before.steals.successful),
        after.steals.failed.saturating_sub(before.steals.failed),
    )
}
