//! Measures simultaneous live stackful continuations suspended in Waiting.
use std::error::Error;
use std::fs;
use std::time::Instant;

#[path = "support/stack_idle.rs"]
mod stack_idle;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata, WaitReason};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};

const DEFAULT_STACK_BYTES: usize = 64 * 1024;
const WORKERS: usize = 4;
const MAX_ROUTINES: usize = 1_000_000;
const DEFAULT_SCALES: &[usize] = &[1_000, 10_000, 50_000];

fn process_memory_kib() -> (Option<u64>, Option<u64>) {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return (None, None);
    };
    let mut rss = None;
    let mut virtual_size = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            rss = value.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(value) = line.strip_prefix("VmSize:") {
            virtual_size = value.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    (rss, virtual_size)
}

fn main() -> Result<(), Box<dyn Error>> {
    let scales = match std::env::var("RUST_GMP_SUSPENDED_ROUTINE_SCALES") {
        Ok(value) => value
            .split(',')
            .map(str::parse::<usize>)
            .collect::<Result<Vec<_>, _>>()?,
        Err(std::env::VarError::NotPresent) => DEFAULT_SCALES.to_vec(),
        Err(error) => return Err(Box::new(error)),
    };
    if scales.is_empty()
        || scales
            .iter()
            .any(|count| *count == 0 || *count > MAX_ROUTINES)
    {
        return Err(format!("each scale must be between 1 and {MAX_ROUTINES}").into());
    }
    let stack_bytes = std::env::var("RUST_GMP_SUSPENDED_STACK_BYTES")
        .map(|value| value.parse::<usize>())
        .unwrap_or(Ok(DEFAULT_STACK_BYTES))?;
    if stack_bytes == 0 {
        return Err("suspended stack size must be greater than zero".into());
    }

    println!(
        "stackful_suspension_scale arch={} os={} workers={WORKERS} stack_bytes={stack_bytes} scales={scales:?}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    for count in scales {
        let manager = GoInspiredStackManager::new(StackConfig::new(stack_bytes)?)?;
        let backend = StackBackend::GoInspired(manager.clone());
        let scheduler = Scheduler::new(
            WORKERS,
            count.saturating_add(8),
            count.saturating_add(8),
            count.saturating_add(8),
        )?;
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

        let suspend_started = Instant::now();
        let suspended_dispatches = scheduler.run_until_idle(count)?;
        let suspend_elapsed = suspend_started.elapsed();
        let waiting = routines
            .iter()
            .filter(|routine| {
                matches!(
                    routine.state(),
                    Ok(rust_gmp_runtime::routine::RoutineState::Waiting)
                )
            })
            .count();
        let retained = manager.metrics()?;
        let (rss_kib, vmsize_kib) = process_memory_kib();
        println!(
            "stackful_suspension_scale count={count} suspended={waiting} setup_and_suspend_ns={} ns_per_suspension={} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={} reserved_bytes_per_routine={} rss_kib={rss_kib:?} vmsize_kib={vmsize_kib:?} spans={} global_free_slots={} local_free_slots={}",
            suspend_elapsed.as_nanos(),
            suspend_elapsed.as_nanos() / count as u128,
            retained.active_stacks,
            retained.reserved_virtual_bytes,
            retained.accessible_virtual_bytes,
            retained.reserved_virtual_bytes / count as u64,
            retained.spans_created,
            retained.global_free_slots,
            retained.local_free_slots,
        );
        if suspended_dispatches != count
            || waiting != count
            || retained.active_stacks != count as u64
        {
            return Err(format!(
                "scale {count}: dispatches={suspended_dispatches}, waiting={waiting}, active_stacks={}",
                retained.active_stacks
            )
            .into());
        }

        let wake_started = Instant::now();
        for routine in &routines {
            routine.wake()?;
        }
        let resumed_dispatches = scheduler.run_until_idle(count)?;
        let wake_elapsed = wake_started.elapsed();
        for completion in completions {
            completion.join()?;
        }
        let machine_metrics = scheduler.metrics_snapshot()?;
        let machines_used = machine_metrics
            .dispatches_by_machine
            .iter()
            .filter(|dispatches| **dispatches > 0)
            .count();
        drop(routines);
        // Completion events are published before DispatchTask drops its final
        // Routine clone; wait for those worker-side lease drops before sampling.
        stack_idle::wait_for_no_active_stacks(&manager, "suspension scale")?;
        // Capture the idle allocator while worker-local caches still exist.
        let after_completion = manager.metrics()?;
        let (rss_completion_kib, vmsize_completion_kib) = process_memory_kib();
        scheduler.shutdown()?;
        // Worker TLS destructors and this thread's explicit flush apply the
        // configured warm-span retention policy before the pressure trim.
        let flushed_local_slots = backend.flush_current_thread_cache()?;
        // Drop the scheduler before attributing post-shutdown RSS to the stack
        // allocator: its bounded queues retain their capacity until Scheduler drops.
        drop(scheduler);
        let after_shutdown = manager.metrics()?;
        let (rss_after_shutdown_kib, vmsize_after_shutdown_kib) = process_memory_kib();
        let trim_started = Instant::now();
        let trimmed_spans = manager.trim()?;
        let trim_elapsed = trim_started.elapsed();
        let after_trim = manager.metrics()?;
        let (rss_trimmed_kib, vmsize_trimmed_kib) = process_memory_kib();
        let pressure_trimmed_spans = manager.trim_to_retained_spans(0)?;
        let after_pressure_trim = manager.metrics()?;
        let (rss_after_pressure_trim_kib, vmsize_after_pressure_trim_kib) = process_memory_kib();
        println!(
            "stackful_suspension_resume count={count} resumed_dispatches={resumed_dispatches} wake_and_resume_ns={} ns_per_wake_resume={} machines_used={} active_stacks_after_completion={} reserved_virtual_bytes_before_worker_teardown={} free_slots_before_worker_teardown={} rss_before_worker_teardown_kib={rss_completion_kib:?} vmsize_before_worker_teardown_kib={vmsize_completion_kib:?} flushed_local_slots={} active_stacks_after_shutdown={} reserved_virtual_bytes_after_worker_shutdown={} free_slots_after_worker_shutdown={} rss_after_worker_shutdown_kib={rss_after_shutdown_kib:?} vmsize_after_worker_shutdown_kib={vmsize_after_shutdown_kib:?} trimmed_spans={} trim_ns={} reserved_virtual_bytes_after_default_trim={} free_slots_after_default_trim={} rss_after_default_trim_kib={rss_trimmed_kib:?} vmsize_after_default_trim_kib={vmsize_trimmed_kib:?} pressure_trimmed_spans={} reserved_virtual_bytes_after_pressure_trim={} free_slots_after_pressure_trim={} rss_after_pressure_trim_kib={rss_after_pressure_trim_kib:?} vmsize_after_pressure_trim_kib={vmsize_after_pressure_trim_kib:?}",
            wake_elapsed.as_nanos(),
            wake_elapsed.as_nanos() / count as u128,
            machines_used,
            after_completion.active_stacks,
            after_completion.reserved_virtual_bytes,
            after_completion.global_free_slots + after_completion.local_free_slots,
            flushed_local_slots,
            after_shutdown.active_stacks,
            after_shutdown.reserved_virtual_bytes,
            after_shutdown.global_free_slots + after_shutdown.local_free_slots,
            trimmed_spans,
            trim_elapsed.as_nanos(),
            after_trim.reserved_virtual_bytes,
            after_trim.global_free_slots + after_trim.local_free_slots,
            pressure_trimmed_spans,
            after_pressure_trim.reserved_virtual_bytes,
            after_pressure_trim.global_free_slots + after_pressure_trim.local_free_slots,
        );
        if resumed_dispatches != count
            || after_completion.active_stacks != 0
            || after_shutdown.active_stacks != 0
            || after_trim.active_stacks != 0
            || after_pressure_trim.reserved_virtual_bytes != 0
            || after_pressure_trim.global_free_slots != 0
            || after_pressure_trim.local_free_slots != 0
        {
            return Err(format!(
                "scale {count}: incomplete resume, leaked active stack lease, or failed stack reclamation"
            )
            .into());
        }
    }
    Ok(())
}
