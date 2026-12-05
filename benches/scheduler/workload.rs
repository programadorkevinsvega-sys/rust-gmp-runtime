use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rust_gmp_runtime::processor::ProcessorId;
use rust_gmp_runtime::queue::{WorkItem, WorkItemCompletionHandle};
use rust_gmp_runtime::routine::{Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::StackBackend;

pub(super) enum Admission {
    Local(ProcessorId),
    Injection,
    Global,
}

pub(super) struct PreparedBatch {
    pub(super) items: Vec<(WorkItem, Admission)>,
    pub(super) completions: Vec<WorkItemCompletionHandle>,
    pub(super) executions: Arc<AtomicUsize>,
    pub(super) task_latencies_ns: Arc<Mutex<Vec<u128>>>,
}

pub(super) fn prepare_work(
    scheduler: &Scheduler,
    stacks: &StackBackend,
    task_count: usize,
) -> Result<PreparedBatch, Box<dyn Error>> {
    let local_processor = scheduler
        .processor_ids()
        .next()
        .ok_or("scheduler has no Processor")?;
    let mut items = Vec::with_capacity(task_count);
    let mut completions = Vec::with_capacity(task_count);
    let executions = Arc::new(AtomicUsize::new(0));
    let task_latencies_ns = Arc::new(Mutex::new(Vec::with_capacity(task_count)));

    for index in 0..task_count {
        let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
        routine.publish()?;
        let observed = Arc::clone(&executions);
        let latencies = Arc::clone(&task_latencies_ns);
        let mut item = WorkItem::new(routine, move || {
            let started = Instant::now();
            let mut value = std::hint::black_box(0x9e37_79b9_u64);
            for _ in 0..64 {
                value = value
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
            }
            std::hint::black_box(value);
            if let Ok(mut samples) = latencies.lock() {
                samples.push(started.elapsed().as_nanos());
            }
            observed.fetch_add(1, Ordering::Relaxed);
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("completion handle missing")?,
        );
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
        task_latencies_ns,
    })
}

pub(super) fn admit(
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

pub(super) fn verify_execution_count(
    executions: &AtomicUsize,
    expected: usize,
) -> Result<(), Box<dyn Error>> {
    let observed = executions.load(Ordering::Relaxed);
    if observed != expected {
        return Err(format!("expected {expected} routine executions, observed {observed}").into());
    }
    Ok(())
}
