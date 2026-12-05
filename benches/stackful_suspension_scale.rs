//! Measures simultaneous live stackful continuations suspended in Waiting.
use std::error::Error;
use std::fs;
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata, WaitReason};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};

const STACK_BYTES: usize = 64 * 1024;
const WORKERS: usize = 4;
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
    if scales.is_empty() || scales.iter().any(|count| *count == 0 || *count > 100_000) {
        return Err("each scale must be between 1 and 100000".into());
    }

    println!(
        "stackful_suspension_scale arch={} os={} workers={WORKERS} stack_bytes={STACK_BYTES} scales={scales:?}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    for count in scales {
        let manager = GoInspiredStackManager::new(StackConfig::new(STACK_BYTES)?)?;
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
        scheduler.shutdown()?;
        let after_shutdown = manager.metrics()?;
        let (rss_after_kib, vmsize_after_kib) = process_memory_kib();
        println!(
            "stackful_suspension_resume count={count} resumed_dispatches={resumed_dispatches} wake_and_resume_ns={} ns_per_wake_resume={} machines_used={} active_stacks_after_completion={} retained_virtual_bytes_after_completion={} retained_free_slots_after_completion={} rss_after_kib={rss_after_kib:?} vmsize_after_kib={vmsize_after_kib:?}",
            wake_elapsed.as_nanos(),
            wake_elapsed.as_nanos() / count as u128,
            machines_used,
            after_shutdown.active_stacks,
            after_shutdown.reserved_virtual_bytes,
            after_shutdown.global_free_slots + after_shutdown.local_free_slots,
        );
        if resumed_dispatches != count || after_shutdown.active_stacks != 0 {
            return Err(
                format!("scale {count}: incomplete resume or leaked active stack lease").into(),
            );
        }
    }
    Ok(())
}
