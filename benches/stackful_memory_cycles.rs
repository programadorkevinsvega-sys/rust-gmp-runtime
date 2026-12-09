//! Repeats the full production stack lifecycle at one-million-routine scale.
use std::error::Error;
use std::time::Instant;
#[path = "support/process_memory.rs"]
mod process_memory;
#[path = "support/stack_idle.rs"]
mod stack_idle;
use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata, WaitReason};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{
    GoInspiredOptions, GoInspiredStackManager, StackBackend, StackConfig,
};
const DEFAULT_ROUTINES: usize = 1_000_000;
const CYCLES: usize = 3;
const WORKERS: usize = 4;
const POST_WARMUP_GROWTH_LIMIT_KIB: u64 = 1024;
fn main() -> Result<(), Box<dyn Error>> {
    let routines_per_cycle = std::env::var("RUST_GMP_MEMORY_CYCLE_ROUTINES")
        .map(|value| value.parse::<usize>())
        .unwrap_or(Ok(DEFAULT_ROUTINES))?;
    if routines_per_cycle == 0 {
        return Err("memory-cycle routine count must be greater than zero".into());
    }
    let stack_bytes = std::env::var("RUST_GMP_MEMORY_CYCLE_STACK_BYTES")
        .map(|value| value.parse::<usize>())
        .unwrap_or(Ok(16 * 1024))?;
    if stack_bytes == 0 {
        return Err("memory-cycle stack size must be greater than zero".into());
    }
    // Capture mmap, mprotect, and munmap calls and elapsed time in allocator snapshots.
    let manager = GoInspiredStackManager::new_benchmarked(
        StackConfig::new(stack_bytes)?,
        GoInspiredOptions::default(),
    )?;
    let backend = StackBackend::GoInspired(manager.clone());
    let baseline = process_memory::snapshot();
    println!(
        "stackful_memory_cycles backend=GoInspired cycles={CYCLES} routines_per_cycle={routines_per_cycle} requested_stack_bytes={stack_bytes} effective_stack_bytes={} workers={WORKERS} baseline={baseline:?}",
        manager.stack_size()
    );
    let mut previous_post_purge = baseline;
    for cycle in 1..=CYCLES {
        let cycle_started = Instant::now();
        let scheduler = Scheduler::new(
            WORKERS,
            routines_per_cycle.saturating_add(8),
            routines_per_cycle.saturating_add(8),
            routines_per_cycle.saturating_add(8),
        )?;
        let mut live_routines = Vec::with_capacity(routines_per_cycle);
        let mut completions = Vec::with_capacity(routines_per_cycle);
        for _ in 0..routines_per_cycle {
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
            live_routines.push(routine);
        }
        let suspended_dispatches = scheduler.run_until_idle(routines_per_cycle)?;
        let waiting = live_routines
            .iter()
            .filter(|routine| {
                matches!(
                    routine.state(),
                    Ok(rust_gmp_runtime::routine::RoutineState::Waiting)
                )
            })
            .count();
        let suspended_metrics = manager.metrics()?;
        let suspended_memory = process_memory::snapshot();
        if suspended_dispatches != routines_per_cycle
            || waiting != routines_per_cycle
            || suspended_metrics.active_stacks != routines_per_cycle as u64
        {
            return Err(format!(
                "cycle {cycle}: expected {routines_per_cycle} suspended stackful routines; dispatches={suspended_dispatches}, waiting={waiting}, active_stacks={}",
                suspended_metrics.active_stacks
            )
            .into());
        }
        for routine in &live_routines {
            routine.wake()?;
        }
        let resumed_dispatches = scheduler.run_until_idle(routines_per_cycle)?;
        for completion in completions {
            completion.join()?;
        }
        drop(live_routines);
        stack_idle::wait_for_no_active_stacks(&manager, "memory-cycle completion")?;
        scheduler.shutdown()?;
        drop(scheduler);
        // Worker TLS caches flush on worker exit; flush coordinator cache before purge.
        backend.flush_current_thread_cache()?;
        let before_purge = manager.metrics()?;
        let memory_before_purge = process_memory::snapshot();
        let purge_started = Instant::now();
        let purged_spans = manager.release_empty_spans()?;
        let purge_elapsed = purge_started.elapsed();
        let after_purge = manager.metrics()?;
        let libc_trim_released = process_memory::trim_libc_heap();
        let after_purge_memory = process_memory::snapshot();
        let mapping_summary = process_memory::mapping_summary();
        println!(
            "stack_allocator_component cycle={cycle} before_purge={before_purge:?} after_purge={after_purge:?}"
        );
        let rss_delta_kib = match (baseline.rss_kib, after_purge_memory.rss_kib) {
            (Some(base), Some(current)) => Some(current.saturating_sub(base)),
            _ => None,
        };
        let residual_bytes_per_routine =
            rss_delta_kib.map(|kib| kib.saturating_mul(1024) / routines_per_cycle as u64);
        let residual_rss_bytes_per_routine_exact =
            rss_delta_kib.map(|kib| (kib as f64 * 1024.0) / routines_per_cycle as f64);
        let post_purge_rss_growth_kib =
            growth(previous_post_purge.rss_kib, after_purge_memory.rss_kib);
        let post_purge_pss_growth_kib =
            growth(previous_post_purge.pss_kib, after_purge_memory.pss_kib);
        let post_purge_virtual_growth_kib = growth(
            previous_post_purge.virtual_kib,
            after_purge_memory.virtual_kib,
        );
        println!(
            "stackful_memory_cycle cycle={cycle} suspended={} resumed={} active_stacks_suspended={} reserved_virtual_bytes_suspended={} accessible_virtual_bytes_suspended={} global_free_slots_suspended={} local_free_slots_suspended={} active_stacks_before_purge={} reserved_virtual_bytes_before_purge={} free_slots_before_purge={} memory_suspended={suspended_memory:?} memory_before_purge={memory_before_purge:?} purged_spans={purged_spans} purge_ns={} libc_trim_released={libc_trim_released} active_stacks_after_purge={} reserved_virtual_bytes_after_purge={} accessible_virtual_bytes_after_purge={} global_free_slots_after_purge={} local_free_slots_after_purge={} memory_after_purge={after_purge_memory:?} mapping_summary_after_purge={mapping_summary} rss_delta_from_initial_kib={rss_delta_kib:?} residual_rss_bytes_per_routine_truncated={residual_bytes_per_routine:?} residual_rss_bytes_per_routine_exact={residual_rss_bytes_per_routine_exact:?} post_purge_rss_growth_kib={post_purge_rss_growth_kib:?} post_purge_pss_growth_kib={post_purge_pss_growth_kib:?} post_purge_virtual_growth_kib={post_purge_virtual_growth_kib:?} cycle_elapsed_ns={}",
            waiting,
            resumed_dispatches,
            suspended_metrics.active_stacks,
            suspended_metrics.reserved_virtual_bytes,
            suspended_metrics.accessible_virtual_bytes,
            suspended_metrics.global_free_slots,
            suspended_metrics.local_free_slots,
            before_purge.active_stacks,
            before_purge.reserved_virtual_bytes,
            before_purge.global_free_slots + before_purge.local_free_slots,
            purge_elapsed.as_nanos(),
            after_purge.active_stacks,
            after_purge.reserved_virtual_bytes,
            after_purge.accessible_virtual_bytes,
            after_purge.global_free_slots,
            after_purge.local_free_slots,
            cycle_started.elapsed().as_nanos(),
        );

        if resumed_dispatches != routines_per_cycle
            || after_purge.active_stacks != 0
            || after_purge.reserved_virtual_bytes != 0
            || after_purge.accessible_virtual_bytes != 0
            || after_purge.global_free_slots != 0
            || after_purge.local_free_slots != 0
        {
            return Err(format!(
                "cycle {cycle}: shutdown/purge invariant failed: active={}, reserved={}, accessible={}, global_free={}, local_free={}",
                after_purge.active_stacks,
                after_purge.reserved_virtual_bytes,
                after_purge.accessible_virtual_bytes,
                after_purge.global_free_slots,
                after_purge.local_free_slots
            )
            .into());
        }

        if cycle == CYCLES
            && [
                post_purge_rss_growth_kib,
                post_purge_pss_growth_kib,
                post_purge_virtual_growth_kib,
            ]
            .into_iter()
            .flatten()
            .any(|growth| growth > POST_WARMUP_GROWTH_LIMIT_KIB)
        {
            return Err(format!(
                "post-warmup process memory growth exceeded {POST_WARMUP_GROWTH_LIMIT_KIB} KiB: rss={post_purge_rss_growth_kib:?}, pss={post_purge_pss_growth_kib:?}, virtual={post_purge_virtual_growth_kib:?}"
            )
            .into());
        }

        previous_post_purge = after_purge_memory;
    }

    println!(
        "stackful_memory_cycles result=success cycles={CYCLES} routines_per_cycle={routines_per_cycle}"
    );
    Ok(())
}

fn growth(previous: Option<u64>, current: Option<u64>) -> Option<u64> {
    match (previous, current) {
        (Some(previous), Some(current)) => Some(current.saturating_sub(previous)),
        _ => None,
    }
}
