use std::error::Error;
use std::sync::Arc;
use std::thread;

use crate::routine::{Routine, RoutineMetadata, RoutineRunError, RoutineState};
use crate::stack::{GoInspiredOptions, StackBackend, StackConfig};

fn go_backend() -> Result<StackBackend, Box<dyn Error>> {
    Ok(StackBackend::go_inspired_with_options(
        StackConfig::new(32 * 1024)?,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?)
}

#[test]
fn go_inspired_finalizes_panicking_routines_and_releases_their_leases()
-> Result<(), Box<dyn Error>> {
    let go = go_backend()?;
    let routine = Routine::new_with_backend(&go, RoutineMetadata::new())?;
    routine.publish()?;
    let result =
        routine.run_once(|| std::panic::resume_unwind(Box::new("Go-inspired conformance panic")));
    assert!(matches!(result, Err(RoutineRunError::Panicked(_))));
    assert_eq!(routine.state()?, RoutineState::Dead);
    drop(routine);
    let manager = match go {
        StackBackend::GoInspired(manager) => manager,
    };
    assert_eq!(manager.metrics()?.active_stacks, 0);
    Ok(())
}

#[test]
fn go_inspired_supports_concurrent_independent_routine_ownership()
-> Result<(), Box<dyn Error>> {
    let backend = Arc::new(go_backend()?);
    let mut workers = Vec::new();
    for _ in 0..4 {
        let backend = Arc::clone(&backend);
        workers.push(thread::spawn(move || -> Result<(), String> {
            for _ in 0..32 {
                let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())
                    .map_err(|error| error.to_string())?;
                let bounds = routine.stack_bounds().map_err(|error| error.to_string())?;
                if bounds.usable_start >= bounds.usable_end {
                    return Err("Go-inspired returned invalid stack bounds".into());
                }
                drop(routine);
            }
            Ok(())
        }));
    }
    for worker in workers {
        worker.join().map_err(|panic_payload| {
            drop(panic_payload);
            std::io::Error::other("worker thread panicked")
        })?.map_err(std::io::Error::other)?;
    }
    let manager = match backend.as_ref() {
        StackBackend::GoInspired(manager) => manager,
    };
    assert_eq!(manager.metrics()?.active_stacks, 0);
    Ok(())
}

#[test]
fn routine_stack_migration_reuses_the_receiving_workers_go_cache()
-> Result<(), Box<dyn Error>> {
    let backend = go_backend()?;
    let manager = match &backend {
        StackBackend::GoInspired(manager) => manager.clone(),
    };
    let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
    let worker_backend = backend.clone();
    thread::spawn(move || -> Result<(), String> {
        drop(routine);
        let next = Routine::new_with_backend(&worker_backend, RoutineMetadata::new())
            .map_err(|error| error.to_string())?;
        drop(next);
        Ok(())
    }).join().map_err(|panic_payload| {
        drop(panic_payload);
        std::io::Error::other("worker thread panicked")
    })?.map_err(std::io::Error::other)?;

    let metrics = manager.metrics()?;
    assert_eq!(metrics.allocations, 2);
    assert_eq!(metrics.releases, 2);
    assert_eq!(metrics.active_stacks, 0);
    assert_eq!(metrics.cache_misses, 1);
    assert_eq!(metrics.cache_hits, 1);
    Ok(())
}

#[test]
fn production_constructor_creates_routines_on_go_inspired_backend()
-> Result<(), Box<dyn Error>> {
    let backend = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let StackBackend::GoInspired(manager) = &backend;
    let manager = manager.clone();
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
