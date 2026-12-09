//! Measures scheduler stealing with deliberately skewed local-queue loads.

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rust_gmp_runtime::processor::ProcessorId;
use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

const SAMPLE_COUNT: usize = 10;
const TASK_COUNT: usize = 256;
const WORKERS: usize = 4;
const STACK_SIZE: usize = 64 * 1024;

fn main() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::go_inspired(StackConfig::new(STACK_SIZE)?)?;
    let scheduler = Scheduler::new(WORKERS, TASK_COUNT, TASK_COUNT, TASK_COUNT)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    if processors.len() != WORKERS {
        return Err(format!("expected {WORKERS} Processors, got {}", processors.len()).into());
    }
    println!(
        "work_stealing workers={WORKERS} tasks={TASK_COUNT} samples={SAMPLE_COUNT} scenarios=balanced,single_victim,90_10_skew,burst_100_0"
    );
    run_scenario(
        "balanced",
        &[TASK_COUNT / WORKERS; WORKERS],
        &scheduler,
        &stacks,
        &processors,
    )?;
    run_scenario(
        "single_victim",
        &[TASK_COUNT, 0, 0, 0],
        &scheduler,
        &stacks,
        &processors,
    )?;
    run_scenario(
        "90_10_skew",
        &[TASK_COUNT - TASK_COUNT / 10, TASK_COUNT / 10, 0, 0],
        &scheduler,
        &stacks,
        &processors,
    )?;
    run_scenario(
        "burst_100_0",
        &[TASK_COUNT, 0, 0, 0],
        &scheduler,
        &stacks,
        &processors,
    )?;
    scheduler.shutdown()?;
    Ok(())
}

fn run_scenario(
    name: &str,
    distribution: &[usize; WORKERS],
    scheduler: &Scheduler,
    stacks: &StackBackend,
    processors: &[ProcessorId],
) -> Result<(), Box<dyn Error>> {
    let mut elapsed = Vec::with_capacity(SAMPLE_COUNT);
    let mut total_steals = 0_u64;
    let mut total_steal_attempts = 0_u64;
    let mut total_steal_failures = 0_u64;
    for sample in 0..SAMPLE_COUNT {
        let before = scheduler.metrics_snapshot()?;
        let executed = Arc::new(AtomicUsize::new(0));
        let mut completions = Vec::with_capacity(TASK_COUNT);
        for (processor_index, count) in distribution.iter().copied().enumerate() {
            for _ in 0..count {
                let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
                routine.publish()?;
                let counter = Arc::clone(&executed);
                let mut item = WorkItem::new(routine, move || {
                    counter.fetch_add(1, Ordering::Relaxed);
                    std::hint::black_box(1_usize);
                });
                let completion = item
                    .take_completion_handle()
                    .ok_or("completion handle missing")?;
                completions.push(completion);
                scheduler.enqueue_local(processors[processor_index], item)?;
            }
        }
        let started = Instant::now();
        let dispatched = scheduler.run_until_idle(TASK_COUNT)?;
        for completion in completions {
            completion.join()?;
        }
        let duration = started.elapsed();
        let after = scheduler.metrics_snapshot()?;
        let steals = after
            .selected
            .stealing
            .saturating_sub(before.selected.stealing);
        let completed = after
            .dispatches
            .completed
            .saturating_sub(before.dispatches.completed);
        let attempted = after
            .dispatches
            .attempted
            .saturating_sub(before.dispatches.attempted);
        let failed = after
            .dispatches
            .failed
            .saturating_sub(before.dispatches.failed);
        let steal_attempted = after
            .steals
            .attempted
            .saturating_sub(before.steals.attempted);
        let steal_successful = after
            .steals
            .successful
            .saturating_sub(before.steals.successful);
        let steal_failed = after.steals.failed.saturating_sub(before.steals.failed);
        let observed = executed.load(Ordering::Relaxed);
        let dispatches_by_worker = after
            .dispatches_by_machine
            .iter()
            .zip(before.dispatches_by_machine.iter())
            .map(|(after, before)| after.saturating_sub(*before))
            .collect::<Vec<_>>();
        let worker_total = dispatches_by_worker.iter().sum::<u64>();
        let migrated_dispatches = dispatches_by_worker.iter().skip(1).sum::<u64>();
        if worker_total != TASK_COUNT as u64 || migrated_dispatches == 0 {
            return Err(format!(
                "{name} sample {sample}: dispatches_by_worker={dispatches_by_worker:?}, migrated_dispatches={migrated_dispatches}, expected all tasks to be dispatched and at least one to migrate away from the admission workers"
            ).into());
        }
        if dispatched != TASK_COUNT
            || completed != TASK_COUNT as u64
            || attempted != TASK_COUNT as u64
            || failed != 0
            || observed != TASK_COUNT
            || steal_attempted != steal_successful + steal_failed
            || steals != steal_successful
        {
            return Err(format!(
                "{name} sample {sample}: dispatched={dispatched}, attempted={attempted}, completed={completed}, failed={failed}, executed={observed}"
            )
            .into());
        }
        total_steals = total_steals.saturating_add(steals);
        total_steal_attempts = total_steal_attempts.saturating_add(steal_attempted);
        total_steal_failures = total_steal_failures.saturating_add(steal_failed);
        elapsed.push(duration);
        println!(
            "work_stealing scenario={name} sample={sample} elapsed_ns={} ns_per_task={} steals={} steal_attempted={} steal_successful={} steal_failed={} tasks_per_second={:.2} completed={} executed={} dispatches_by_worker={dispatches_by_worker:?} migrated_dispatches={migrated_dispatches}",
            duration.as_nanos(),
            duration.as_nanos() / TASK_COUNT as u128,
            steals,
            steal_attempted,
            steal_successful,
            steal_failed,
            TASK_COUNT as f64 / duration.as_secs_f64(),
            completed,
            observed
        );
        for (processor_index, (after_lock, before_lock)) in after
            .local_queue_locks
            .iter()
            .zip(before.local_queue_locks.iter())
            .enumerate()
        {
            println!(
                "work_stealing_queue_metrics scenario={name} sample={sample} processor={processor_index} lock_acquisitions={} lock_contended={} lock_wait_ns={} push_ops={} push_ns={} pop_ops={} pop_ns={} steal_ops={} steal_ns={}",
                after_lock
                    .acquisitions
                    .saturating_sub(before_lock.acquisitions),
                after_lock
                    .contended_acquisitions
                    .saturating_sub(before_lock.contended_acquisitions),
                after_lock
                    .wait_ns_total
                    .saturating_sub(before_lock.wait_ns_total),
                after_lock
                    .push_operations
                    .saturating_sub(before_lock.push_operations),
                after_lock
                    .push_ns_total
                    .saturating_sub(before_lock.push_ns_total),
                after_lock
                    .pop_operations
                    .saturating_sub(before_lock.pop_operations),
                after_lock
                    .pop_ns_total
                    .saturating_sub(before_lock.pop_ns_total),
                after_lock
                    .steal_operations
                    .saturating_sub(before_lock.steal_operations),
                after_lock
                    .steal_ns_total
                    .saturating_sub(before_lock.steal_ns_total),
            );
        }
        for (queue_name, after_lock, before_lock) in [
            (
                "global",
                after.global_queue_locks,
                before.global_queue_locks,
            ),
            (
                "injection",
                after.injection_queue_locks,
                before.injection_queue_locks,
            ),
        ] {
            println!(
                "work_stealing_shared_queue_metrics scenario={name} sample={sample} queue={queue_name} lock_acquisitions={} lock_contended={} lock_wait_ns={} push_ops={} push_ns={} pop_ops={} pop_ns={}",
                after_lock.acquisitions.saturating_sub(before_lock.acquisitions),
                after_lock.contended_acquisitions.saturating_sub(before_lock.contended_acquisitions),
                after_lock.wait_ns_total.saturating_sub(before_lock.wait_ns_total),
                after_lock.push_operations.saturating_sub(before_lock.push_operations),
                after_lock.push_ns_total.saturating_sub(before_lock.push_ns_total),
                after_lock.pop_operations.saturating_sub(before_lock.pop_operations),
                after_lock.pop_ns_total.saturating_sub(before_lock.pop_ns_total),
            );
        }
    }
    report(
        name,
        &mut elapsed,
        total_steals,
        total_steal_attempts,
        total_steal_failures,
    );
    Ok(())
}

fn report(
    name: &str,
    samples: &mut [Duration],
    steals: u64,
    steal_attempts: u64,
    steal_failures: u64,
) {
    samples.sort_unstable();
    let p95_index = (samples.len() * 95).div_ceil(100).saturating_sub(1);
    let median = samples[samples.len() / 2].as_nanos();
    println!(
        "work_stealing summary scenario={name} samples={} median_ns={median} p95_ns={} max_observed_ns={} total_steals={steals} total_steal_attempts={steal_attempts} total_steal_failures={steal_failures}",
        samples.len(),
        samples[p95_index].as_nanos(),
        samples[samples.len() - 1].as_nanos()
    );
}
