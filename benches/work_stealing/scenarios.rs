use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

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
        let started = Instant::now();
        let dispatched = scheduler.run_until_idle(TASK_COUNT)?;
        for completion in completions {
            completion.join()?;
        }
        let duration = started.elapsed();
        let after = scheduler.metrics_snapshot()?;
        let after_workers = scheduler.worker_snapshots();
        let observed = executed.load(Ordering::Relaxed);
        println!(
            "work_stealing workload scenario={name} sample={sample} iterations_per_task={TASK_WORK_ITERATIONS}"
        );
        samples.push(report_sample(SampleMeasurement {
            name,
            sample,
            duration,
            dispatched,
            observed,
            after: &after,
            before: &before,
            after_workers: &after_workers?,
            before_workers: &before_workers,
        })?);
    }
    report_summary(name, &samples);
    Ok(())
}
