use std::error::Error;
use std::fs;
use std::time::{Duration, Instant};

use rust_gmp_runtime::queue::QueueLockMetrics;
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::StackManager;

use super::workload::{admit, prepare_work, verify_execution_count};

const SAMPLE_COUNT: usize = 10;
const WARMUP_TASKS: usize = 16;
const WORKER_COUNTS: [usize; 3] = [1, 2, 4];
const LOADS: [(usize, &str); 3] = [(32, "low"), (128, "medium"), (512, "high")];

#[derive(Clone, Copy)]
struct ProcessUsage {
    cpu_ticks: u64,
    peak_rss_kib: u64,
}

struct Sample {
    submit: Duration,
    dispatch: Duration,
    end_to_end: Duration,
    cpu_ticks: u64,
    peak_rss_kib: u64,
    task_p50_ns: u128,
    task_p95_ns: u128,
    task_p99_ns: u128,
    task_max_ns: u128,
    local: u64,
    injection: u64,
    global: u64,
    stealing: u64,
    by_worker: Vec<u64>,
    local_lock_metrics: Vec<QueueLockMetrics>,
    injection_lock_metrics: QueueLockMetrics,
    global_lock_metrics: QueueLockMetrics,
}

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(rust_gmp_runtime::stack::StackConfig::new(32 * 1024)?)?;
    for worker_count in WORKER_COUNTS {
        for (task_count, load_name) in LOADS {
            let scheduler = Scheduler::new(worker_count, task_count, task_count, task_count)?;
            run_batch(&scheduler, &stacks, WARMUP_TASKS)?;
            let mut samples = Vec::with_capacity(SAMPLE_COUNT);

            for sample_index in 0..SAMPLE_COUNT {
                let sample = measure_batch(&scheduler, &stacks, task_count)?;
                println!(
                    "scheduler sample workers={worker_count} load={load_name} tasks={task_count} index={sample_index} submit_ns={} dispatch_ns={} end_to_end_ns={} ns_per_task={} tasks_per_second={:.2} process_cpu_ticks={} process_peak_rss_kib={} task_latency_ns_p50={} task_latency_ns_p95={} task_latency_ns_p99={} task_latency_ns_max={} sources=local:{},injection:{},global:{},steal:{} workers={:?} local_queue_locks={:?} injection_queue_locks={:?} global_queue_locks={:?}",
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

fn process_usage() -> Result<ProcessUsage, Box<dyn Error>> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let fields = stat.rsplit_once(')').ok_or("invalid /proc/self/stat")?.1;
    let fields = fields.split_whitespace().collect::<Vec<_>>();
    // After the parenthesized command name, utime/stime are fields 14/15.
    let user_ticks = fields.get(11).ok_or("missing utime")?.parse::<u64>()?;
    let system_ticks = fields.get(12).ok_or("missing stime")?.parse::<u64>()?;
    let status = fs::read_to_string("/proc/self/status")?;
    let peak_rss_kib = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|value| value.split_whitespace().next())
        .ok_or("VmHWM unavailable in /proc/self/status")?
        .parse::<u64>()?;
    Ok(ProcessUsage {
        cpu_ticks: user_ticks.saturating_add(system_ticks),
        peak_rss_kib,
    })
}

fn percentile(sorted: &[u128], percentile: usize) -> u128 {
    let index = ((sorted.len().saturating_sub(1)) * percentile).div_ceil(100);
    sorted[index.min(sorted.len().saturating_sub(1))]
}

fn run_batch(
    scheduler: &Scheduler,
    stacks: &StackManager,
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
    stacks: &StackManager,
    task_count: usize,
) -> Result<Sample, Box<dyn Error>> {
    let prepared = prepare_work(scheduler, stacks, task_count)?;
    let before = scheduler.metrics_snapshot()?;
    let usage_before = process_usage()?;
    let started = Instant::now();
    let submit_started = Instant::now();
    for (item, admission) in prepared.items {
        admit(scheduler, item, admission)?;
    }
    let submit = submit_started.elapsed();
    let dispatch_started = Instant::now();
    let dispatched = scheduler.run_until_idle(task_count)?;
    let dispatch = dispatch_started.elapsed();
    let end_to_end = started.elapsed();

    if dispatched != task_count {
        return Err(format!("scheduler dispatched {dispatched}/{task_count} tasks").into());
    }
    for completion in prepared.completions {
        completion.join()?;
    }
    verify_execution_count(&prepared.executions, task_count)?;

    let mut task_latencies = prepared
        .task_latencies_ns
        .lock()
        .map_err(|_| "task latency recorder poisoned")?
        .clone();
    if task_latencies.len() != task_count {
        return Err(format!("recorded {} task latencies, expected {task_count}", task_latencies.len()).into());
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
    let local_lock_metrics = after.local_queue_locks.iter().zip(before.local_queue_locks.iter()).map(|(after, before)| lock_metrics_delta(*after, *before)).collect::<Vec<_>>();
    let injection_lock_metrics = lock_metrics_delta(after.injection_queue_locks, before.injection_queue_locks);
    let global_lock_metrics = lock_metrics_delta(after.global_queue_locks, before.global_queue_locks);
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

fn report_summary(workers: usize, load: &str, tasks: usize, samples: &[Sample]) {
    let mut submit = samples.iter().map(|sample| sample.submit).collect::<Vec<_>>();
    let mut dispatch = samples.iter().map(|sample| sample.dispatch).collect::<Vec<_>>();
    let mut total = samples.iter().map(|sample| sample.end_to_end).collect::<Vec<_>>();
    let mut cpu = samples.iter().map(|sample| sample.cpu_ticks).collect::<Vec<_>>();
    submit.sort_unstable();
    dispatch.sort_unstable();
    total.sort_unstable();
    cpu.sort_unstable();
    let median = total[total.len() / 2];
    println!(
        "scheduler summary workers={workers} load={load} tasks={tasks} samples={} median_submit_ns={} median_dispatch_ns={} median_end_to_end_ns={} median_ns_per_task={} median_tasks_per_second={:.2} median_process_cpu_ticks={} max_process_peak_rss_kib={} max_observed_end_to_end_ns={} spread_ns={}",
        samples.len(),
        submit[submit.len() / 2].as_nanos(),
        dispatch[dispatch.len() / 2].as_nanos(),
        median.as_nanos(),
        median.as_nanos() / tasks as u128,
        tasks as f64 / median.as_secs_f64(),
        cpu[cpu.len() / 2],
        samples.iter().map(|sample| sample.peak_rss_kib).max().unwrap_or_default(),
        total[total.len() - 1].as_nanos(),
        total[total.len() - 1].as_nanos() - total[0].as_nanos()
    );
}

fn lock_metrics_delta(after: QueueLockMetrics, before: QueueLockMetrics) -> QueueLockMetrics {
    QueueLockMetrics {
        acquisitions: after.acquisitions.saturating_sub(before.acquisitions),
        contended_acquisitions: after.contended_acquisitions.saturating_sub(before.contended_acquisitions),
        wait_ns_total: after.wait_ns_total.saturating_sub(before.wait_ns_total),
        wait_ns_max: after.wait_ns_max,
    }
}
