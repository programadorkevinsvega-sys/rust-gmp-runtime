use std::error::Error;
use std::sync::Arc;
use std::thread;

use crate::routine::{Routine, RoutineMetadata, RoutineRunError, RoutineState};
use crate::stack::{GoInspiredOptions, StackBackend, StackConfig, StackManager};

fn backends() -> Result<(StackManager, StackBackend, StackBackend), Box<dyn Error>> {
    let config = StackConfig::new(32 * 1024)?;
    let fixed_manager = StackManager::new(config)?;
    let fixed = StackBackend::fixed(fixed_manager.clone());
    let go = StackBackend::go_inspired_with_options(
        config,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?;
    Ok((fixed_manager, fixed, go))
}

#[test]
fn both_backends_finalize_panicking_routines_and_release_their_leases() -> Result<(), Box<dyn Error>>
{
    let (fixed_manager, fixed, go) = backends()?;
    for backend in [&fixed, &go] {
        let routine = Routine::new_with_backend(backend, RoutineMetadata::new())?;
        routine.publish()?;
        let result =
            routine.run_once(|| std::panic::resume_unwind(Box::new("backend conformance panic")));
        assert!(matches!(result, Err(RoutineRunError::Panicked(_))));
        assert_eq!(routine.state()?, RoutineState::Dead);
        drop(routine);
    }
    assert_eq!(fixed_manager.metrics()?.active_stacks, 0);
    if let StackBackend::GoInspired(manager) = go {
        assert_eq!(manager.metrics()?.active_stacks, 0);
    }
    Ok(())
}

#[test]
fn both_backends_support_concurrent_independent_routine_ownership() -> Result<(), Box<dyn Error>> {
    let (fixed_manager, fixed, go) = backends()?;
    let go_manager = match &go {
        StackBackend::GoInspired(manager) => Some(manager.clone()),
        StackBackend::Fixed(_) => None,
    };
    for backend in [fixed, go] {
        let backend = Arc::new(backend);
        let mut workers = Vec::new();
        for _ in 0..4 {
            let backend = Arc::clone(&backend);
            workers.push(thread::spawn(move || -> Result<(), String> {
                for _ in 0..32 {
                    let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())
                        .map_err(|error| error.to_string())?;
                    let bounds = routine.stack_bounds().map_err(|error| error.to_string())?;
                    if bounds.usable_start >= bounds.usable_end {
                        return Err("backend returned invalid stack bounds".into());
                    }
                    drop(routine);
                }
                Ok(())
            }));
        }
        for worker in workers {
            let result = worker
                .join()
                .map_err(|panic_payload| {
                    let _ = panic_payload;
                    std::io::Error::other("worker thread panicked")
                })?;
            result.map_err(std::io::Error::other)?;
        }
    }
    assert_eq!(fixed_manager.metrics()?.active_stacks, 0);
    if let Some(manager) = go_manager {
        assert_eq!(manager.metrics()?.active_stacks, 0);
    }
    Ok(())
}

#[test]
fn routine_stack_migration_reuses_the_receiving_workers_go_cache() -> Result<(), Box<dyn Error>> {
    let config = StackConfig::new(32 * 1024)?;
    let backend = StackBackend::go_inspired_with_options(
        config,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?;
    let manager = match &backend {
        StackBackend::GoInspired(manager) => manager.clone(),
        StackBackend::Fixed(_) => return Err("expected Go-inspired backend".into()),
    };

    // The routine is allocated on this thread, then its final owner is moved
    // to another worker. Drop must recycle the lease into the receiving
    // worker's local cache, where the next routine allocation can hit it.
    let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    let worker_backend = backend.clone();
    thread::spawn(move || -> Result<(), String> {
        drop(routine);
        let next = Routine::new_with_backend(&worker_backend, RoutineMetadata::new())
            .map_err(|error| error.to_string())?;
        drop(next);
        Ok(())
    })
    .join()
    .map_err(|panic_payload| {
        let _ = panic_payload;
        std::io::Error::other("worker thread panicked")
    })?
    .map_err(std::io::Error::other)?;

    let metrics = manager.metrics()?;
    assert_eq!(metrics.allocations, 2);
    assert_eq!(metrics.releases, 2);
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.cache_misses, 1);
    assert_eq!(metrics.cache_hits, 1);
    Ok(())
}

#[test]
fn production_constructor_creates_routines_on_go_inspired_backend() -> Result<(), Box<dyn Error>> {
    let backend = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let manager = match &backend {
        StackBackend::GoInspired(manager) => manager.clone(),
        StackBackend::Fixed(_) => return Err("production factory selected Fixed".into()),
    };

    for _ in 0..2 {
        let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
        drop(routine);
    }

    let metrics = manager.metrics()?;
    assert_eq!(metrics.allocations, 2);
    assert_eq!(metrics.releases, 2);
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.cache_misses, 1);
    assert_eq!(metrics.cache_hits, 1);
    Ok(())
}
