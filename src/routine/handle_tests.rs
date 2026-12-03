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
fn execution_permit_cannot_run_a_different_routine() -> Result<(), Box<dyn Error>> {
    use crate::routine::{RoutineCompletion, RoutineRunError, RoutineState};

    let manager = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let target = Routine::new(&manager, RoutineMetadata::new())?;
    let permit_owner = Routine::new(&manager, RoutineMetadata::new())?;
    target.publish()?;
    permit_owner.publish()?;
    let permit = permit_owner.try_start()?;

    let result = target.run_once_with_permit(|| {}, permit);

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
