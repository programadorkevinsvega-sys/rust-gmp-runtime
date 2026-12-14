use std::error::Error;
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata, WaitReason};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend};

use super::WORKERS;
use super::memory_watchdog::run_dispatch_with_watchdog;
#[path = "memory_cycle_validation.rs"]
mod memory_cycle_validation;
#[path = "memory_cycle_cleanup.rs"]
mod memory_cycle_cleanup;
use super::{process_memory, stack_idle};

pub(super) fn run_cycle(
    cycle: usize,
    cycles: usize,
    count: usize,
    manager: &GoInspiredStackManager,
    backend: &StackBackend,
    previous_post_purge: &mut Option<process_memory::ProcessMemory>,
    previous_vma_path: &mut Option<String>,
) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let scheduler = Scheduler::new(
        WORKERS,
        count.saturating_add(8),
        count.saturating_add(8),
        count.saturating_add(8),
    )?;
    let dispatches_before_creation = scheduler.metrics_snapshot()?;
    let creation_started = Instant::now();
    let mut routines = Vec::with_capacity(count);
    let mut completions = Vec::with_capacity(count);
    for index in 0..count {
        if index > 0 && index % 100_000 == 0 {
            eprintln!(
                "memory_audit progress cycle={cycle} stage=creation created={index} target={count}"
            );
        }
        let routine = Routine::new_production(backend, RoutineMetadata::new())?;
        routine.publish()?;
        let mut item = WorkItem::new(routine.clone(), || {
            if ExecutionPermit::wait_current(WaitReason::External).is_err() {
                std::process::abort();
            }
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("missing completion handle")?,
        );
        scheduler.submit(item)?;
        routines.push(routine);
    }
    let creation_ns = creation_started.elapsed().as_nanos();
    eprintln!(
        "memory_audit progress cycle={cycle} stage=creation-complete created={count} creation_ns={creation_ns}"
    );
    let suspension_started = Instant::now();
    eprintln!("memory_audit progress cycle={cycle} stage=suspend-dispatch-start target={count}");
    let suspend_observation = run_dispatch_with_watchdog(&scheduler, count, "suspend")?;
    eprintln!(
        "memory_audit progress cycle={cycle} stage=suspend-observation-complete observed={suspend_observation}"
    );
    let suspension_ns = suspension_started.elapsed().as_nanos();
    let waiting = routines
        .iter()
        .filter(|r| {
            matches!(
                r.state(),
                Ok(rust_gmp_runtime::routine::RoutineState::Waiting)
            )
        })
        .count();
    let suspended_metrics = manager.metrics()?;
    let suspended_dispatch_snapshot = scheduler.metrics_snapshot()?;
    let suspended = suspended_dispatch_snapshot
        .workers
        .completed_dispatches
        .saturating_sub(dispatches_before_creation.workers.completed_dispatches)
        as usize;
    let suspended_mem = process_memory::snapshot();
    let prefix = format!("f6-memory-cycle-{cycle}");
    let waiting_path = format!("{prefix}-waiting-vmas.tsv");
    let waiting_ranges = manager.reserved_span_ranges()?;
    if waiting_ranges.is_empty() {
        return Err("active suspended routines have no Go-inspired span ranges".into());
    }
    let waiting_vmas = vma_snapshot::write_snapshot(&waiting_path, "waiting", &waiting_ranges)?;
    if suspended != count || waiting != count || suspended_metrics.active_stacks != count as u64 {
        return Err(format!("cycle {cycle}: expected {count} Waiting; dispatches={suspended}, waiting={waiting}, active={}",suspended_metrics.active_stacks).into());
    }
    let resume_started = Instant::now();
    let resume_dispatches_before = scheduler.metrics_snapshot()?;
    eprintln!("memory_audit progress cycle={cycle} stage=wake-start routines={count}");
    for r in &routines {
        r.wake()?;
    }
    eprintln!("memory_audit progress cycle={cycle} stage=resume-dispatch-start target={count}");
    let resume_observation = run_dispatch_with_watchdog(&scheduler, count, "resume")?;
    eprintln!(
        "memory_audit progress cycle={cycle} stage=resume-observation-complete observed={resume_observation}"
    );
    eprintln!("memory_audit progress cycle={cycle} stage=completion-join-start routines={count}");
    for c in completions {
        c.join()?;
    }
    eprintln!("memory_audit progress cycle={cycle} stage=completion-join-complete");
    let resume_dispatches_after = scheduler.metrics_snapshot()?;
    let resumed = resume_dispatches_after
        .workers
        .completed_dispatches
        .saturating_sub(resume_dispatches_before.workers.completed_dispatches)
        as usize;
    drop(routines);
    let resume_ns = resume_started.elapsed().as_nanos();
    stack_idle::wait_for_no_active_stacks(manager, "memory audit")?;
    let shutdown_started = Instant::now();
    eprintln!("memory_audit progress cycle={cycle} stage=shutdown-start");
    scheduler.shutdown()?;
    eprintln!("memory_audit progress cycle={cycle} stage=shutdown-complete");
    drop(scheduler);
    backend.flush_current_thread_cache()?;
    let shutdown_ns = shutdown_started.elapsed().as_nanos();
    memory_cycle_cleanup::finish_cycle(
        cycle,
        cycles,
        count,
        started,
        manager,
        previous_post_purge,
        previous_vma_path,
        &prefix,
        &waiting_vmas,
        suspended_mem,
        waiting,
        resumed,
        creation_ns,
        suspension_ns,
        resume_ns,
        shutdown_ns,
        suspended_metrics.active_stacks,
        suspended_metrics.reserved_virtual_bytes,
        suspended_metrics.accessible_virtual_bytes,
    )?;
    Ok(())
}
