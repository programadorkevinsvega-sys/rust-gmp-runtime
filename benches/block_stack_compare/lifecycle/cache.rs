use rust_gmp_runtime::stack::{GoInspiredStackManager, StackConfig};
use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

use super::super::common::env_usize;

/// Measures the Go-inspired worker-cache fast paths without page touching,
/// worker creation, allocator construction, or refill work inside timed regions.
pub(super) fn run_go_cache_microbenchmark(stack_bytes: usize) -> Result<(), Box<dyn Error>> {
    let cycles = super::super::common::env_usize("RUST_GMP_GO_CACHE_CYCLES", 1_000_000)?;
    let samples = env_usize("RUST_GMP_GO_CACHE_SAMPLES", 3)?;
    if cycles == 0 || samples == 0 {
        return Err("Go-inspired cache benchmark cycles and samples must be nonzero".into());
    }

    for sample in 0..samples {
        let manager = GoInspiredStackManager::new(StackConfig::new(stack_bytes)?)?;
        let mut cache = manager.processor_cache()?;
        cache.refill()?;
        let batch_capacity = cache.len();
        if batch_capacity == 0 {
            return Err("Go-inspired cache refill produced an empty cache".into());
        }

        // Reserve the lease buffer before timing. Each timed allocation phase
        // consumes only slots already present in the local cache; each timed
        // release phase returns those same leases to that cache.
        let mut leases = Vec::with_capacity(batch_capacity);
        let before = manager.metrics()?;
        let mut allocated = 0usize;
        let mut allocate_ns = 0u128;
        let mut release_ns = 0u128;

        while allocated < cycles {
            let batch = batch_capacity.min(cycles - allocated);
            leases.clear();

            let allocate_started = Instant::now();
            for _ in 0..batch {
                leases.push(manager.allocate_cached(&mut cache)?);
            }
            allocate_ns = allocate_ns.saturating_add(allocate_started.elapsed().as_nanos());

            let release_started = Instant::now();
            for mut stack in leases.drain(..) {
                stack.release_to_cache(&mut cache)?;
                black_box(stack);
            }
            release_ns = release_ns.saturating_add(release_started.elapsed().as_nanos());
            allocated += batch;
        }

        let after = manager.metrics()?;
        let allocation_rate = cycles as f64 / (allocate_ns as f64 / 1_000_000_000.0);
        let release_rate = cycles as f64 / (release_ns as f64 / 1_000_000_000.0);
        let round_trip_ns = allocate_ns.saturating_add(release_ns);
        let round_trip_rate = cycles as f64 / (round_trip_ns as f64 / 1_000_000_000.0);
        let round_trip_api_rate = (cycles as f64 * 2.0)
            / (round_trip_ns as f64 / 1_000_000_000.0);

        let allocation_delta = after.allocations.saturating_sub(before.allocations);
        let release_delta = after.releases.saturating_sub(before.releases);
        let cache_hit_delta = after.cache_hits.saturating_sub(before.cache_hits);
        let cache_miss_delta = after.cache_misses.saturating_sub(before.cache_misses);
        let refill_delta = after.cache_refills.saturating_sub(before.cache_refills);
        let active_after = after.active_stacks;
        let local_free_after = cache.len();

        println!(
            "go_cache_allocator_sample sample={sample} samples={samples} cycles={cycles} batch_capacity={batch_capacity} allocate_ns={allocate_ns} allocate_cached_ops_s={allocation_rate:.2} release_ns={release_ns} release_to_cache_ops_s={release_rate:.2} round_trip_ns={round_trip_ns} round_trip_cycles_s={round_trip_rate:.2} round_trip_api_ops_s={round_trip_api_rate:.2} allocation_delta={allocation_delta} release_delta={release_delta} cache_hit_delta={cache_hit_delta} cache_miss_delta={cache_miss_delta} refill_delta={refill_delta} active_after={active_after} local_free_after={local_free_after} instrumentation=off page_touching=off refill_in_timed_region=off"
        );

        if allocation_delta != cycles as u64
            || release_delta != cycles as u64
            || cache_hit_delta != cycles as u64
            || cache_miss_delta != 0
            || refill_delta != 0
            || active_after != 0
            || local_free_after != batch_capacity
        {
            return Err(format!(
                "Go-inspired cache benchmark accounting mismatch: cycles={cycles} allocation_delta={allocation_delta} release_delta={release_delta} hits={cache_hit_delta} misses={cache_miss_delta} refills={refill_delta} active={active_after} cache_len={local_free_after}/{batch_capacity}"
            )
            .into());
        }
        black_box(after);
    }
    Ok(())
}
