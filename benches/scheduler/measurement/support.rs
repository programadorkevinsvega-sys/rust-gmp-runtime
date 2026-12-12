use std::error::Error;
use std::fs;
use std::time::Duration;

use rust_gmp_runtime::queue::QueueLockMetrics;

#[derive(Clone, Copy)]
pub(super) struct ProcessUsage {
    pub(super) cpu_ticks: u64,
    pub(super) peak_rss_kib: u64,
}

pub(super) struct Sample {
    pub(super) prepare: Duration,
    pub(super) submit: Duration,
    pub(super) dispatch: Duration,
    pub(super) end_to_end: Duration,
    pub(super) cpu_ticks: u64,
    pub(super) peak_rss_kib: u64,
    pub(super) task_p50_ns: u128,
    pub(super) task_p95_ns: u128,
    pub(super) task_p99_ns: u128,
    pub(super) task_max_ns: u128,
    pub(super) local: u64,
    pub(super) injection: u64,
    pub(super) global: u64,
    pub(super) stealing: u64,
    pub(super) by_worker: Vec<u64>,
    pub(super) local_lock_metrics: Vec<QueueLockMetrics>,
    pub(super) injection_lock_metrics: QueueLockMetrics,
    pub(super) global_lock_metrics: QueueLockMetrics,
}

pub(super) fn process_usage() -> Result<ProcessUsage, Box<dyn Error>> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let fields = stat.rsplit_once(')').ok_or("invalid /proc/self/stat")?.1;
    let fields = fields.split_whitespace().collect::<Vec<_>>();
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

pub(super) fn percentile(sorted: &[u128], percentile: usize) -> u128 {
    let index = ((sorted.len().saturating_sub(1)) * percentile).div_ceil(100);
    sorted[index.min(sorted.len().saturating_sub(1))]
}

pub(super) fn report_summary(workers: usize, load: &str, tasks: usize, samples: &[Sample]) {
    let mut prepare = samples
        .iter()
        .map(|sample| sample.prepare)
        .collect::<Vec<_>>();
    let mut submit = samples
        .iter()
        .map(|sample| sample.submit)
        .collect::<Vec<_>>();
    let mut dispatch = samples
        .iter()
        .map(|sample| sample.dispatch)
        .collect::<Vec<_>>();
    let mut total = samples
        .iter()
        .map(|sample| sample.end_to_end)
        .collect::<Vec<_>>();
    let mut cpu = samples
        .iter()
        .map(|sample| sample.cpu_ticks)
        .collect::<Vec<_>>();
    prepare.sort_unstable();
    submit.sort_unstable();
    dispatch.sort_unstable();
    total.sort_unstable();
    cpu.sort_unstable();
    let median = total[total.len() / 2];
    println!(
        "scheduler summary workers={workers} load={load} tasks={tasks} samples={} median_prepare_ns={} median_submit_ns={} median_dispatch_ns={} median_end_to_end_ns={} median_ns_per_task={} median_tasks_per_second={:.2} median_process_cpu_ticks={} max_process_peak_rss_kib={} max_observed_end_to_end_ns={} spread_ns={}",
        samples.len(),
        prepare[prepare.len() / 2].as_nanos(),
        submit[submit.len() / 2].as_nanos(),
        dispatch[dispatch.len() / 2].as_nanos(),
        median.as_nanos(),
        median.as_nanos() / tasks as u128,
        tasks as f64 / median.as_secs_f64(),
        cpu[cpu.len() / 2],
        samples
            .iter()
            .map(|sample| sample.peak_rss_kib)
            .max()
            .unwrap_or_default(),
        total[total.len() - 1].as_nanos(),
        total[total.len() - 1].as_nanos() - total[0].as_nanos()
    );
}

pub(super) fn lock_metrics_delta(
    after: QueueLockMetrics,
    before: QueueLockMetrics,
) -> QueueLockMetrics {
    QueueLockMetrics {
        acquisitions: after.acquisitions.saturating_sub(before.acquisitions),
        contended_acquisitions: after
            .contended_acquisitions
            .saturating_sub(before.contended_acquisitions),
        wait_ns_total: after.wait_ns_total.saturating_sub(before.wait_ns_total),
        wait_ns_max: after.wait_ns_max,
        push_operations: after.push_operations.saturating_sub(before.push_operations),
        pop_operations: after.pop_operations.saturating_sub(before.pop_operations),
        steal_operations: after
            .steal_operations
            .saturating_sub(before.steal_operations),
        push_ns_total: after.push_ns_total.saturating_sub(before.push_ns_total),
        push_ns_max: after.push_ns_max,
        pop_ns_total: after.pop_ns_total.saturating_sub(before.pop_ns_total),
        pop_ns_max: after.pop_ns_max,
        steal_ns_total: after.steal_ns_total.saturating_sub(before.steal_ns_total),
        steal_ns_max: after.steal_ns_max,
    }
}
