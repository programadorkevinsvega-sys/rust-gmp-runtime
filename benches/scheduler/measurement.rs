use std::error::Error;
use std::time::Instant;

use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

use super::workload::{admit, prepare_work, verify_execution_count};
#[path = "measurement/support.rs"]
mod support;
use support::{Sample, lock_metrics_delta, percentile, process_usage, report_summary};
const SAMPLE_COUNT: usize = 10;
const SCALE_SAMPLE_COUNT: usize = 3;
const WARMUP_TASKS: usize = 16;
const SCALE_FLAG: &str = "RUST_GMP_RUN_SCHEDULER_SCALE";

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let loads = load_points();
    let sample_count = if std::env::var_os(SCALE_FLAG).is_some() {
        SCALE_SAMPLE_COUNT
    } else {
        SAMPLE_COUNT
    };

    for &(task_count, load_name) in &loads {
        for worker_count in worker_counts(task_count)? {
            let scheduler = Scheduler::new(worker_count, task_count, task_count, task_count)?;
            run_batch(&scheduler, &stacks, WARMUP_TASKS)?;
            let mut samples = Vec::with_capacity(sample_count);

            for sample_index in 0..sample_count {
                let sample = measure_batch(&scheduler, &stacks, task_count)?;
                println!(
                    "scheduler sample workers={worker_count} load={load_name} tasks={task_count} index={sample_index} prepare_ns={} submit_ns={} dispatch_ns={} end_to_end_ns={} ns_per_task={} tasks_per_second={:.2} process_cpu_ticks={} process_peak_rss_kib={} task_latency_ns_p50={} task_latency_ns_p95={} task_latency_ns_p99={} task_latency_ns_max={} sources=local:{},injection:{},global:{},steal:{} workers={:?} local_queue_locks={:?} injection_queue_locks={:?} global_queue_locks={:?}",
                    sample.prepare.as_nanos(),
                    sample.submit.as_nanos(),
                    sample.dispatch.as_nanos(),
                    sample.end_to_end.as_nanos(),
                    sample.end_to_end.as_nanos() / task_count as u128,
                    task_count as f64 / sample.end_to_end.as_secs_f64(),
                    sample.cpu_ticks,
                    sample.peak_rss_kib,
                    sample.task_p50_ns,
                    sample.task_p95_ns,
                    sample.task_p99_ns,
                    sample.task_max_ns,
                    sample.local,
                    sample.injection,
                    sample.global,
                    sample.stealing,
                    sample.by_worker,
                    sample.local_lock_metrics,
                    sample.injection_lock_metrics,
                    sample.global_lock_metrics
                );
                samples.push(sample);
            }

            report_summary(worker_count, load_name, task_count, &samples);
            scheduler.shutdown()?;
        }
    }
    Ok(())
}

fn run_batch(
    scheduler: &Scheduler,
    stacks: &StackBackend,
    task_count: usize,
) -> Result<(), Box<dyn Error>> {
    let prepared = prepare_work(scheduler, stacks, task_count)?;
    for (item, admission) in prepared.items {
        admit(scheduler, item, admission)?;
    }
    let dispatched = scheduler.run_until_idle(task_count)?;
    if dispatched != task_count {
        return Err(format!("warm-up dispatched {dispatched}/{task_count} tasks").into());
    }
    for completion in prepared.completions {
        completion.join()?;
    }
    verify_execution_count(&prepared.executions, task_count)
}

fn measure_batch(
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
    let dispatched = scheduler.run_until_idle(task_count)?;
    let dispatch = dispatch_started.elapsed();
    if dispatched != task_count {
        return Err(format!("scheduler dispatched {dispatched}/{task_count} tasks").into());
    }
    for completion in prepared.completions {
        completion.join()?;
    }
    let end_to_end = started.elapsed();
    verify_execution_count(&prepared.executions, task_count)?;

    let mut task_latencies = prepared
        .task_latencies_ns
        .lock()
        .map_err(|_error| "task latency recorder poisoned")?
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
    let selected_total = local + injection + global + stealing;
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


fn worker_counts(task_count: usize) -> Result<Vec<usize>, Box<dyn Error>> {
    let available = std::thread::available_parallelism()?.get().min(task_count);
    let mut counts = Vec::new();
    let mut count = 1usize;
    while count < available {
        counts.push(count);
        count = count.checked_mul(2).ok_or("worker count overflow")?;
    }
    if counts.last().copied() != Some(available) {
        counts.push(available);
    }
    Ok(counts)
}

fn load_points() -> Vec<(usize, &'static str)> {
    if std::env::var_os(SCALE_FLAG).is_some() {
        vec![
            (1_000, "1k"),
            (10_000, "10k"),
            (100_000, "100k"),
            (500_000, "500k"),
            (1_000_000, "1m"),
        ]
    } else {
        vec![(32, "low"), (128, "medium"), (512, "high")]
    }
}
