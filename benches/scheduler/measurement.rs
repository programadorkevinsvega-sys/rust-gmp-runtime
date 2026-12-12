use std::error::Error;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

use super::workload::{admit, prepare_work, verify_execution_count};
#[path = "measurement/support.rs"]
mod support;
use support::{Sample, lock_metrics_delta, percentile, process_usage, report_summary};
#[path = "measurement/scaling.rs"]
mod scaling;
use scaling::{
    load_points, optional_filter, sample_count, select_load_points, select_worker_counts,
    worker_counts,
};

const SAMPLE_COUNT: usize = 10;
const SCALE_SAMPLE_COUNT: usize = 3;
const WARMUP_TASKS: usize = 16;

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

fn run_batch(
    scheduler: &Scheduler,
    stacks: &StackBackend,
    task_count: usize,
) -> Result<(), Box<dyn Error>> {
    eprintln!("scheduler progress stage=warmup-prepare-start tasks={task_count}");
    let prepared = prepare_work(scheduler, stacks, task_count)?;
    eprintln!("scheduler progress stage=warmup-admit-start tasks={task_count}");
    for (item, admission) in prepared.items {
        admit(scheduler, item, admission)?;
    }
    eprintln!("scheduler progress stage=warmup-dispatch-start tasks={task_count}");
    let dispatched = run_dispatch_with_watchdog(scheduler, task_count, "warmup")?;
    eprintln!(
        "scheduler progress stage=warmup-dispatch-complete tasks={task_count} dispatched={dispatched}"
    );
    if dispatched != task_count {
        return Err(format!("warm-up dispatched {dispatched}/{task_count} tasks").into());
    }
    eprintln!("scheduler progress stage=warmup-join-start tasks={task_count}");
    for completion in prepared.completions {
        completion.join()?;
    }
    eprintln!("scheduler progress stage=warmup-join-complete tasks={task_count}");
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
    let dispatched = run_dispatch_with_watchdog(scheduler, task_count, "sample")?;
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

fn run_dispatch_with_watchdog(
    scheduler: &Scheduler,
    task_count: usize,
    stage: &'static str,
) -> Result<usize, Box<dyn Error>> {
    std::thread::scope(|scope| {
        let (stop_sender, stop_receiver) = mpsc::channel();
        let monitor = scope.spawn(move || {
            let started = Instant::now();
            loop {
                match stop_receiver.recv_timeout(Duration::from_secs(1)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                match scheduler.worker_snapshots() {
                    Ok(workers) => eprintln!(
                        "scheduler watchdog stage={stage} elapsed_ms={} workers={:?}",
                        started.elapsed().as_millis(),
                        workers
                            .iter()
                            .map(|worker| (
                                worker.id.index(),
                                &worker.state,
                                worker.runqueue_depth,
                                worker.completed_dispatches,
                                worker.steal_attempts,
                                worker.steal_successes,
                                worker.steal_failures
                            ))
                            .collect::<Vec<_>>()
                    ),
                    Err(error) => {
                        eprintln!("scheduler watchdog stage={stage} snapshot_error={error}")
                    }
                }
            }
        });
        let result = scheduler.run_until_idle(task_count);
        drop(stop_sender);
        monitor.join().map_err(|error| {
            std::io::Error::other(format!("scheduler watchdog panicked: {error:?}"))
        })?;
        result.map_err(|error| Box::new(error) as Box<dyn Error>)
    })
}
