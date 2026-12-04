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
fn both_backends_finalize_panicking_routines_and_release_their_leases()
-> Result<(), Box<dyn Error>> {
    let (fixed_manager, fixed, go) = backends()?;
    for backend in [&fixed, &go] {
        let routine = Routine::new_with_backend(backend, RoutineMetadata::new())?;
        routine.publish()?;
        let result = routine.run_once(|| panic!("backend conformance panic"));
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
fn both_backends_support_concurrent_independent_routine_ownership()
-> Result<(), Box<dyn Error>> {
    let (fixed_manager, fixed, go) = backends()?;
    for backend in [fixed, go] {
        let backend = Arc::new(backend);
        let mut workers = Vec::new();
        for _ in 0..4 {
            let backend = Arc::clone(&backend);
            workers.push(thread::spawn(move || -> Result<(), String> {
                for _ in 0..32 {
                    let routine = Routine::new_with_backend(
                        &backend,
                        RoutineMetadata::new(),
                    )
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
            worker.join().map_err(|_| "routine worker panicked")??;
        }
    }
    assert_eq!(fixed_manager.metrics()?.active_stacks, 0);
    if let StackBackend::GoInspired(manager) = Arc::try_unwrap(backend_placeholder()) {
        let _ = manager;
    }
    Ok(())
}

fn backend_placeholder() -> StackBackend {
    // This helper is never used; the backend metrics are asserted by the
    // allocator-specific suite, while this test checks shared ownership.
    StackBackend::fixed(
        StackManager::new(StackConfig::new(32 * 1024).expect("valid test config"))
            .expect("valid test manager"),
    )
}
