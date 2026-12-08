//! Three independent production stackful lifecycle cycles with per-VMA snapshots.
use std::error::Error;
use std::time::Instant;
#[path = "support/process_memory.rs"]
mod process_memory;
#[path = "support/stack_idle.rs"]
mod stack_idle;
#[path = "support/vma_snapshot.rs"]
mod vma_snapshot;
use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata, WaitReason};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};
const ROUTINES: usize = 1_000_000;
const CYCLES: usize = 3;
const WORKERS: usize = 4;
fn main() -> Result<(), Box<dyn Error>> {
    let count = std::env::var("RUST_GMP_MEMORY_CYCLE_ROUTINES")
        .map(|v| v.parse())
        .unwrap_or(Ok(ROUTINES))?;
    let stack = std::env::var("RUST_GMP_MEMORY_CYCLE_STACK_BYTES")
        .map(|v| v.parse())
        .unwrap_or(Ok(16 * 1024))?;
    if count == 0 || stack == 0 {
        return Err("routine and stack sizes must be nonzero".into());
    }
    let manager = GoInspiredStackManager::new(StackConfig::new(stack)?)?;
    let backend = StackBackend::GoInspired(manager.clone());
    let baseline = process_memory::snapshot();
    println!(
        "memory_audit backend=GoInspired cycles={CYCLES} routines={count} workers={WORKERS} stack_bytes={} baseline={baseline:?}",
        manager.stack_size()
    );
    let mut previous_post_purge: Option<process_memory::ProcessMemory> = None;
    let mut previous_vma_path: Option<String> = None;
    for cycle in 1..=CYCLES {
        let started = Instant::now();
        let scheduler = Scheduler::new(
            WORKERS,
            count.saturating_add(8),
            count.saturating_add(8),
            count.saturating_add(8),
        )?;
        let creation_started = Instant::now();
        let mut routines = Vec::with_capacity(count);
        let mut completions = Vec::with_capacity(count);
        for _ in 0..count {
            let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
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
        let suspension_started = Instant::now();
        let suspended = scheduler.run_until_idle(count)?;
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
        let suspended_mem = process_memory::snapshot();
        let prefix = format!("f6-memory-cycle-{cycle}");
        let waiting_path = format!("{prefix}-waiting-vmas.tsv");
        let waiting_ranges = manager.reserved_span_ranges()?;
        if waiting_ranges.is_empty() {\n            return Err("active suspended routines have no Go-inspired span ranges".into());\n        }\n        let waiting_vmas = vma_snapshot::write_snapshot(&waiting_path, "waiting", &waiting_ranges)?;
        if suspended != count || waiting != count || suspended_metrics.active_stacks != count as u64
        {
            return Err(format!("cycle {cycle}: expected {count} Waiting; dispatches={suspended}, waiting={waiting}, active={}",suspended_metrics.active_stacks).into());
        }
        let resume_started = Instant::now();
        for r in &routines {
            r.wake()?;
        }
        let resumed = scheduler.run_until_idle(count)?;
        for c in completions {
            c.join()?;
        }
        drop(routines);
        let resume_ns = resume_started.elapsed().as_nanos();
        stack_idle::wait_for_no_active_stacks(&manager, "memory audit")?;
        let shutdown_started = Instant::now();
        scheduler.shutdown()?;
        drop(scheduler);
        backend.flush_current_thread_cache()?;
        let shutdown_ns = shutdown_started.elapsed().as_nanos();
        let before_purge = manager.metrics()?;
        let mem_before = process_memory::snapshot();
        let before_path = format!("{prefix}-before-purge-vmas.tsv");
        let before_ranges = manager.reserved_span_ranges()?;
        let before_vmas =
            vma_snapshot::write_snapshot(&before_path, "before_purge", &before_ranges)?;
        let purge_started = Instant::now();
        let purged = manager.release_empty_spans()?;
        let purge_ns = purge_started.elapsed().as_nanos();
        let after_purge = manager.metrics()?;
        let mem_after_purge = process_memory::snapshot();
        let after_path = format!("{prefix}-after-purge-vmas.tsv");
        let after_ranges = manager.reserved_span_ranges()?;
        if !after_ranges.is_empty() {\n            return Err(format!("cycle {cycle}: stack spans remain after purge: {}", after_ranges.len()).into());\n        }\n        let after_vmas = vma_snapshot::write_snapshot(&after_path, "after_purge", &after_ranges)?;
        let delta = vma_snapshot::compare(&before_path, &after_path)?;
        let libc_trim = process_memory::trim_libc_heap();
        let mem_after_libc = process_memory::snapshot();
        let libc_path = format!("{prefix}-after-libc-trim-vmas.tsv");
        let libc_ranges = manager.reserved_span_ranges()?;
        let libc_vmas = vma_snapshot::write_snapshot(&libc_path, "after_libc_trim", &libc_ranges)?;
        let cycle_vma_delta = if let Some(previous) = previous_vma_path.as_ref() {
            vma_snapshot::compare(previous, &libc_path)?
        } else {
            "vma_cycle_comparison=baseline_unavailable".to_owned()
        };
        let rss_growth = previous_post_purge
            .and_then(|p| Some(mem_after_libc.rss_kib?.saturating_sub(p.rss_kib?)));
        let pss_growth = previous_post_purge
            .and_then(|p| Some(mem_after_libc.pss_kib?.saturating_sub(p.pss_kib?)));
        let vmsize_growth = previous_post_purge
            .and_then(|p| Some(mem_after_libc.virtual_kib?.saturating_sub(p.virtual_kib?)));
        previous_post_purge = Some(mem_after_libc);
        previous_vma_path = Some(libc_path.clone());
        println!(
            "memory_cycle cycle={cycle} created={count} creation_ns={creation_ns} suspension_ns={suspension_ns} suspended={waiting} resumed={resumed} resume_ns={resume_ns} shutdown_ns={shutdown_ns} stacks_active_waiting={} stack_reserved_waiting={} stack_accessible_waiting={} memory_waiting={suspended_mem:?} vmas_waiting={waiting_vmas} memory_before_purge={mem_before:?} vmas_before_purge={before_vmas} active_before_purge={} reserved_before_purge={} free_slots_before_purge={} purged_spans={purged} purge_ns={purge_ns} memory_after_purge={mem_after_purge:?} vmas_after_purge={after_vmas} memory_after_libc_trim={mem_after_libc:?} vmas_after_libc_trim={libc_vmas} malloc_trim_released={libc_trim} {delta} {cycle_vma_delta} rss_growth_vs_previous_cycle_kib={rss_growth:?} pss_growth_vs_previous_cycle_kib={pss_growth:?} vmsize_growth_vs_previous_cycle_kib={vmsize_growth:?} elapsed_ns={}",
            suspended_metrics.active_stacks,
            suspended_metrics.reserved_virtual_bytes,
            suspended_metrics.accessible_virtual_bytes,
            before_purge.active_stacks,
            before_purge.reserved_virtual_bytes,
            before_purge.global_free_slots + before_purge.local_free_slots,
            started.elapsed().as_nanos()
        );
        if resumed != count
            || after_purge.active_stacks != 0
            || after_purge.reserved_virtual_bytes != 0
            || after_purge.accessible_virtual_bytes != 0
            || after_purge.global_free_slots != 0
            || after_purge.local_free_slots != 0
        {
            return Err(format!(
                "cycle {cycle}: stack allocator not fully purged: {after_purge:?}"
            )
            .into());
        }
    }
    println!("memory_audit result=success cycles={CYCLES} routines_per_cycle={count}");
    Ok(())
}
