//! Measures Go-inspired stack allocation and release across increasing cardinalities.

use std::error::Error;
use std::time::{Duration, Instant};

use rust_gmp_runtime::stack::{GoInspiredStackManager, StackConfig};

const SAMPLE_COUNT: usize = 10;
const SCALE_POINTS: [usize; 5] = [1_000, 10_000, 100_000, 500_000, 1_000_000];
const STACK_SIZE: usize = 8 * 1024;
const RUN_FLAG: &str = "RUST_GMP_RUN_SCALE";

fn main() -> Result<(), Box<dyn Error>> {
    if std::env::var_os(RUN_FLAG).is_none() {
        println!("scale benchmark skipped; set {RUN_FLAG}=1 to run it explicitly");
        return Ok(());
    }

    let manager = GoInspiredStackManager::new(StackConfig::new(STACK_SIZE)?)?;
    let mut cache = manager.processor_cache()?;
    let warmup = allocate_batch(&manager, &mut cache, 64)?;
    release_batch(warmup, &mut cache)?;
    println!("go-inspired scale warmup stacks=64");
    for stack_count in SCALE_POINTS {
        measure_count(&manager, &mut cache, stack_count)?;
    }
    Ok(())
}

fn measure_count(
    manager: &GoInspiredStackManager,
    cache: &mut rust_gmp_runtime::stack::ProcessorStackCache,
    stack_count: usize,
) -> Result<(), Box<dyn Error>> {
    let mut allocation_samples = Vec::with_capacity(SAMPLE_COUNT);
    let mut release_samples = Vec::with_capacity(SAMPLE_COUNT);
    for sample in 0..SAMPLE_COUNT {
        let before = manager.metrics()?;
        let started = Instant::now();
        let stacks = match allocate_batch(manager, cache, stack_count) {
            Ok(stacks) => stacks,
            Err(error) => {
                let metrics = manager.metrics()?;
                println!(
                    "go-inspired scale allocation_failed stacks={stack_count} sample={sample} error={error} allocations={} failures={} reserved_bytes={} vmas={:?}",
                    metrics.allocations,
                    metrics.allocation_failures,
                    metrics.reserved_virtual_bytes,
                    metrics
                        .vma_snapshot
                        .as_ref()
                        .map(|snapshot| snapshot.current)
                );
                return Ok(());
            }
        };
        let allocation_time = started.elapsed();
        let active = manager.metrics()?;
        let release_started = Instant::now();
        release_batch(stacks, cache)?;
        let release_time = release_started.elapsed();
        let after = manager.metrics()?;
        allocation_samples.push(allocation_time);
        release_samples.push(release_time);
        println!(
            "go-inspired scale stacks={stack_count} sample={sample} allocate_ns={} release_ns={} allocations_delta={} releases_delta={} active={} cache_hits={} cache_misses={} refills={} reserved_active={} accessible_active={} reserved_after={} vmas_after={:?}",
            allocation_time.as_nanos(),
            release_time.as_nanos(),
            active.allocations.saturating_sub(before.allocations),
            after.releases.saturating_sub(before.releases),
            after.active_stacks,
            after.cache_hits,
            after.cache_misses,
            after.cache_refills,
            active.reserved_virtual_bytes,
            active.accessible_virtual_bytes,
            after.reserved_virtual_bytes,
            after.vma_snapshot.as_ref().map(|snapshot| snapshot.current)
        );
        if after.active_stacks != 0 {
            return Err(format!(
                "Go-inspired scale sample leaked leases: {} active",
                after.active_stacks
            )
            .into());
        }
    }
    report_samples("allocate", stack_count, &mut allocation_samples);
    report_samples("release", stack_count, &mut release_samples);
    Ok(())
}

fn allocate_batch(
    manager: &GoInspiredStackManager,
    cache: &mut rust_gmp_runtime::stack::ProcessorStackCache,
    stack_count: usize,
) -> Result<Vec<rust_gmp_runtime::stack::GoInspiredStack>, Box<dyn Error>> {
    let mut stacks = Vec::with_capacity(stack_count);
    for _ in 0..stack_count {
        stacks.push(manager.allocate_cached(cache)?);
    }
    Ok(stacks)
}

fn release_batch(
    mut stacks: Vec<rust_gmp_runtime::stack::GoInspiredStack>,
    cache: &mut rust_gmp_runtime::stack::ProcessorStackCache,
) -> Result<(), Box<dyn Error>> {
    for stack in &mut stacks {
        stack.release_to_cache(cache)?;
    }
    drop(stacks);
    Ok(())
}

fn report_samples(label: &str, stack_count: usize, samples: &mut [Duration]) {
    samples.sort_unstable();
    let median = median_nanoseconds(samples);
    let maximum = samples[samples.len() - 1].as_nanos();
    let minimum = samples[0].as_nanos();
    println!(
        "go-inspired scale summary operation={label} stacks={stack_count} samples={} median_ns={median} max_observed_ns={maximum} spread_ns={}",
        samples.len(),
        maximum - minimum
    );
}

fn median_nanoseconds(samples: &[Duration]) -> u128 {
    let middle = samples.len() / 2;
    if samples.len() % 2 == 0 {
        let lower = samples[middle - 1].as_nanos();
        let upper = samples[middle].as_nanos();
        lower / 2 + upper / 2 + (lower % 2 + upper % 2) / 2
    } else {
        samples[middle].as_nanos()
    }
}
