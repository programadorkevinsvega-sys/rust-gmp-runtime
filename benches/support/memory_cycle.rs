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
use super::{process_memory, stack_idle, vma_snapshot};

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
    let before_purge = manager.metrics()?;
    let mem_before = process_memory::snapshot();
    let glibc_before = process_memory::allocator_stats(mem_before);
    let before_path = format!("{prefix}-before-purge-vmas.tsv");
    let before_ranges = manager.reserved_span_ranges()?;
    let before_vmas = vma_snapshot::write_snapshot(&before_path, "before_purge", &before_ranges)?;

    let default_trim_started = Instant::now();
    let default_trimmed_spans = manager.trim()?;
    let default_trim_ns = default_trim_started.elapsed().as_nanos();
    let after_default_trim = manager.metrics()?;
    let mem_after_default_trim = process_memory::snapshot();
    let glibc_after_default_trim = process_memory::allocator_stats(mem_after_default_trim);
    let default_path = format!("{prefix}-after-default-trim-vmas.tsv");
    let default_ranges = manager.reserved_span_ranges()?;
    let default_vmas =
        vma_snapshot::write_snapshot(&default_path, "after_default_trim", &default_ranges)?;
    let default_delta = vma_snapshot::compare(&before_path, &default_path)?;

    let pressure_trim_started = Instant::now();
    let pressure_trimmed_spans = manager.trim_to_retained_spans(0)?;
    let pressure_trim_ns = pressure_trim_started.elapsed().as_nanos();
    let after_pressure_trim = manager.metrics()?;
    let mem_after_pressure_trim = process_memory::snapshot();
    let glibc_after_pressure_trim = process_memory::allocator_stats(mem_after_pressure_trim);
    let pressure_path = format!("{prefix}-after-pressure-trim-vmas.tsv");
    let pressure_ranges = manager.reserved_span_ranges()?;
    if !pressure_ranges.is_empty() {
        return Err(format!(
            "cycle {cycle}: stack spans remain after pressure trim: {}",
            pressure_ranges.len()
        )
        .into());
    }
    let pressure_vmas =
        vma_snapshot::write_snapshot(&pressure_path, "after_pressure_trim", &pressure_ranges)?;
    let pressure_delta = vma_snapshot::compare(&default_path, &pressure_path)?;

    let libc_trim = process_memory::trim_libc_heap();
    let mem_after_libc = process_memory::snapshot();
    let glibc_after_libc_trim = process_memory::allocator_stats(mem_after_libc);
    let libc_path = format!("{prefix}-after-libc-trim-vmas.tsv");
    let libc_ranges = manager.reserved_span_ranges()?;
    let libc_vmas = vma_snapshot::write_snapshot(&libc_path, "after_libc_trim", &libc_ranges)?;
    let libc_delta = vma_snapshot::compare(&pressure_path, &libc_path)?;
    let cycle_vma_delta = if let Some(previous) = previous_vma_path.as_ref() {
        vma_snapshot::compare(previous, &libc_path)?
    } else {
        "vma_cycle_comparison=baseline_unavailable".to_owned()
    };
    let rss_growth = memory_cycle_validation::growth(
        previous_post_purge
            .as_ref()
            .and_then(|memory| memory.rss_kib),
        mem_after_libc.rss_kib,
    );
    let pss_growth = memory_cycle_validation::growth(
        previous_post_purge
            .as_ref()
            .and_then(|memory| memory.pss_kib),
        mem_after_libc.pss_kib,
    );
    let vmsize_growth = memory_cycle_validation::growth(
        previous_post_purge
            .as_ref()
            .and_then(|memory| memory.virtual_kib),
        mem_after_libc.virtual_kib,
    );
    memory_cycle_validation::ensure_post_warmup_growth(
        cycle,
        cycles,
        rss_growth,
        pss_growth,
        vmsize_growth,
    )?;
    *previous_post_purge = Some(mem_after_libc);
    *previous_vma_path = Some(libc_path.clone());
    println!(
        "memory_cycle cycle={cycle} created={count} creation_ns={creation_ns} suspension_ns={suspension_ns} suspended={waiting} resumed={resumed} resume_ns={resume_ns} shutdown_ns={shutdown_ns} stacks_active_waiting={} stack_reserved_waiting={} stack_accessible_waiting={} memory_waiting={suspended_mem:?} vmas_waiting={waiting_vmas} memory_before_purge={mem_before:?} glibc_before={glibc_before:?} vmas_before_purge={before_vmas} active_before_purge={} reserved_before_purge={} free_slots_before_purge={} default_trimmed_spans={default_trimmed_spans} default_trim_ns={default_trim_ns} memory_after_default_trim={mem_after_default_trim:?} glibc_after_default_trim={glibc_after_default_trim:?} vmas_after_default_trim={default_vmas} active_after_default_trim={} reserved_after_default_trim={} free_slots_after_default_trim={} pressure_trimmed_spans={pressure_trimmed_spans} pressure_trim_ns={pressure_trim_ns} memory_after_pressure_trim={mem_after_pressure_trim:?} glibc_after_pressure_trim={glibc_after_pressure_trim:?} vmas_after_pressure_trim={pressure_vmas} memory_after_libc_trim={mem_after_libc:?} glibc_after_libc_trim={glibc_after_libc_trim:?} vmas_after_libc_trim={libc_vmas} malloc_trim_released={libc_trim} {default_delta} {pressure_delta} {libc_delta} {cycle_vma_delta} rss_growth_vs_previous_cycle_kib={rss_growth:?} pss_growth_vs_previous_cycle_kib={pss_growth:?} vmsize_growth_vs_previous_cycle_kib={vmsize_growth:?} elapsed_ns={}",
        suspended_metrics.active_stacks,
        suspended_metrics.reserved_virtual_bytes,
        suspended_metrics.accessible_virtual_bytes,
        before_purge.active_stacks,
        before_purge.reserved_virtual_bytes,
        before_purge.global_free_slots + before_purge.local_free_slots,
        after_default_trim.active_stacks,
        after_default_trim.reserved_virtual_bytes,
        after_default_trim.global_free_slots + after_default_trim.local_free_slots,
        started.elapsed().as_nanos()
    );
    if resumed != count
        || after_pressure_trim.active_stacks != 0
        || after_pressure_trim.reserved_virtual_bytes != 0
        || after_pressure_trim.accessible_virtual_bytes != 0
        || after_pressure_trim.global_free_slots != 0
        || after_pressure_trim.local_free_slots != 0
    {
        return Err(format!(
            "cycle {cycle}: stack allocator not fully purged: {after_pressure_trim:?}"
        )
        .into());
    }
    Ok(())
}
