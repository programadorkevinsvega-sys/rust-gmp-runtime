//! Counts process-wide Rust heap allocations for routine and WorkItem lifecycles.
//!
//! These counters cover GlobalAlloc requests handled by System. They do not count
//! mmap reservations as heap allocations; stack mapping counters are reported separately.

#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::error::Error;
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{Routine, RoutineMetadata};
use rust_gmp_runtime::stack::{GoInspiredStackMetrics, StackBackend, StackConfig, StackManager};

const SAMPLES: usize = 10;
const OPERATIONS: usize = 10_000;
const STACK_SIZE: usize = 32 * 1024;

struct CountingAllocator;

#[derive(Clone, Copy)]
struct Snapshot {
    allocations: u64,
    allocated_bytes: u64,
    deallocations: u64,
    freed_bytes: u64,
    reallocations: u64,
    live_bytes: u64,
}

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);
static DEALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static FREED_BYTES: AtomicU64 = AtomicU64::new(0);
static REALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record_alloc(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record_alloc(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record_free(layout.size());
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let resized = unsafe { System.realloc(pointer, layout, new_size) };
        if !resized.is_null() {
            REALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            if new_size >= layout.size() {
                let growth = (new_size - layout.size()) as u64;
                ALLOCATED_BYTES.fetch_add(growth, Ordering::Relaxed);
                LIVE_BYTES.fetch_add(growth, Ordering::Relaxed);
            } else {
                let shrink = (layout.size() - new_size) as u64;
                FREED_BYTES.fetch_add(shrink, Ordering::Relaxed);
                LIVE_BYTES.fetch_sub(shrink, Ordering::Relaxed);
            }
        }
        resized
    }
}

fn record_alloc(bytes: usize) {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    ALLOCATED_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    LIVE_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
}

fn record_free(bytes: usize) {
    DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    FREED_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    LIVE_BYTES.fetch_sub(bytes as u64, Ordering::Relaxed);
}

fn snapshot() -> Snapshot {
    Snapshot {
        allocations: ALLOCATIONS.load(Ordering::Relaxed),
        allocated_bytes: ALLOCATED_BYTES.load(Ordering::Relaxed),
        deallocations: DEALLOCATIONS.load(Ordering::Relaxed),
        freed_bytes: FREED_BYTES.load(Ordering::Relaxed),
        reallocations: REALLOCATIONS.load(Ordering::Relaxed),
        live_bytes: LIVE_BYTES.load(Ordering::Relaxed),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(STACK_SIZE)?)?;
    println!(
        "heap_allocations scope=process_global_allocator samples={SAMPLES} operations_per_sample={OPERATIONS} stack_bytes={STACK_SIZE} counts=alloc,dealloc,realloc,requested_bytes,freed_bytes,live_bytes rss=procfs stack_mapping_metrics=separate"
    );
    run_scenario("routine_create_discard_drop", &stacks, |stacks| {
        for _ in 0..OPERATIONS {
            let routine = Routine::new(stacks, RoutineMetadata::new())?;
            routine.discard()?;
            black_box(routine);
        }
        Ok(())
    })?;
    run_scenario("work_item_create_drop", &stacks, |stacks| {
        for _ in 0..OPERATIONS {
            let routine = Routine::new(stacks, RoutineMetadata::new())?;
            routine.publish()?;
            let mut item = WorkItem::new(routine, || {
                black_box(7_u64);
            });
            let completion = item
                .take_completion_handle()
                .ok_or("completion handle missing")?;
            black_box(&item);
            drop(item);
            drop(completion);
        }
        Ok(())
    })?;
    let final_metrics = production_metrics(&stacks)?;
    if final_metrics.active_stacks != 0 {
        return Err(format!(
            "heap allocation benchmark leaked stack leases: active_stacks={}",
            final_metrics.active_stacks
        )
        .into());
    }
    Ok(())
}

fn run_scenario(
    name: &str,
    stacks: &StackManager,
    mut operation: impl FnMut(&StackManager) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    for sample in 0..SAMPLES {
        let rss_before = process_rss_bytes();
        let stack_before = production_metrics(stacks)?;
        let before = snapshot();
        let started = Instant::now();
        operation(stacks)?;
        let elapsed_ns = started.elapsed().as_nanos();
        let after = snapshot();
        let stack_after = production_metrics(stacks)?;
        let rss_after = process_rss_bytes();
        let allocations = after.allocations.saturating_sub(before.allocations);
        let allocated_bytes = after.allocated_bytes.saturating_sub(before.allocated_bytes);
        let deallocations = after.deallocations.saturating_sub(before.deallocations);
        let freed_bytes = after.freed_bytes.saturating_sub(before.freed_bytes);
        let reallocations = after.reallocations.saturating_sub(before.reallocations);
        let live_delta = after.live_bytes as i128 - before.live_bytes as i128;
        let stack_allocations = stack_after
            .allocations
            .saturating_sub(stack_before.allocations);
        let stack_releases = stack_after.releases.saturating_sub(stack_before.releases);
        if stack_allocations != OPERATIONS as u64 || stack_releases != stack_allocations {
            return Err(format!(
                "{name} sample {sample}: stack allocations={stack_allocations}, releases={stack_releases}",
            )
            .into());
        }
        println!(
            "heap_alloc sample={sample} scenario={name} operations={OPERATIONS} elapsed_ns={elapsed_ns} allocations={allocations} allocated_bytes={allocated_bytes} deallocations={deallocations} freed_bytes={freed_bytes} reallocations={reallocations} live_bytes_delta={live_delta} rss_before_bytes={} rss_after_bytes={} stack_allocations={stack_allocations} stack_releases={stack_releases} stack_reserved_bytes_after={}",
            rss_before.unwrap_or(0),
            rss_after.unwrap_or(0),
            stack_after.reserved_virtual_bytes
        );
    }
    Ok(())
}

fn process_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kib = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(kib.saturating_mul(1024))
}

fn production_metrics(stacks: &StackManager) -> Result<GoInspiredStackMetrics, Box<dyn Error>> {
    let backend = stacks.production_backend()?;
    match backend {
        StackBackend::GoInspired(manager) => Ok(manager.metrics()?),
        StackBackend::Fixed(_) => Err("expected Go-inspired production backend".into()),
    }
}
