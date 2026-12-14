use std::fs;
use std::time::Instant;

use crate::stack::{GoInspiredOptions, GoInspiredStackManager, StackConfig};

const HIGH_VMA_BASE_STACKS: usize = 400_000;
const HIGH_VMA_SAMPLE_STACKS: usize = 100_000;
const HIGH_VMA_SAMPLES: usize = 10;

use super::support::allocate_go_inspired;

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
