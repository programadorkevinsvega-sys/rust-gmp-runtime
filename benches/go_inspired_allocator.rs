//! Direct concurrent throughput audit of the Go-inspired production stack cache.
//!
//! The live-cardinality phase exercises allocation/release pressure; the
//! steady-state phase exercises local-cache hits using allocate_cached and
//! release_to_cache. No Fixed or legacy allocator is constructed.

use std::error::Error;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use rust_gmp_runtime::stack::{GoInspiredOptions, GoInspiredStackManager, StackConfig};

const WORKERS: usize = 4;
const SAMPLES: usize = 3;
const CARDINALITIES: [usize; 5] = [1_000, 10_000, 100_000, 500_000, 1_000_000];
const STACK_BYTES: usize = 16 * 1024;

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let manager = Arc::new(GoInspiredStackManager::with_options(
        StackConfig::new(STACK_BYTES)?,
        GoInspiredOptions::default().with_slots_per_span(1_024),
    )?);

    println!(
        "go_inspired_allocator backend=GoInspired workers={WORKERS} samples={SAMPLES} cardinalities={CARDINALITIES:?} stack_bytes={STACK_BYTES} operations=allocate_cached,release_to_cache"
    );

    for cardinality in CARDINALITIES {
        let per_worker = cardinality / WORKERS;
        let mut allocation_samples = Vec::with_capacity(SAMPLES);
        let mut release_samples = Vec::with_capacity(SAMPLES);
        let mut cache_cycle_samples = Vec::with_capacity(SAMPLES);
        let mut wall_samples = Vec::with_capacity(SAMPLES);

        for sample in 0..SAMPLES {
            let before = manager.metrics()?;
            let barrier = Arc::new(Barrier::new(WORKERS + 1));
            let mut workers = Vec::with_capacity(WORKERS);

            for _ in 0..WORKERS {
                let manager = Arc::clone(&manager);
                let barrier = Arc::clone(&barrier);
                workers.push(thread::spawn(
                    move || -> Result<(Duration, Duration, Duration), Box<dyn Error + Send + Sync>> {
                        let mut cache = manager.processor_cache()?;
                        let mut leases = Vec::with_capacity(per_worker);
                        barrier.wait();

                        let allocation_started = Instant::now();
                        for _ in 0..per_worker {
                            leases.push(manager.allocate_cached(&mut cache)?);
                        }
                        let allocation_elapsed = allocation_started.elapsed();

                        let release_started = Instant::now();
                        for mut lease in leases {
                            lease.release_to_cache(&mut cache)?;
                        }
                        let release_elapsed = release_started.elapsed();

                        let cache_cycle_started = Instant::now();
                        for _ in 0..per_worker {
                            let mut lease = manager.allocate_cached(&mut cache)?;
                            lease.release_to_cache(&mut cache)?;
                        }
                        let cache_cycle_elapsed = cache_cycle_started.elapsed();

                        cache.clear()?;
                        Ok((allocation_elapsed, release_elapsed, cache_cycle_elapsed))
                    },
                ));
            }

            let wall_started = Instant::now();
            barrier.wait();
            let mut allocation_ns = Vec::with_capacity(WORKERS);
            let mut release_ns = Vec::with_capacity(WORKERS);
            let mut cache_cycle_ns = Vec::with_capacity(WORKERS);
            for worker in workers {
                let (allocation, release, cache_cycle) = worker.join().map_err(|payload| {
                    format!("Go-inspired allocator worker panicked: {payload:?}")
                })??;
                allocation_ns.push(allocation.as_nanos());
                release_ns.push(release.as_nanos());
                cache_cycle_ns.push(cache_cycle.as_nanos());
            }
            let wall_elapsed = wall_started.elapsed();
            let after = manager.metrics()?;

            let allocations = after.allocations.saturating_sub(before.allocations);
            let releases = after.releases.saturating_sub(before.releases);
            let cache_hits = after.cache_hits.saturating_sub(before.cache_hits);
            let cache_misses = after.cache_misses.saturating_sub(before.cache_misses);
            let cache_refills = after.cache_refills.saturating_sub(before.cache_refills);
            let expected_operations = (cardinality * 2) as u64;

            if allocations != expected_operations
                || releases != expected_operations
                || after.active_stacks != 0
                || cache_hits < cardinality.saturating_sub(WORKERS) as u64
            {
                return Err(format!(
                    "Go-inspired allocator accounting/cache mismatch at cardinality={cardinality} sample={sample}: expected={expected_operations} allocations/releases, actual={allocations}/{releases}, cache_hits={cache_hits}, active={}",
                    after.active_stacks
                )
                .into());
            }

            let allocation_average = average_worker_duration(&allocation_ns);
            let release_average = average_worker_duration(&release_ns);
            let cache_cycle_average = average_worker_duration(&cache_cycle_ns);
            let allocation_ops_sec = rate(cardinality, allocation_average);
            let release_ops_sec = rate(cardinality, release_average);
            let cache_cycle_ops_sec = rate(cardinality, cache_cycle_average);
            let combined_ops_sec = rate(cardinality * 4, wall_elapsed);

            println!(
                "go_inspired_allocator_sample backend=GoInspired cardinality={cardinality} workers={WORKERS} sample={sample} allocations={allocations} releases={releases} allocation_ops_sec={allocation_ops_sec} release_ops_sec={release_ops_sec} cache_cycle_ops_sec={cache_cycle_ops_sec} combined_ops_sec={combined_ops_sec} wall_ns={} cache_hits={cache_hits} cache_misses={cache_misses} cache_refills={cache_refills} spans_created={} reserved_virtual_bytes={} active_stacks={}",
                wall_elapsed.as_nanos(),
                after.spans_created,
                after.reserved_virtual_bytes,
                after.active_stacks,
            );

            allocation_samples.push(allocation_average);
            release_samples.push(release_average);
            cache_cycle_samples.push(cache_cycle_average);
            wall_samples.push(wall_elapsed);
        }

        allocation_samples.sort_unstable();
        release_samples.sort_unstable();
        cache_cycle_samples.sort_unstable();
        wall_samples.sort_unstable();
        let median_wall = wall_samples[wall_samples.len() / 2];
        println!(
            "go_inspired_allocator_summary backend=GoInspired cardinality={cardinality} workers={WORKERS} samples={SAMPLES} allocation_p50_ns={} release_p50_ns={} cache_cycle_p50_ns={} wall_p50_ns={} combined_ops_sec={} active_stacks={}",
            allocation_samples[allocation_samples.len() / 2].as_nanos(),
            release_samples[release_samples.len() / 2].as_nanos(),
            cache_cycle_samples[cache_cycle_samples.len() / 2].as_nanos(),
            median_wall.as_nanos(),
            rate(cardinality * 4, median_wall),
            manager.metrics()?.active_stacks,
        );
    }

    Ok(())
}

fn average_worker_duration(samples: &[u128]) -> Duration {
    Duration::from_nanos((samples.iter().sum::<u128>() / WORKERS as u128) as u64)
}

fn rate(operations: usize, elapsed: Duration) -> u128 {
    (operations as u128).saturating_mul(1_000_000_000) / elapsed.as_nanos().max(1)
}
