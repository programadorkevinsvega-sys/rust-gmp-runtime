use super::Admission;
use crate::stack::{
    GoInspiredOptions, GoInspiredStack, GoInspiredStackManager, StackConfig, StackError,
    VmaSnapshot,
};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn concurrent_go_inspired_snapshots_share_one_inflight_procfs_read()
-> Result<(), Box<dyn std::error::Error>> {
    const WAITERS: usize = 4;
    let admission = Arc::new(Admission::new(Some(0)));
    let reads = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let leader_admission = Arc::clone(&admission);
    let leader_reads = Arc::clone(&reads);
    let leader = thread::spawn(move || {
        leader_admission.snapshot_using(|| {
            leader_reads.fetch_add(1, Ordering::SeqCst);
            started_tx.send(()).map_err(channel_error)?;
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(channel_error)?;
            VmaSnapshot::from_counts(100, 10)
        })
    });
    started_rx.recv_timeout(Duration::from_secs(5))?;

    let mut waiters = Vec::new();
    for _ in 0..WAITERS {
        let admission = Arc::clone(&admission);
        let reads = Arc::clone(&reads);
        waiters.push(thread::spawn(move || {
            admission.snapshot_using(|| {
                reads.fetch_add(1, Ordering::SeqCst);
                VmaSnapshot::from_counts(100, 10)
            })
        }));
    }

    wait_for_waiters(&admission, WAITERS)?;
    release_tx.send(())?;
    let leader_snapshot = leader
        .join()
        .map_err(|panic| format!("snapshot leader panicked: {panic:?}"))??;
    for waiter in waiters {
        assert_eq!(
            waiter
                .join()
                .map_err(|panic| format!("snapshot waiter panicked: {panic:?}"))??,
            leader_snapshot
        );
    }

    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(admission.refresh_waiters_for_test(), 0);
    Ok(())
}

#[test]
fn failed_go_inspired_snapshot_refresh_wakes_waiters_and_allows_retry()
-> Result<(), Box<dyn std::error::Error>> {
    let admission = Arc::new(Admission::new(Some(0)));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let leader_admission = Arc::clone(&admission);
    let leader = thread::spawn(move || {
        leader_admission.snapshot_using(|| {
            started_tx.send(()).map_err(channel_error)?;
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(channel_error)?;
            Err(StackError::MalformedVmaMaps { line: 0 })
        })
    });
    started_rx.recv_timeout(Duration::from_secs(5))?;

    let waiter_admission = Arc::clone(&admission);
    let waiter = thread::spawn(move || {
        waiter_admission.snapshot_using(|| VmaSnapshot::from_counts(200, 20))
    });
    wait_for_waiters(&admission, 1)?;
    release_tx.send(())?;

    assert!(matches!(
        leader
            .join()
            .map_err(|panic| format!("snapshot leader panicked: {panic:?}"))?,
        Err(StackError::MalformedVmaMaps { line: 0 })
    ));
    let recovered = waiter
        .join()
        .map_err(|panic| format!("snapshot waiter panicked: {panic:?}"))??;
    assert_eq!(recovered.limit, 200);
    assert_eq!(recovered.current, 20);
    assert_eq!(admission.refresh_waiters_for_test(), 0);
    Ok(())
}

fn wait_for_waiters(
    admission: &Admission,
    expected: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while admission.refresh_waiters_for_test() != expected {
        if Instant::now() >= deadline {
            return Err(
                format!("timed out waiting for {expected} Go-inspired admission waiters").into(),
            );
        }
        thread::yield_now();
    }
    Ok(())
}

fn channel_error(error: impl std::fmt::Display) -> StackError {
    StackError::VmaProcfs {
        path: "Go-inspired admission test synchronization channel",
        source: std::io::Error::other(error.to_string()),
    }
}

const HIGH_VMA_BASE_STACKS: usize = 400_000;
const HIGH_VMA_SAMPLE_STACKS: usize = 100_000;
const HIGH_VMA_SAMPLES: usize = 10;
const VMA_COMPONENT_SAMPLES: usize = 10;
const VMA_COMPONENT_OPERATIONS: usize = 1_000;

#[test]
#[ignore = "controlled high-VMA comparison of the Go-inspired production allocator"]
fn high_vma_preflight_costs() -> Result<(), Box<dyn std::error::Error>> {
    let config = StackConfig::new(8 * 1024)?;
    let options = GoInspiredOptions::default();
    let enabled = GoInspiredStackManager::new_benchmarked(config, options)?;
    let disabled =
        GoInspiredStackManager::new_benchmarked(config.without_vma_preflight(), options)?;
    println!(
        "backend=GoInspired high_vma_preflight base_stacks={HIGH_VMA_BASE_STACKS} sample_stacks={HIGH_VMA_SAMPLE_STACKS} samples={HIGH_VMA_SAMPLES}"
    );

    let baseline = enabled.vma_snapshot()?;
    let base = allocate_go_inspired(&enabled, HIGH_VMA_BASE_STACKS)?;
    let after_base = enabled.vma_snapshot()?;
    let maps = fs::read_to_string("/proc/self/maps")?;
    let parsed_maps = crate::stack::vma::parse_maps_count(&maps)?;
    // Compare one parsed /proc snapshot with the manager's own snapshot.
    // A second independent /proc read can observe unrelated process mappings
    // created between reads (e.g. allocator/runtime metadata) and is not an
    // atomic consistency check. The manager-vs-parsed invariant remains exact.
    if parsed_maps != after_base.current {
        return Err(format!(
            "Go-inspired VMA snapshot mismatch: parsed={parsed_maps}, manager={}",
            after_base.current
        )
        .into());
    }
    let base_metrics = enabled.metrics()?;
    if base_metrics.active_stacks != HIGH_VMA_BASE_STACKS as u64 {
        return Err(format!(
            "Go-inspired base active-stack mismatch: expected={HIGH_VMA_BASE_STACKS}, actual={}",
            base_metrics.active_stacks
        )
        .into());
    }
    println!(
        "vma_cost backend=GoInspired high_vma_observed={} baseline={} delta={} estimated_two_per_stack={} parsed_lines={}",
        after_base.current,
        baseline.current,
        after_base.current.saturating_sub(baseline.current),
        (HIGH_VMA_BASE_STACKS as u64).saturating_mul(2),
        parsed_maps,
    );
    vma_report("high_vma_read_maps", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(fs::read_to_string("/proc/self/maps")?);
        Ok(())
    })?;
    vma_report("high_vma_parse_snapshot", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(crate::stack::vma::parse_maps_count(&maps)?);
        Ok(())
    })?;
    vma_report("high_vma_read_and_parse", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(crate::stack::vma::read_vma_count()?);
        Ok(())
    })?;
    vma_report("high_vma_full_snapshot", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(crate::stack::vma::read_vma_snapshot()?);
        Ok(())
    })?;

    for sample in 0..HIGH_VMA_SAMPLES {
        let order = if sample % 2 == 0 {
            [("preflight", &enabled), ("disabled", &disabled)]
        } else {
            [("disabled", &disabled), ("preflight", &enabled)]
        };
        for (name, manager) in order {
            let started = Instant::now();
            let batch = allocate_go_inspired(manager, HIGH_VMA_SAMPLE_STACKS)?;
            let elapsed = started.elapsed();
            let snapshot = manager.vma_snapshot()?;
            let expected_active = if name == "preflight" {
                (HIGH_VMA_BASE_STACKS + HIGH_VMA_SAMPLE_STACKS) as u64
            } else {
                HIGH_VMA_SAMPLE_STACKS as u64
            };
            let metrics = manager.metrics()?;
            if metrics.active_stacks != expected_active {
                return Err(format!(
                    "Go-inspired {name} active-stack mismatch: expected={expected_active}, actual={}",
                    metrics.active_stacks
                ).into());
            }
            println!(
                "vma_cost backend=GoInspired high_vma_allocator mode={name} sample={sample} stacks={HIGH_VMA_SAMPLE_STACKS} current_vmas={} total_ns={} ns_per_stack={} active_stacks={} reserved_virtual_bytes={}",
                snapshot.current,
                elapsed.as_nanos(),
                elapsed.as_nanos() / HIGH_VMA_SAMPLE_STACKS as u128,
                metrics.active_stacks,
                metrics.reserved_virtual_bytes,
            );
            drop(batch);
            let released = manager.release_empty_spans()?;
            let after_cleanup = manager.vma_snapshot()?;
            let post_cleanup = manager.metrics()?;
            let expected_after_cleanup = if name == "preflight" {
                HIGH_VMA_BASE_STACKS as u64
            } else {
                0
            };
            if post_cleanup.active_stacks != expected_after_cleanup {
                return Err(format!(
                    "Go-inspired {name} cleanup mismatch: expected={expected_after_cleanup}, actual={}",
                    post_cleanup.active_stacks
                ).into());
            }
            println!(
                "vma_cleanup backend=GoInspired mode={name} sample={sample} released_spans={released} before={} after={} active_stacks={}",
                snapshot.current, after_cleanup.current, post_cleanup.active_stacks,
            );
        }
    }

    drop(base);
    let released = enabled.release_empty_spans()?;
    let final_metrics = enabled.metrics()?;
    if final_metrics.active_stacks != 0
        || final_metrics.reserved_virtual_bytes != 0
        || final_metrics.accessible_virtual_bytes != 0
        || final_metrics.global_free_slots != 0
        || final_metrics.local_free_slots != 0
    {
        return Err(format!(
            "Go-inspired high-VMA cleanup leaked allocator state: {final_metrics:?}"
        )
        .into());
    }
    println!(
        "vma_cleanup backend=GoInspired final_released_spans={released} active_stacks={} reserved_virtual_bytes={} accessible_virtual_bytes={}",
        final_metrics.active_stacks,
        final_metrics.reserved_virtual_bytes,
        final_metrics.accessible_virtual_bytes,
    );
    Ok(())
}

#[test]
#[ignore = "controlled VMA admission component-cost comparison for Go-inspired production"]
fn vma_preflight_component_costs() -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "backend=GoInspired vma_preflight_component_costs samples={VMA_COMPONENT_SAMPLES} operations={VMA_COMPONENT_OPERATIONS}"
    );
    let maps = fs::read_to_string("/proc/self/maps")?;
    vma_report("procfs_read_maps", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(fs::read_to_string("/proc/self/maps")?);
        Ok(())
    })?;
    vma_report("parse_maps_snapshot", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(crate::stack::vma::parse_maps_count(&maps)?);
        Ok(())
    })?;
    vma_report("procfs_read_and_parse_maps", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(crate::stack::vma::read_vma_count()?);
        Ok(())
    })?;
    vma_report("read_full_vma_snapshot", VMA_COMPONENT_SAMPLES, || {
        std::hint::black_box(crate::stack::vma::read_vma_snapshot()?);
        Ok(())
    })?;

    let mut budget = crate::stack::admission::VmaAdmission::default();
    budget.observe(VmaSnapshot::from_counts(u64::MAX, 1)?, 0)?;
    vma_report(
        "budget_check",
        VMA_COMPONENT_SAMPLES * VMA_COMPONENT_OPERATIONS,
        || {
            std::hint::black_box(budget.check_cached(1, 1_024)?);
            Ok(())
        },
    )?;

    let mutex = Mutex::new(0_u64);
    vma_report(
        "admission_mutex_uncontended",
        VMA_COMPONENT_SAMPLES * VMA_COMPONENT_OPERATIONS,
        || {
            let mut count = mutex.lock().map_err(|error| error.to_string())?;
            *count = count.saturating_add(1);
            std::hint::black_box(*count);
            Ok(())
        },
    )?;
    std::hint::black_box(*mutex.lock().map_err(|error| error.to_string())?);
    report_contended_vma_mutex()?;
    report_go_inspired_allocator_modes()?;
    Ok(())
}

fn allocate_go_inspired(
    manager: &GoInspiredStackManager,
    count: usize,
) -> Result<Vec<GoInspiredStack>, Box<dyn std::error::Error>> {
    let mut stacks = Vec::new();
    stacks.try_reserve_exact(count)?;
    for _ in 0..count {
        stacks.push(manager.allocate()?);
    }
    Ok(stacks)
}

fn report_go_inspired_allocator_modes() -> Result<(), Box<dyn std::error::Error>> {
    let config = StackConfig::new(8 * 1024)?;
    report_go_inspired_allocator_mode("preflight", config)?;
    report_go_inspired_allocator_mode("disabled", config.without_vma_preflight())?;
    Ok(())
}

fn report_go_inspired_allocator_mode(
    name: &str,
    config: StackConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let manager = GoInspiredStackManager::new_benchmarked(config, GoInspiredOptions::default())?;
    let started = Instant::now();
    let stacks = allocate_go_inspired(&manager, VMA_COMPONENT_OPERATIONS)?;
    let allocation_elapsed = started.elapsed();
    drop(stacks);
    let released = manager.release_empty_spans()?;
    let metrics = manager.metrics()?;
    let timing = manager.take_timing_snapshot();
    if metrics.active_stacks != 0
        || metrics.reserved_virtual_bytes != 0
        || metrics.accessible_virtual_bytes != 0
        || metrics.global_free_slots != 0
        || metrics.local_free_slots != 0
    {
        return Err(
            format!("Go-inspired allocator cleanup mismatch for {name}: {metrics:?}").into(),
        );
    }
    if timing.mmap_calls == 0 || timing.mprotect_calls == 0 || timing.munmap_calls == 0 {
        return Err(
            format!("Go-inspired syscall timing counters missing for {name}: {timing:?}").into(),
        );
    }
    println!(
        "vma_cost backend=GoInspired allocator_mode={name} operations={VMA_COMPONENT_OPERATIONS} total_ns={} ns_per_stack={} released_spans={released} mmap_calls={} mprotect_calls={} munmap_calls={} mmap_ns={} mprotect_ns={} munmap_ns={} lock_wait_ns={} lock_hold_ns={}",
        allocation_elapsed.as_nanos(),
        allocation_elapsed.as_nanos() / VMA_COMPONENT_OPERATIONS as u128,
        timing.mmap_calls,
        timing.mprotect_calls,
        timing.munmap_calls,
        timing.mmap_ns,
        timing.mprotect_ns,
        timing.munmap_ns,
        timing.lock_wait_ns,
        timing.lock_hold_ns,
    );
    Ok(())
}

fn report_contended_vma_mutex() -> Result<(), Box<dyn std::error::Error>> {
    const WORKERS: usize = 8;
    const LOCKS_PER_WORKER: usize = 10_000;
    let counter = Arc::new(Mutex::new(0_u64));
    let barrier = Arc::new(Barrier::new(WORKERS));
    let started = Instant::now();
    let mut workers = Vec::new();
    workers.try_reserve_exact(WORKERS)?;
    for _ in 0..WORKERS {
        let counter = Arc::clone(&counter);
        let barrier = Arc::clone(&barrier);
        workers.push(thread::spawn(move || -> Result<(), String> {
            barrier.wait();
            for _ in 0..LOCKS_PER_WORKER {
                let mut value = counter.lock().map_err(|error| error.to_string())?;
                *value = value.saturating_add(1);
            }
            Ok(())
        }));
    }
    for worker in workers {
        match worker.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(error.into()),
            Err(error) => {
                return Err(
                    format!("Go-inspired VMA mutex benchmark worker panicked: {error:?}").into(),
                );
            }
        }
    }
    let elapsed = started.elapsed();
    let actual = *counter.lock().map_err(|error| error.to_string())?;
    let expected = (WORKERS * LOCKS_PER_WORKER) as u64;
    if actual != expected {
        return Err(format!(
            "VMA component mutex lost updates: expected={expected}, actual={actual}"
        )
        .into());
    }
    println!(
        "vma_cost backend=GoInspired operation=admission_mutex_contended_8_threads operations={expected} total_ns={} ns_per_operation={}",
        elapsed.as_nanos(),
        elapsed.as_nanos() / expected as u128,
    );
    Ok(())
}

fn vma_report(
    label: &str,
    count: usize,
    mut operation: impl FnMut() -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    for _ in 0..count {
        operation()?;
    }
    let elapsed = started.elapsed();
    println!(
        "vma_cost backend=GoInspired operation={label} samples={count} total_ns={} ns_per_sample={}",
        elapsed.as_nanos(),
        elapsed.as_nanos() / count as u128,
    );
    Ok(())
}
