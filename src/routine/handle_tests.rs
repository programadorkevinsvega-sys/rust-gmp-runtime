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
fn fixed_stack_is_rejected_before_runtime_routine_allocation() -> Result<(), Box<dyn Error>> {
    use crate::stack::StackBackend;

    let fixed_manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let fixed = StackBackend::fixed(fixed_manager.clone());
    assert!(matches!(
        Routine::new_with_backend(&fixed, RoutineMetadata::new()),
        Err(RoutineError::UnsupportedStackBackend)
    ));
    assert_eq!(fixed_manager.metrics()?.successful_allocations, 0);
    assert_eq!(fixed_manager.metrics()?.active_stacks, 0);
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
