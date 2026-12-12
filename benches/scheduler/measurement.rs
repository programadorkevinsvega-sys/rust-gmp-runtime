use std::error::Error;

use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

#[path = "measurement/support.rs"]
mod support;
use support::report_summary;
#[path = "measurement/scaling.rs"]
mod scaling;
use scaling::{
    load_points, optional_filter, sample_count, select_load_points, select_worker_counts,
    worker_counts,
};

const SAMPLE_COUNT: usize = 10;
const SCALE_SAMPLE_COUNT: usize = 3;
const WARMUP_TASKS: usize = 16;

#[path = "measurement/sample.rs"]
mod sample;
#[path = "measurement/warmup.rs"]
mod warmup;
#[path = "measurement/watchdog.rs"]
mod watchdog;

use sample::measure_batch;
use warmup::run_batch;

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let task_filter = optional_filter("RUST_GMP_BENCH_TASKS")?;
    let worker_filter = optional_filter("RUST_GMP_BENCH_WORKERS")?;
    let loads = select_load_points(&load_points(), task_filter)?;
    let sample_count = sample_count(SAMPLE_COUNT, SCALE_SAMPLE_COUNT);

    for &(task_count, load_name) in &loads {
        let workers = worker_counts(task_count)?;
        for worker_count in select_worker_counts(&workers, worker_filter)? {
            eprintln!(
                "scheduler progress stage=create workers={worker_count} load={load_name} tasks={task_count}"
            );
            let scheduler = Scheduler::new(worker_count, task_count, task_count, task_count)?;
            eprintln!(
                "scheduler progress stage=warmup-start workers={worker_count} load={load_name} tasks={task_count} warmup_tasks={WARMUP_TASKS}"
            );
            run_batch(&scheduler, &stacks, WARMUP_TASKS)?;
            eprintln!(
                "scheduler progress stage=warmup-complete workers={worker_count} load={load_name} tasks={task_count}"
            );
            let mut samples = Vec::with_capacity(sample_count);

            for sample_index in 0..sample_count {
                eprintln!(
                    "scheduler progress stage=sample-start workers={worker_count} load={load_name} tasks={task_count} sample={sample_index}"
                );
                let sample = measure_batch(&scheduler, &stacks, task_count)?;
                eprintln!(
                    "scheduler progress stage=sample-complete workers={worker_count} load={load_name} tasks={task_count} sample={sample_index}"
                );
                println!(
                    "scheduler sample workers={worker_count} load={load_name} tasks={task_count} index={sample_index} prepare_ns={} submit_ns={} dispatch_ns={} end_to_end_ns={} ns_per_task={} tasks_per_second={:.2} process_cpu_ticks={} process_peak_rss_kib={} task_latency_ns_p50={} task_latency_ns_p95={} task_latency_ns_p99={} task_latency_ns_max={} sources=local:{},injection:{},global:{} peer_steal_ops={} workers={:?} local_queue_locks={:?} injection_queue_locks={:?} global_queue_locks={:?}",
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
            eprintln!(
                "scheduler progress stage=shutdown-start workers={worker_count} load={load_name} tasks={task_count}"
            );
            scheduler.shutdown()?;
            eprintln!(
                "scheduler progress stage=shutdown-complete workers={worker_count} load={load_name} tasks={task_count}"
            );
        }
    }
    Ok(())
}

