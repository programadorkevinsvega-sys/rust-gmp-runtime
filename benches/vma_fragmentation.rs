//! Measures real process VMA growth caused by Go-inspired stack activation.
//!
//! Run with `cargo bench --bench vma_fragmentation --features allocator-benchmark`.
//! Override cardinalities with RUST_GMP_VMA_SCALE_POINTS (comma-separated).

use std::error::Error;
use std::time::Instant;

use rust_gmp_runtime::stack::{GoInspiredOptions, GoInspiredStackManager, StackConfig};

const REPEATS: usize = 3;
const SLOT_COUNTS: [usize; 3] = [16, 64, 256];
const DEFAULT_CARDINALITIES: &str = "1000,10000,100000";

fn main() -> Result<(), Box<dyn Error>> {
    let cardinalities = std::env::var("RUST_GMP_VMA_SCALE_POINTS")
        .unwrap_or_else(|_| DEFAULT_CARDINALITIES.to_owned());
    let cardinalities = parse_cardinalities(&cardinalities)?;
    println!(
        "backend=GoInspired vma_benchmark,version=2,repeats={REPEATS},cardinalities={cardinalities:?},slot_counts={SLOT_COUNTS:?}"
    );
    for slots_per_span in SLOT_COUNTS {
        for &cardinality in &cardinalities {
            for repeat in 0..REPEATS {
                run_sample(slots_per_span, cardinality, repeat)?;
            }
        }
    }
    Ok(())
}

fn parse_cardinalities(value: &str) -> Result<Vec<usize>, Box<dyn Error>> {
    let mut values = Vec::new();
    for part in value.split(',') {
        let count = part.trim().parse::<usize>()?;
        if count == 0 {
            return Err("VMA benchmark cardinalities must be nonzero".into());
        }
        values.push(count);
    }
    if values.is_empty() {
        return Err("VMA benchmark requires at least one cardinality".into());
    }
    values.sort_unstable();
    values.dedup();
    Ok(values)
}

fn run_sample(
    slots_per_span: usize,
    cardinality: usize,
    repeat: usize,
) -> Result<(), Box<dyn Error>> {
    let config = StackConfig::new(8 * 1024)?;
    let options = GoInspiredOptions::default().with_slots_per_span(slots_per_span);
    let manager = GoInspiredStackManager::new_benchmarked(config, options)?;
    let mut stacks = Vec::new();
    stacks.try_reserve_exact(cardinality)?;
    let before = manager.vma_snapshot()?;
    let started = Instant::now();
    for _ in 0..cardinality {
        stacks.push(manager.allocate()?);
    }
    let allocation_elapsed = started.elapsed();
    let allocated = manager.vma_snapshot()?;
    let delta = allocated.current.saturating_sub(before.current);
    let expected = u64::try_from(cardinality)?.saturating_mul(2);
    let metrics = manager.metrics()?;
    let timing = manager.take_timing_snapshot();
    println!(
        "vma_sample backend=GoInspired slots_per_span={slots_per_span} stacks={cardinality} repeat={repeat} before={} after={} delta={} estimated_two_per_stack={} delta_per_stack={:.4} limit={} allocation_ms={:.3} spans={} mmap_calls={} mprotect_calls={} mmap_ns={} mprotect_ns={} lock_wait_ns={} lock_hold_ns={}",
        before.current,
        allocated.current,
        delta,
        expected,
        delta as f64 / cardinality as f64,
        allocated.limit,
        allocation_elapsed.as_secs_f64() * 1_000.0,
        metrics.spans_created,
        timing.mmap_calls,
        timing.mprotect_calls,
        timing.mmap_ns,
        timing.mprotect_ns,
        timing.lock_wait_ns,
        timing.lock_hold_ns,
    );
    drop(stacks);
    let released_spans = manager.release_empty_spans()?;
    let after_release = manager.vma_snapshot()?;
    let cleanup_timing = manager.take_timing_snapshot();
    println!(
        "vma_cleanup backend=GoInspired slots_per_span={slots_per_span} stacks={cardinality} repeat={repeat} released_spans={released_spans} before={} after={} delta={} munmap_calls={} munmap_ns={}",
        allocated.current,
        after_release.current,
        after_release.current as i128 - allocated.current as i128,
        cleanup_timing.munmap_calls,
        cleanup_timing.munmap_ns,
    );
    if manager.metrics()?.active_stacks != 0 {
        return Err("Go-inspired VMA benchmark left active stack leases after cleanup".into());
    }
    Ok(())
}
