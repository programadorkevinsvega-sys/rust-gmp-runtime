//! Separately measures stackful suspension, wake publication, and resume latency.
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{
    ExecutionPermit, Routine, RoutineMetadata, RoutineState, WaitReason,
};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

const DEFAULT_SAMPLES: usize = 101;
const DEFAULT_ROUTINES_PER_SAMPLE: usize = 128;
const MAX_ROUTINES_PER_SAMPLE: usize = 10_000;
const WORKERS: usize = 4;
const STACK_BYTES: usize = 32 * 1024;

fn percentile(sorted: &[u128], percentile: usize) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[sorted
        .len()
        .saturating_mul(percentile)
        .div_ceil(100)
        .saturating_sub(1)]
}

fn report(stage: &str, values: &mut [u128]) {
    values.sort_unstable();
    println!(
        "stackful_suspend_wake_distribution stage={stage} count={} unit=ns percentile_method=nearest_rank p50={} p95={} p99={} min={} max_observed={}",
        values.len(),
        percentile(values, 50),
        percentile(values, 95),
        percentile(values, 99),
        values.first().copied().unwrap_or(0),
        values.last().copied().unwrap_or(0),
    );
}

fn wait_for_state(
    routine: &Routine,
    expected: RoutineState,
    timeout: Duration,
) -> Result<(), Box<dyn Error>> {
    let deadline = Instant::now() + timeout;
    loop {
        if routine.state()? == expected {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "routine {} did not reach {expected:?} within {timeout:?}",
                routine.id().get()
            )
            .into());
        }
        std::thread::yield_now();
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let samples = std::env::var("RUST_GMP_SUSPEND_WAKE_SAMPLES")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_SAMPLES);
    let routines_per_sample = std::env::var("RUST_GMP_SUSPEND_WAKE_ROUTINES")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_ROUTINES_PER_SAMPLE);
    if samples == 0 || routines_per_sample == 0 || routines_per_sample > MAX_ROUTINES_PER_SAMPLE {
        return Err("samples and routines must be nonzero; routines must not exceed 10000".into());
    }

    let backend = StackBackend::production(StackConfig::new(STACK_BYTES)?)?;
    let scheduler = Scheduler::new(
        WORKERS,
        routines_per_sample.saturating_add(8),
        routines_per_sample.saturating_add(8),
        routines_per_sample.saturating_add(8),
    )?;
    let total = samples.saturating_mul(routines_per_sample);
    let mut suspend_latencies = Vec::with_capacity(total);
    let mut wake_latencies = Vec::with_capacity(total);
    let mut resume_latencies = Vec::with_capacity(total);
    let executions = Arc::new(AtomicUsize::new(0));

    println!(
        "stackful_suspend_wake backend=GoInspired workers={WORKERS} samples={samples} routines_per_sample={routines_per_sample} total_cycles={total} stack_bytes={STACK_BYTES} measurement=suspend_wake_resume_separated"
    );

    for sample in 0..samples {
        for _ in 0..routines_per_sample {
            let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
            routine.publish()?;
            let observed = Arc::clone(&executions);
            let mut item = WorkItem::new(routine.clone(), move || {
                if ExecutionPermit::wait_current(WaitReason::External).is_err() {
                    std::process::abort();
                }
                observed.fetch_add(1, Ordering::Relaxed);
            });
            let completion = item
                .take_completion_handle()
                .ok_or("completion handle missing")?;

            let suspend_started = Instant::now();
            scheduler.submit(item)?;
            wait_for_state(&routine, RoutineState::Waiting, Duration::from_secs(5))?;
            suspend_latencies.push(suspend_started.elapsed().as_nanos());

            let wake_started = Instant::now();
            routine.wake()?;
            wake_latencies.push(wake_started.elapsed().as_nanos());

            // A worker may transition Runnable -> Running -> Dead before the
            // waking thread can inspect the intermediate state. Completion
            // provides the exact wake-to-resume completion interval.
            let resume_started = Instant::now();
            completion.join()?;
            resume_latencies.push(resume_started.elapsed().as_nanos());
            if routine.state()? != RoutineState::Dead {
                return Err(format!(
                    "routine {} did not complete after resume",
                    routine.id().get()
                )
                .into());
            }
        }
        println!(
            "stackful_suspend_wake_sample sample={sample} cycles={routines_per_sample} executed_total={}",
            executions.load(Ordering::Relaxed),
        );
    }

    if executions.load(Ordering::Relaxed) != total {
        return Err(format!(
            "exactly-once execution invariant failed: observed={} expected={total}",
            executions.load(Ordering::Relaxed),
        )
        .into());
    }
    if scheduler.queued_len()? != 0 {
        return Err("scheduler retained work after all wake/resume cycles".into());
    }

    report("suspend", &mut suspend_latencies);
    report("wake_publication", &mut wake_latencies);
    report("resume_to_completion", &mut resume_latencies);
    let worker_metrics = scheduler.metrics_snapshot()?.workers;
    println!(
        "stackful_suspend_wake_worker_metrics local_queue_pops={} injector_batches={} steal_attempts={} steal_successes={}",
        worker_metrics.local_queue_pops,
        worker_metrics.injector_batches,
        worker_metrics.steal_attempts,
        worker_metrics.steal_successes,
    );
    scheduler.shutdown()?;
    Ok(())
}
