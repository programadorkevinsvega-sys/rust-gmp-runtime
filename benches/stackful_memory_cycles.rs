//! Three independent production stackful lifecycle cycles with per-VMA snapshots.
use std::error::Error;
use std::sync::mpsc;
use std::time::{Duration, Instant};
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
        for index in 0..count {
            if index > 0 && index % 100_000 == 0 {
                eprintln!(
                    "memory_audit progress cycle={cycle} stage=creation created={index} target={count}"
                );
            }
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
        eprintln!(
            "memory_audit progress cycle={cycle} stage=creation-complete created={count} creation_ns={creation_ns}"
        );
        let suspension_started = Instant::now();
        eprintln!(
            "memory_audit progress cycle={cycle} stage=suspend-dispatch-start target={count}"
        );
        let suspended = run_dispatch_with_watchdog(&scheduler, count, "suspend")?;
        eprintln!(
            "memory_audit progress cycle={cycle} stage=suspend-dispatch-complete dispatched={suspended}"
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
        let suspended_mem = process_memory::snapshot();
        let prefix = format!("f6-memory-cycle-{cycle}");
        let waiting_path = format!("{prefix}-waiting-vmas.tsv");
        let waiting_ranges = manager.reserved_span_ranges()?;
        if waiting_ranges.is_empty() {
            return Err("active suspended routines have no Go-inspired span ranges".into());
        }
        let waiting_vmas = vma_snapshot::write_snapshot(&waiting_path, "waiting", &waiting_ranges)?;
        if suspended != count || waiting != count || suspended_metrics.active_stacks != count as u64
        {
            return Err(format!("cycle {cycle}: expected {count} Waiting; dispatches={suspended}, waiting={waiting}, active={}",suspended_metrics.active_stacks).into());
        }
        let resume_started = Instant::now();
        eprintln!("memory_audit progress cycle={cycle} stage=wake-start routines={count}");
        for r in &routines {
            r.wake()?;
        }
        eprintln!(
            "memory_audit progress cycle={cycle} stage=resume-dispatch-start target={count}"
        );
        let resumed = run_dispatch_with_watchdog(&scheduler, count, "resume")?;
        eprintln!(
            "memory_audit progress cycle={cycle} stage=resume-dispatch-complete dispatched={resumed}"
        );
        eprintln!(
            "memory_audit progress cycle={cycle} stage=completion-join-start routines={count}"
        );
        for c in completions {
            c.join()?;
        }
        eprintln!("memory_audit progress cycle={cycle} stage=completion-join-complete");
        drop(routines);
        let resume_ns = resume_started.elapsed().as_nanos();
        stack_idle::wait_for_no_active_stacks(&manager, "memory audit")?;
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
        let before_vmas =
            vma_snapshot::write_snapshot(&before_path, "before_purge", &before_ranges)?;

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
        let rss_growth = previous_post_purge
            .and_then(|p| Some(mem_after_libc.rss_kib?.saturating_sub(p.rss_kib?)));
        let pss_growth = previous_post_purge
            .and_then(|p| Some(mem_after_libc.pss_kib?.saturating_sub(p.pss_kib?)));
        let vmsize_growth = previous_post_purge
            .and_then(|p| Some(mem_after_libc.virtual_kib?.saturating_sub(p.virtual_kib?)));
        previous_post_purge = Some(mem_after_libc);
        previous_vma_path = Some(libc_path.clone());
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
    }
    println!("memory_audit result=success cycles={CYCLES} routines_per_cycle={count}");
    Ok(())
}

fn run_dispatch_with_watchdog(
    scheduler: &Scheduler,
    task_count: usize,
    stage: &'static str,
) -> Result<usize, Box<dyn Error>> {
    std::thread::scope(|scope| {
        let (stop_sender, stop_receiver) = mpsc::channel();
        let monitor = scope.spawn(move || {
            let started = Instant::now();
            loop {
                match stop_receiver.recv_timeout(Duration::from_secs(1)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                match scheduler.worker_snapshots() {
                    Ok(workers) => eprintln!(
                        "memory_audit watchdog stage={stage} elapsed_ms={} workers={:?}",
                        started.elapsed().as_millis(),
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
                    ),
                    Err(error) => {
                        eprintln!("memory_audit watchdog stage={stage} snapshot_error={error}")
                    }
                }
            }
        });
        let result = scheduler.run_until_idle(task_count);
        drop(stop_sender);
        monitor.join().map_err(|error| {
            std::io::Error::other(format!("memory watchdog panicked: {error:?}"))
        })?;
        result.map_err(|error| Box::new(error) as Box<dyn Error>)
    })
}
