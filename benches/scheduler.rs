//! Reproducible F5 scheduler throughput and latency benchmark.
//!
//! Run with `RUSTUP_TOOLCHAIN=1.85.0 cargo bench --bench scheduler`.
//! Every Routine and WorkItem is prepared before timing. The measured interval
//! covers admission through local/injection/global paths, scheduler dispatch,
//! work stealing, and worker completion.

use std::error::Error;
use std::fs;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rust_gmp_runtime::processor::ProcessorId;
use rust_gmp_runtime::queue::{WorkItem, WorkItemCompletionHandle};
use rust_gmp_runtime::routine::{Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackConfig, StackManager};

const SAMPLE_COUNT: usize = 10;
const WARMUP_TASKS: usize = 16;
const STACK_SIZE: usize = 32 * 1024;
const WORKER_COUNTS: [usize; 3] = [1, 2, 4];
const LOADS: [(usize, &str); 3] = [(32, "low"), (128, "medium"), (512, "high")];

#[derive(Clone, Copy)]
enum Admission {
    Local(ProcessorId),
    Injection,
    Global,
}

struct PreparedBatch {
    items: Vec<(WorkItem, Admission)>,
    completions: Vec<WorkItemCompletionHandle>,
    executions: Arc<AtomicUsize>,
}

#[derive(Clone, Copy)]
struct Sample {
    submit: Duration,
    dispatch: Duration,
    end_to_end: Duration,
    local: u64,
    injection: u64,
    global: u64,
    stealing: u64,
    by_worker: Vec<u64>,
}

fn main() -> Result<(), Box<dyn Error>> {
    print_environment();
    let stacks = StackManager::new(StackConfig::new(STACK_SIZE)?)?;

    for worker_count in WORKER_COUNTS {
        for (task_count, load_name) in LOADS {
            let scheduler = Scheduler::new(worker_count, task_count, task_count, task_count)?;
            run_batch(&scheduler, &stacks, WARMUP_TASKS)?;
            let mut samples = Vec::with_capacity(SAMPLE_COUNT);

            for sample_index in 0..SAMPLE_COUNT {
                let sample = measure_batch(&scheduler, &stacks, task_count)?;
                println!(
                    "scheduler sample workers={worker_count} load={load_name} tasks={task_count} index={sample_index} submit_ns={} dispatch_ns={} end_to_end_ns={} ns_per_task={} tasks_per_second={:.2} sources=local:{},injection:{},global:{},steal:{} workers={:?}",
                    sample.submit.as_nanos(),
                    sample.dispatch.as_nanos(),
                    sample.end_to_end.as_nanos(),
                    sample.end_to_end.as_nanos() / task_count as u128,
                    task_count as f64 / sample.end_to_end.as_secs_f64(),
                    sample.local,
                    sample.injection,
                    sample.global,
                    sample.stealing,
                    sample.by_worker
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

    let after = scheduler.metrics_snapshot()?;
    let local = after.selected.local - before.selected.local;
    let injection = after.selected.injection - before.selected.injection;
    let global = after.selected.global - before.selected.global;
    let stealing = after.selected.stealing - before.selected.stealing;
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
        )
        .into());
    }

    Ok(Sample {
        submit,
        dispatch,
        end_to_end,
        local,
        injection,
        global,
        stealing,
        by_worker,
    })
}

fn prepare_work(
    scheduler: &Scheduler,
    stacks: &StackManager,
    task_count: usize,
) -> Result<PreparedBatch, Box<dyn Error>> {
    let local_processor = scheduler
        .processor_ids()
        .next()
        .ok_or("scheduler has no Processor")?;
    let mut items = Vec::with_capacity(task_count);
    let mut completions = Vec::with_capacity(task_count);
    let executions = Arc::new(AtomicUsize::new(0));

    for index in 0..task_count {
        let routine = Routine::new(stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let observed = Arc::clone(&executions);
        let mut item = WorkItem::new(routine, move || {
            let mut value = std::hint::black_box(0x9e37_79b9_u64);
            for _ in 0..64 {
                value = value
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
            }
            std::hint::black_box(value);
            observed.fetch_add(1, Ordering::Relaxed);
        });
        completions.push(item.take_completion_handle().ok_or("completion handle missing")?);
        let admission = match index % 3 {
            0 => Admission::Local(local_processor),
            1 => Admission::Injection,
            _ => Admission::Global,
        };
        items.push((item, admission));
    }

    Ok(PreparedBatch {
        items,
        completions,
        executions,
    })
}

fn admit(
    scheduler: &Scheduler,
    item: WorkItem,
    admission: Admission,
) -> Result<(), Box<dyn Error>> {
    match admission {
        Admission::Local(processor) => scheduler.enqueue_local(processor, item)?,
        Admission::Injection => scheduler.submit(item)?,
        Admission::Global => scheduler.publish(item)?,
    }
    Ok(())
}

fn verify_execution_count(
    executions: &AtomicUsize,
    expected: usize,
) -> Result<(), Box<dyn Error>> {
    let observed = executions.load(Ordering::Relaxed);
    if observed != expected {
        return Err(format!("expected {expected} routine executions, observed {observed}").into());
    }
    Ok(())
}

fn report_summary(workers: usize, load: &str, tasks: usize, samples: &[Sample]) {
    let mut submit = samples.iter().map(|sample| sample.submit).collect::<Vec<_>>();
    let mut dispatch = samples.iter().map(|sample| sample.dispatch).collect::<Vec<_>>();
    let mut total = samples.iter().map(|sample| sample.end_to_end).collect::<Vec<_>>();
    submit.sort_unstable();
    dispatch.sort_unstable();
    total.sort_unstable();
    let median = total[total.len() / 2];

    println!(
        "scheduler summary workers={workers} load={load} tasks={tasks} samples={} median_submit_ns={} median_dispatch_ns={} median_end_to_end_ns={} median_ns_per_task={} median_tasks_per_second={:.2} max_observed_end_to_end_ns={} spread_ns={}",
        samples.len(),
        submit[submit.len() / 2].as_nanos(),
        dispatch[dispatch.len() / 2].as_nanos(),
        median.as_nanos(),
        median.as_nanos() / tasks as u128,
        tasks as f64 / median.as_secs_f64(),
        total[total.len() - 1].as_nanos(),
        total[total.len() - 1].as_nanos() - total[0].as_nanos()
    );
}

fn print_environment() {
    let rustc = Command::new("rustc")
        .arg("-V")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_else(|| "unavailable".to_owned());
    let cpu = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                line.strip_prefix("model name\t: ")
                    .or_else(|| line.strip_prefix("Hardware\t: "))
                    .map(str::to_owned)
            })
        })
        .unwrap_or_else(|| "unavailable".to_owned());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_else(|_| "unavailable".to_owned())
        .trim()
        .to_owned();
    let governor = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
        .unwrap_or_else(|_| "unavailable".to_owned())
        .trim()
        .to_owned();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();

    println!(
        "scheduler environment timestamp_unix={timestamp} target={}-{} rustc={rustc:?} cpu={cpu:?} kernel={kernel:?} governor={governor:?} commit={} stack_bytes={STACK_SIZE} repetitions={SAMPLE_COUNT}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        option_env!("GIT_COMMIT").unwrap_or("record-with-git-rev-parse")
    );
}
