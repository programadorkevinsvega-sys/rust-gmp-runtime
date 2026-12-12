use super::{StackBackend, StackConfig};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::GoInspiredStackMetrics;
use std::error::Error;

fn metrics(backend: &StackBackend) -> Result<GoInspiredStackMetrics, Box<dyn Error>> {
    match backend {
        StackBackend::GoInspired(manager) => Ok(manager.metrics()?),
        StackBackend::Fixed(_) => Err("test requires Go-inspired backend".into()),
    }
}

#[test]
fn runtime_backend_uses_cached_allocate_and_release_on_one_worker() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024)?)?;

    for _ in 0..128 {
        let lease = backend.allocate()?;
        drop(lease);
    }

    let metrics = metrics(&backend)?;
    assert_eq!(metrics.allocations, 128);
    assert_eq!(metrics.releases, 128);
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.cache_misses, 1);
    assert_eq!(metrics.cache_hits, 127);
    Ok(())
}

#[test]
fn migrated_lease_returns_to_the_receiving_workers_cache() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024)?)?;
    let lease = backend.allocate()?;
    let worker_backend = backend.clone();

    std::thread::spawn(move || {
        drop(lease);
        let lease = worker_backend.allocate()?;
        drop(lease);
        Ok::<(), crate::stack::StackError>(())
    })
    .join()
    .map_err(|worker_panic| {
        drop(worker_panic);
        "worker panicked"
    })??;

    let metrics = metrics(&backend)?;
    assert_eq!(metrics.allocations, 2);
    assert_eq!(metrics.releases, 2);
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.cache_misses, 1);
    assert_eq!(metrics.cache_hits, 1);
    Ok(())
}

#[test]
fn concurrent_workers_keep_independent_caches_and_allow_migration() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024)?)?;
    let mut workers = Vec::new();
    for _ in 0..4 {
        let worker_backend = backend.clone();
        workers.push(std::thread::spawn(move || {
            for _ in 0..64 {
                let lease = worker_backend.allocate()?;
                drop(lease);
            }
            Ok::<(), crate::stack::StackError>(())
        }));
    }
    for worker in workers {
        worker.join().map_err(|worker_panic| {
            drop(worker_panic);
            "worker panicked"
        })??;
    }

    let metrics = metrics(&backend)?;
    assert_eq!(metrics.allocations, 256);
    assert_eq!(metrics.releases, 256);
    assert_eq!(metrics.active_stacks, 0);
    assert!(metrics.cache_hits >= 4 * 63);
    assert_eq!(metrics.cache_misses, 4);
    Ok(())
}

#[test]
fn explicit_current_thread_flush_returns_cached_slots_to_global_pool() -> Result<(), Box<dyn Error>>
{
    let backend = StackBackend::go_inspired(StackConfig::new(32 * 1024)?)?;
    let lease = backend.allocate()?;
    drop(lease);

    let flushed = backend.flush_current_thread_cache()?;
    assert!(flushed > 0);
    assert_eq!(backend.flush_current_thread_cache()?, 0);
    let metrics = metrics(&backend)?;
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.local_free_slots, 0);
    assert!(metrics.cache_releases >= u64::try_from(flushed)?);
    Ok(())
}

#[test]
fn production_factory_selects_go_inspired_and_keeps_fixed_selectable() -> Result<(), Box<dyn Error>>
{
    let production = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    assert!(matches!(&production, StackBackend::GoInspired(_)));
    let fixed_manager = crate::stack::StackManager::new(StackConfig::new(32 * 1024)?)?;
    let fixed = StackBackend::fixed(fixed_manager);
    assert!(matches!(fixed, StackBackend::Fixed(_)));
    let lease = production.allocate()?;
    drop(lease);
    if let StackBackend::GoInspired(manager) = &production {
        let metrics = manager.metrics()?;
        assert_eq!(metrics.allocations, 1);
        assert_eq!(metrics.releases, 1);
        assert_eq!(metrics.active_stacks, 0);
    }
    Ok(())
}

#[test]
fn routine_creation_is_go_inspired_only_and_rejects_fixed()
-> Result<(), Box<dyn Error>> {
    let manager = crate::stack::StackManager::new(StackConfig::new(32 * 1024)?)?;
    let manager_clone = manager.clone();
    let first = Routine::new(&manager, RoutineMetadata::new())?;
    drop(first);
    let second = Routine::new(&manager_clone, RoutineMetadata::new())?;
    drop(second);

    let production = manager.production_backend()?;
    let metrics = metrics(&production)?;
    assert_eq!(metrics.allocations, 2);
    assert_eq!(metrics.releases, 2);
    assert_eq!(metrics.active_stacks, 0);
    assert!(metrics.cache_hits >= 1);

    let fixed_manager = crate::stack::StackManager::new(StackConfig::new(32 * 1024)?)?;
    let fixed = StackBackend::fixed(fixed_manager.clone());
    assert!(matches!(
        Routine::new_with_backend(&fixed, RoutineMetadata::new()),
        Err(crate::routine::RoutineError::UnsupportedStackBackend)
    ));
    assert_eq!(fixed_manager.metrics()?.successful_allocations, 0);
    assert_eq!(fixed_manager.metrics()?.active_stacks, 0);
    Ok(())
}
