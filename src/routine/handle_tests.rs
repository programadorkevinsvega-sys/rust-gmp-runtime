use std::error::Error;

use super::Routine;
use crate::routine::{RoutineError, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

#[test]
fn context_lock_poisoning_is_reported() -> Result<(), Box<dyn Error>> {
    let manager = StackManager::new(StackConfig::new(4096)?)?;
    let routine = Routine::new(&manager, RoutineMetadata::new())?;
    let poison_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _context_guard = match routine.inner.context.lock() {
            Ok(context) => context,
            Err(error) => std::panic::resume_unwind(Box::new(error.to_string())),
        };
        std::panic::resume_unwind(Box::new("poison context lock for regression test"));
    }));

    match poison_result {
        Err(payload) => drop(payload),
        Ok(()) => return Err("context lock was not poisoned".into()),
    }

    assert!(matches!(
        routine.context_info(),
        Err(RoutineError::ContextLockPoisoned { .. })
    ));
    let stack_bounds = routine.stack_bounds()?;
    assert!(stack_bounds.usable_start < stack_bounds.usable_end);
    Ok(())
}

#[test]
fn context_info_rejects_the_runnable_transition_window_until_transfer_finishes()
-> Result<(), Box<dyn Error>> {
    let manager = StackManager::new(StackConfig::new(4096)?)?;
    let routine = Routine::new(&manager, RoutineMetadata::new())?;
    routine.publish()?;
    let permit = routine.try_start()?;
    let transfer = routine.inner.begin_context_transfer()?;

    // Model the interval after the transfer hook has made the routine Runnable
    // but before the assembly switch has fully returned to the worker.
    permit.yield_to_scheduler()?;
    assert!(matches!(
        routine.context_info(),
        Err(RoutineError::ContextUnavailableWhileRunning)
    ));
    assert!(matches!(
        routine.run_once(|| {}),
        Err(crate::routine::RoutineRunError::Runtime(
            RoutineError::ContextUnavailableWhileRunning
        ))
    ));

    drop(transfer);
    assert!(routine.context_info().is_ok());
    Ok(())
}

#[test]
fn execution_permit_cannot_run_a_different_routine() -> Result<(), Box<dyn Error>> {
    use crate::routine::{RoutineCompletion, RoutineRunError, RoutineState};

    let manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let target = Routine::new(&manager, RoutineMetadata::new())?;
    let permit_owner = Routine::new(&manager, RoutineMetadata::new())?;
    target.publish()?;
    permit_owner.publish()?;
    let permit = permit_owner.try_start()?;

    let result = target.run_once_with_permit(
        Some(Box::new(|| {}) as Box<dyn FnOnce() + Send + std::panic::UnwindSafe>),
        permit,
    );

    assert!(matches!(
        result,
        Err(RoutineRunError::Runtime(
            RoutineError::ExecutionPermitMismatch
        ))
    ));
    assert_eq!(target.state()?, RoutineState::Runnable);
    assert_eq!(permit_owner.state()?, RoutineState::Dead);
    assert_eq!(
        permit_owner.completion()?,
        Some(RoutineCompletion::Abandoned)
    );
    Ok(())
}

#[test]
fn both_stack_backends_share_the_same_routine_execution_contract() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::stack::{GoInspiredOptions, StackBackend};

    let config = StackConfig::new(32 * 1024)?;
    let fixed = StackManager::new(config)?;
    let go_inspired = StackBackend::go_inspired_with_options(
        config,
        GoInspiredOptions::default().with_slots_per_span(8),
    )?;

    for backend in [StackBackend::fixed(fixed), go_inspired] {
        let routine = Routine::new_with_backend(&backend, RoutineMetadata::new())?;
        let bounds = routine.stack_bounds()?;
        assert!(bounds.guard_start < bounds.guard_end);
        assert_eq!(bounds.guard_end, bounds.usable_start);
        assert!(bounds.usable_start < bounds.usable_end);

        let executions = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&executions);
        routine.publish()?;
        routine.run_once(move || {
            observed.fetch_add(1, Ordering::SeqCst);
        })?;

        assert_eq!(executions.load(Ordering::SeqCst), 1);
        assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    }
    Ok(())
}

#[test]
fn failed_wake_publication_restores_waiting_state() -> Result<(), Box<dyn Error>> {
    use crate::routine::{WaitReason, WakeNotifier};
    use std::sync::Arc;

    let manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let routine = Routine::new(&manager, RoutineMetadata::new())?;
    routine.publish()?;
    routine.try_start()?.wait_for(WaitReason::External)?;

    routine.install_wake_notifier(Arc::new(WakeNotifier::new(|_| {
        Err("simulated scheduler publication failure".to_owned())
    })))?;

    let scheduling_before = routine.scheduling_info()?;
    assert!(routine.wake().is_err());
    assert_eq!(routine.state()?, crate::routine::RoutineState::Waiting);
    assert_eq!(routine.scheduling_info()?, scheduling_before);
    Ok(())
}
