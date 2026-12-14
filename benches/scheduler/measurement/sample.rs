use std::error::Error;
use std::time::Instant;

use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::StackBackend;

use super::super::workload::{admit, prepare_work, verify_execution_count};
use super::support::{Sample, lock_metrics_delta, percentile, process_usage};
use super::watchdog::run_dispatch_with_watchdog;

pub(super) fn measure_batch(
    scheduler: &Scheduler,
    stacks: &StackBackend,
    task_count: usize,
) -> Result<Sample, Box<dyn Error>> {
    let before = scheduler.metrics_snapshot()?;
    let usage_before = process_usage()?;
    // Include creation/preparation, admission, dispatch and joining in the same timed boundary as Go.
    let started = Instant::now();
    let prepare_started = Instant::now();
    let prepared = prepare_work(scheduler, stacks, task_count)?;
    let prepare = prepare_started.elapsed();
    let submit_started = Instant::now();
    for (item, admission) in prepared.items {
        admit(scheduler, item, admission)?;
    }
    let submit = submit_started.elapsed();
    let dispatch_started = Instant::now();
    let observed_dispatches = run_dispatch_with_watchdog(scheduler, task_count, "sample")?;
    for completion in prepared.completions {
        completion.join()?;
    }
    // The worker pool is autonomous: work may be selected before or during
    // the bounded observation window. Completion handles, followed by the
    // cumulative metrics delta below, are the authoritative sample boundary.
    let dispatch = dispatch_started.elapsed();
    eprintln!(
        "scheduler sample completion_barrier tasks={task_count} observation_count={observed_dispatches}"
    );
    let end_to_end = started.elapsed();
    verify_execution_count(&prepared.executions, task_count)?;

    let mut task_latencies = prepared
        .task_latencies_ns
        .lock()
        .map_err(|error| format!("task latency recorder poisoned: {error}"))?
        .clone();
    if task_latencies.len() != task_count {
        return Err(format!(
            "recorded {} task latencies, expected {task_count}",
            task_latencies.len()
        )
        .into());
    }
    task_latencies.sort_unstable();
    let task_p50_ns = percentile(&task_latencies, 50);
    let task_p95_ns = percentile(&task_latencies, 95);
    let task_p99_ns = percentile(&task_latencies, 99);
    let task_max_ns = *task_latencies.last().ok_or("no task latency samples")?;

    let usage_after = process_usage()?;
    let after = scheduler.metrics_snapshot()?;
    let local = after.selected.local - before.selected.local;
    let injection = after.selected.injection - before.selected.injection;
    let global = after.selected.global - before.selected.global;
    let stealing = after.selected.stealing - before.selected.stealing;
    let local_lock_metrics = after
        .local_queue_locks
        .iter()
        .zip(before.local_queue_locks.iter())
        .map(|(after, before)| lock_metrics_delta(*after, *before))
        .collect::<Vec<_>>();
    let injection_lock_metrics =
        lock_metrics_delta(after.injection_queue_locks, before.injection_queue_locks);
    let global_lock_metrics =
        lock_metrics_delta(after.global_queue_locks, before.global_queue_locks);
    let by_worker = after
        .dispatches_by_machine
        .iter()
        .zip(before.dispatches_by_machine.iter())
        .map(|(after, before)| after - before)
        .collect::<Vec<_>>();
    let selected_total = local + injection + global;
    let worker_total = by_worker.iter().sum::<u64>();
    let attempted = after.dispatches.attempted - before.dispatches.attempted;
    let completed = after.dispatches.completed - before.dispatches.completed;
    let failed = after.dispatches.failed - before.dispatches.failed;

    if selected_total != task_count as u64
        || worker_total != task_count as u64
        || attempted != task_count as u64
        || completed != task_count as u64
        || failed != 0
    {
        return Err(format!(
            "scheduler accounting mismatch: selected={selected_total}, workers={worker_total}, attempted={attempted}, completed={completed}, failed={failed}, expected={task_count}"
        ).into());
    }

    Ok(Sample {
        prepare,
        submit,
        dispatch,
        end_to_end,
        cpu_ticks: usage_after.cpu_ticks.saturating_sub(usage_before.cpu_ticks),
        peak_rss_kib: usage_after.peak_rss_kib,
        task_p50_ns,
        task_p95_ns,
        task_p99_ns,
        task_max_ns,
        local,
        injection,
        global,
        stealing,
        by_worker,
        local_lock_metrics,
        injection_lock_metrics,
        global_lock_metrics,
    })
}
