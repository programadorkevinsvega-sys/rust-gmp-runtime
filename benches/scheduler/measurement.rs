use std::error::Error;
use std::time::{Duration, Instant};

use rust_gmp_runtime::queue::QueueLockMetrics;
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::StackManager;

use super::workload::{admit, prepare_work, verify_execution_count};

mod support;
use support::{lock_metrics_delta, percentile, process_usage, report_summary, ProcessUsage};

const SAMPLE_COUNT: usize = 10;
const WARMUP_TASKS: usize = 16;
const WORKER_COUNTS: [usize; 3] = [1, 2, 4];
const LOADS: [(usize, &str); 3] = [(32, "low"), (128, "medium"), (512, "high")];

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
