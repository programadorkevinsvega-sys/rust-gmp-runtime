use std::error::Error;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rust_gmp_runtime::processor::ProcessorId;
use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::StackBackend;

use super::reporting::{SampleMeasurement, report_sample, report_summary};
use super::{SAMPLE_COUNT, TASK_COUNT, WORKERS};

// Keep each dispatch busy long enough for awakened peers to enter their
// selection loop and steal from the victim's published runqueue batch.
// The previous one-increment closure let the owner drain all 256 tasks before
// a peer was scheduled, so the "single_victim" scenario measured wake latency
// rather than work-stealing.
const TASK_WORK_ITERATIONS: u64 = 65_536;

pub(super) fn run_scenario(
    name: &str,
    distribution: &[usize; WORKERS],
    scheduler: &Scheduler,
    stacks: &StackBackend,
    processors: &[ProcessorId],
) -> Result<(), Box<dyn Error>> {
    let mut samples = Vec::with_capacity(SAMPLE_COUNT);
    for sample in 0..SAMPLE_COUNT {
        eprintln!("work_stealing progress scenario={name} sample={sample} stage=snapshot-before");
        let before = scheduler.metrics_snapshot()?;
        let before_workers = scheduler.worker_snapshots()?;
        let executed = Arc::new(AtomicUsize::new(0));
        let mut completions = Vec::with_capacity(TASK_COUNT);
        for (processor_index, count) in distribution.iter().copied().enumerate() {
            for _ in 0..count {
                let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
                routine.publish()?;
                let counter = Arc::clone(&executed);
                let mut item = WorkItem::new(routine, move || {
                    let mut checksum = 0_u64;
                    for iteration in 0..TASK_WORK_ITERATIONS {
                        let iteration = std::hint::black_box(iteration);
                        checksum =
                            checksum.wrapping_add(iteration.wrapping_mul(0x9e37_79b9_7f4a_7c15));
                    }
                    std::hint::black_box(checksum);
                    counter.fetch_add(1, Ordering::Relaxed);
                });
                completions.push(
                    item.take_completion_handle()
                        .ok_or("completion handle missing")?,
                );
                scheduler.enqueue_local(processors[processor_index], item)?;
            }
        }
        eprintln!(
            "work_stealing progress scenario={name} sample={sample} stage=admission-complete tasks={}",
            completions.len()
        );
        let sampler_stop = Arc::new(AtomicBool::new(false));
        let queue_depth_samples = Arc::new(Mutex::new(Vec::new()));
        let (_dispatch_observation, duration) = std::thread::scope(|scope| {
            let sampler_stop_for_thread = Arc::clone(&sampler_stop);
            let queue_depth_samples = Arc::clone(&queue_depth_samples);
            let sampler_started = Instant::now();
            let sampler = scope.spawn(move || {
                let mut samples_since_report = 0usize;
                while !sampler_stop_for_thread.load(Ordering::Acquire) {
                    if let Ok(workers) = scheduler.worker_snapshots() {
                        let depths = workers
                            .iter()
                            .map(|worker| worker.runqueue_depth)
                            .collect::<Vec<_>>();
                        if let Ok(mut samples) = queue_depth_samples.lock() {
                            samples.push((sampler_started.elapsed().as_nanos(), depths));
                        }
                        samples_since_report += 1;
                        if samples_since_report >= 1_000 {
                            eprintln!(
                                "work_stealing progress scenario={name} sample={sample} stage=dispatch-watchdog elapsed_ms={} workers={:?}",
                                sampler_started.elapsed().as_millis(),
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
                            );
                            samples_since_report = 0;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let started = Instant::now();
            eprintln!(
                "work_stealing progress scenario={name} sample={sample} stage=dispatch-start tasks={TASK_COUNT}"
            );
            let result = scheduler.run_until_idle(TASK_COUNT);
            eprintln!(
                "work_stealing progress scenario={name} sample={sample} stage=dispatch-return dispatched={:?}",
                result.as_ref().ok()
            );
            let duration = started.elapsed();
            sampler_stop.store(true, Ordering::Release);
            sampler
                .join()
                .map_err(|error| format!("worker runqueue sampler panicked: {error:?}"))?;
            result
                .map(|dispatched| (dispatched, duration))
                .map_err(|error| Box::new(error) as Box<dyn Error>)
        })?;
        eprintln!(
            "work_stealing progress scenario={name} sample={sample} stage=join-start tasks={}",
            completions.len()
        );
        for completion in completions {
            completion.join()?;
        }
        eprintln!("work_stealing progress scenario={name} sample={sample} stage=join-complete");
        let after = scheduler.metrics_snapshot()?;
        let after_workers = scheduler.worker_snapshots()?;
        let dispatched = after
            .dispatches
            .completed
            .saturating_sub(before.dispatches.completed) as usize;
        let observed = executed.load(Ordering::Relaxed);
        let queue_depth_timeline = queue_depth_samples
            .lock()
            .map_err(|error| format!("queue depth sampler lock poisoned: {error}"))?
            .clone();
        println!(
            "work_stealing workload scenario={name} sample={sample} iterations_per_task={TASK_WORK_ITERATIONS} queue_depth_timeline_ns_by_worker={queue_depth_timeline:?}"
        );
        samples.push(report_sample(SampleMeasurement {
            name,
            sample,
            duration,
            dispatched,
            observed,
            after: &after,
            before: &before,
            after_workers: &after_workers,
            before_workers: &before_workers,
        })?);
    }
    report_summary(name, &samples)?;
    Ok(())
}
