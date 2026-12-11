use std::error::Error;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Instant;

use super::config::StackConfig;
use super::vma::{parse_maps_count, read_vma_count, read_vma_snapshot};
use super::{GoInspiredStackManager, StackBackend, StackLease, VmaSnapshot};
use crate::platform::procfs::read_process_maps_contents;

const BASE_STACKS: usize = 400_000;
const SAMPLE_STACKS: usize = 100_000;
const SAMPLES: usize = 10;

#[test]
#[ignore = "manual high-VMA Go-inspired production backend comparison"]
fn high_vma_preflight_costs() -> Result<(), Box<dyn Error>> {
    let enabled = StackBackend::production(StackConfig::new(8 * 1024)?)?;
    let disabled = StackBackend::production(StackConfig::new(8 * 1024)?.without_vma_preflight())?;
    let base = allocate(&enabled, BASE_STACKS)?;
    let snapshot = vma_snapshot(&enabled)?;
    let required = u64::try_from((BASE_STACKS + SAMPLE_STACKS) * 2 + 1_024)?;
    if snapshot.remaining < required {
        return Err(format!(
            "Go-inspired high-VMA test needs {required} free VMAs; observed {} of {}",
            snapshot.remaining, snapshot.limit
        )
        .into());
    }
    println!(
        "backend=GoInspired vma_budget_required={required} vma_observed={} vma_limit={}",
        snapshot.current, snapshot.limit
    );
    let maps = read_process_maps_contents()?;
    println!(
        "vma_cost high_vma_observed={} lines_in_snapshot={}",
        read_vma_count()?,
        parse_maps_count(&maps)?
    );
    report("high_vma_read_maps", || {
        read_process_maps_contents()?;
        Ok(())
    })?;
    report("high_vma_parse_snapshot", || {
        parse_maps_count(&maps)?;
        Ok(())
    })?;
    report("high_vma_read_and_parse", || {
        read_vma_count()?;
        Ok(())
    })?;
    report("high_vma_full_snapshot", || {
        read_vma_snapshot()?;
        Ok(())
    })?;
    report_allocation_during_snapshot(&enabled)?;
    super::performance_tests::report_native_mapping_costs()?;

    for sample in 0..SAMPLES {
        let order = if sample % 2 == 0 {
            [("preflight", &enabled), ("disabled", &disabled)]
        } else {
            [("disabled", &disabled), ("preflight", &enabled)]
        };
        for (name, backend) in order {
            let start = Instant::now();
            let batch = allocate(backend, SAMPLE_STACKS)?;
            let elapsed = start.elapsed();
            println!(
                "vma_cost high_vma_allocator backend=GoInspired mode={name} sample={sample} stacks={SAMPLE_STACKS} total_ns={} ns_per_stack={}",
                elapsed.as_nanos(),
                elapsed.as_nanos() / SAMPLE_STACKS as u128
            );
            drop(batch);
            vma_snapshot(backend)?;
        }
    }
    drop(base);
    enabled.flush_current_thread_cache()?;
    disabled.flush_current_thread_cache()?;
    let enabled_allocations = u64::try_from(BASE_STACKS + SAMPLES * SAMPLE_STACKS + SAMPLES)?;
    let disabled_allocations = u64::try_from(SAMPLES * SAMPLE_STACKS)?;
    report_final_backend_metrics(&enabled, "preflight", enabled_allocations)?;
    report_final_backend_metrics(&disabled, "disabled", disabled_allocations)?;
    Ok(())
}

fn go_inspired_manager(backend: &StackBackend) -> Result<&GoInspiredStackManager, Box<dyn Error>> {
    match backend {
        StackBackend::GoInspired(manager) => Ok(manager),
        StackBackend::Fixed(_) => Err("test must use the Go-inspired production backend".into()),
    }
}

fn vma_snapshot(backend: &StackBackend) -> Result<VmaSnapshot, Box<dyn Error>> {
    Ok(go_inspired_manager(backend)?.vma_snapshot()?)
}

fn allocate(backend: &StackBackend, count: usize) -> Result<Vec<StackLease>, Box<dyn Error>> {
    let mut stacks = Vec::with_capacity(count);
    for _ in 0..count {
        stacks.push(backend.allocate()?);
    }
    Ok(stacks)
}

fn report_final_backend_metrics(
    backend: &StackBackend,
    mode: &str,
    expected_allocations: u64,
) -> Result<(), Box<dyn Error>> {
    let metrics = go_inspired_manager(backend)?.metrics()?;
    if metrics.allocations != expected_allocations
        || metrics.releases != expected_allocations
        || metrics.active_stacks != 0
        || metrics.cache_hits == 0
        || metrics.cache_misses == 0
        || metrics.cache_refills == 0
        || metrics.spans_created == 0
    {
        return Err(format!(
            "Go-inspired {mode} lifecycle/cache mismatch: alloc={}, release={}, active={}, hits={}, misses={}, refills={}, spans={}",
            metrics.allocations, metrics.releases, metrics.active_stacks,
            metrics.cache_hits, metrics.cache_misses, metrics.cache_refills, metrics.spans_created
        )
        .into());
    }
    println!(
        "vma_cost backend=GoInspired mode={mode} allocations={} releases={} cache_hits={} cache_misses={} cache_refills={} spans_created={} active_stacks={} reserved_virtual_bytes={} vma_current={}",
        metrics.allocations,
        metrics.releases,
        metrics.cache_hits,
        metrics.cache_misses,
        metrics.cache_refills,
        metrics.spans_created,
        metrics.active_stacks,
        metrics.reserved_virtual_bytes,
        metrics.vma_snapshot.map_or(0, |snapshot| snapshot.current)
    );
    Ok(())
}

fn report(
    label: &str,
    mut operation: impl FnMut() -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    for _ in 0..SAMPLES {
        operation()?;
    }
    let elapsed = start.elapsed();
    println!(
        "vma_cost operation={label} samples={SAMPLES} total_ns={} ns_per_sample={}",
        elapsed.as_nanos(),
        elapsed.as_nanos() / SAMPLES as u128
    );
    Ok(())
}

fn report_allocation_during_snapshot(backend: &StackBackend) -> Result<(), Box<dyn Error>> {
    let manager = go_inspired_manager(backend)?;
    for sample in 0..SAMPLES {
        let observer = (*manager).clone();
        let barrier = Arc::new(Barrier::new(2));
        let observed_barrier = Arc::clone(&barrier);
        let worker = thread::spawn(move || {
            observed_barrier.wait();
            let started = Instant::now();
            observer
                .vma_snapshot()
                .map(|snapshot| (started.elapsed().as_nanos(), snapshot.current))
        });
        barrier.wait();
        let started = Instant::now();
        let allocation = backend.allocate();
        let allocation_ns = started.elapsed().as_nanos();
        let (snapshot_ns, snapshot_vmas) = worker
            .join()
            .map_err(|payload| format!("snapshot worker panicked: {payload:?}"))??;
        drop(allocation?);
        println!(
            "vma_cost operation=go_inspired_allocation_during_snapshot sample={sample} snapshot_ns={snapshot_ns} allocation_ns={allocation_ns} snapshot_vmas={snapshot_vmas}"
        );
    }
    Ok(())
}
