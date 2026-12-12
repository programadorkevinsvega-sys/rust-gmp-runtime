use super::*;
use std::error::Error;

#[test]
fn public_lease_layout_preserves_guard_and_page_aligned_usable_region() -> Result<(), Box<dyn Error>> {
    let manager = GoInspiredStackManager::new(StackConfig::new(5_000)?)?;
    let stack = manager.allocate()?;
    let bounds = stack.bounds();

    assert_eq!(bounds.guard_end, bounds.usable_start);
    assert_eq!(bounds.guard_end - bounds.guard_start, manager.page_size());
    assert_eq!(bounds.usable_end - bounds.usable_start, stack.usable_size());
    assert_eq!(stack.usable_size() % manager.page_size(), 0);
    assert_eq!(\n        stack.reserved_size(),\n        manager.page_size() + stack.usable_size()\n    );
    assert!(bounds.guard_start < bounds.usable_start);
    assert!(bounds.usable_start < bounds.usable_end);
    Ok(())
}

#[test]
fn invalid_go_inspired_dimensions_are_rejected_before_any_span_is_created() -> Result<(), Box<dyn Error>> {
    assert!(matches!(
        StackConfig::new(0),
        Err(StackError::InvalidSize { requested_bytes: 0 })
    ));

    for options in [
        GoInspiredOptions::default().with_cache_bytes(0),
        GoInspiredOptions::default().with_slots_per_span(0),
    ] {
        assert!(matches!(
            GoInspiredStackManager::with_options(StackConfig::new(8 * 1024)?, options),
            Err(StackError::InvalidSize { requested_bytes: 0 })
        ));
    }
    Ok(())
}

#[test]
fn releasing_to_a_foreign_worker_cache_falls_back_to_the_owning_global_pool() -> Result<(), Box<dyn Error>> {
    let owner = GoInspiredStackManager::with_options(
        StackConfig::new(8 * 1024)?,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?;
    let foreign = GoInspiredStackManager::with_options(
        StackConfig::new(8 * 1024)?,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?;
    let mut foreign_cache = foreign.processor_cache()?;

    let mut lease = owner.allocate()?;
    let original_address = lease.bounds().guard_start;
    lease.release_to_cache(&mut foreign_cache)?;
    assert_eq!(foreign_cache.len(), 0);

    let replacement = owner.allocate()?;
    assert_eq!(replacement.bounds().guard_start, original_address);
    let metrics = owner.metrics()?;
    assert_eq!(metrics.allocations, 2);
    assert_eq!(metrics.releases, 1);
    assert_eq!(metrics.active_stacks, 1);
    drop(replacement);
    assert_eq!(owner.metrics()?.active_stacks, 0);
    Ok(())
}

#[test]
fn allocation_failure_does_not_leave_a_live_or_accounted_stack() -> Result<(), Box<dyn Error>> {
    let manager = GoInspiredStackManager::with_options(
        StackConfig::new(8 * 1024)?.with_vma_safety_margin(u64::MAX),
        GoInspiredOptions::default().with_slots_per_span(8),
    )?;

    assert!(matches!(
        manager.allocate(),
        Err(StackError::VmaPreflightRejected { .. })
    ));
    let metrics = manager.metrics()?;
    assert_eq!(metrics.allocations, 0);
    assert_eq!(metrics.releases, 0);
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.spans_created, 0);
    assert_eq!(metrics.reserved_virtual_bytes, 0);
    assert_eq!(metrics.allocation_failures, 1);
    Ok(())
}
