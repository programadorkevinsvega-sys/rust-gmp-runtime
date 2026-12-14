use std::error::Error;
use std::time::Duration;

pub(crate) struct WorkStealingSample {
    pub(super) elapsed: Duration,
    pub(super) steals: u64,
    pub(super) steal_attempts: u64,
    pub(super) steal_failures: u64,
    pub(super) dispatches_by_worker: Vec<u64>,
}

pub(crate) fn report_summary(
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
    let dispatch_total = dispatches_by_worker_total.iter().sum::<u64>();
    let dispatch_mean = dispatch_total as f64 / worker_count as f64;
    let dispatch_variance = dispatches_by_worker_total
        .iter()
        .map(|count| (*count as f64 - dispatch_mean).powi(2))
        .sum::<f64>()
        / worker_count as f64;
    let dispatch_stddev = dispatch_variance.sqrt();
    let dispatch_cv = dispatch_stddev / dispatch_mean.max(1.0);
    let minimum_worker_dispatches = dispatches_by_worker_total
        .iter()
        .copied()
        .min()
        .unwrap_or(0);
    let maximum_worker_dispatches = dispatches_by_worker_total
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    println!(
        "work_stealing summary scenario={name} samples={} median_ns={} p95_ns={} p99_ns={} max_observed_ns={} total_steals={total_steals} total_steal_attempts={total_attempts} total_steal_failures={total_failures} dispatch_stddev={dispatch_stddev:.3} dispatch_cv={dispatch_cv:.4} min_worker_dispatches={minimum_worker_dispatches} max_worker_dispatches={maximum_worker_dispatches} dispatches_by_worker_across_repeats={dispatches_by_worker_total:?}",
        elapsed.len(),
        elapsed[elapsed.len() / 2].as_nanos(),
        elapsed[p95].as_nanos(),
        elapsed[p99].as_nanos(),
        elapsed[elapsed.len() - 1].as_nanos()
    );
    Ok(())
}
