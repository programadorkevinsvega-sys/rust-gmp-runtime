use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, TryLockError};

use crate::stack::StackLease;

use super::context_storage::RoutineContext;
use super::error::RoutineError;
use super::handle::RoutineInner;
use super::scheduling::{BlockingReason, RoutineSchedulingInfo};
use super::state::{RoutineCompletion, RoutineState};

#[derive(Debug)]
pub(super) struct RoutineLifecycle {
    state: RoutineState,
    completion: Option<RoutineCompletion>,
    scheduling: RoutineSchedulingInfo,
}

impl RoutineLifecycle {
    pub(super) fn new() -> Self {
        Self {
            state: RoutineState::Created,
            completion: None,
            scheduling: RoutineSchedulingInfo::default(),
        }
    }

    pub(super) fn state(&self) -> RoutineState {
        self.state
    }

    pub(super) fn completion(&self) -> Option<RoutineCompletion> {
        self.completion
    }

    pub(super) fn scheduling(&self) -> RoutineSchedulingInfo {
        self.scheduling
    }

    pub(super) fn transition(
        &mut self,
        requested: RoutineState,
        completion: Option<RoutineCompletion>,
        blocking_reason: Option<BlockingReason>,
    ) -> Result<(), RoutineError> {
        if !self.state.can_transition_to(requested) {
            return Err(RoutineError::InvalidTransition {
                current: self.state,
                requested,
            });
        }

        let mut scheduling = self.scheduling;
        scheduling.record_transition(self.state, requested, blocking_reason)?;
        self.state = requested;
        self.scheduling = scheduling;
        if requested == RoutineState::Dead {
            self.completion = completion;
        }
        Ok(())
    }

    pub(super) fn transition_from(
        &mut self,
        expected: RoutineState,
        requested: RoutineState,
        completion: Option<RoutineCompletion>,
        blocking_reason: Option<BlockingReason>,
    ) -> Result<(), RoutineError> {
        if self.state != expected {
            return Err(RoutineError::InvalidTransition {
                current: self.state,
                requested,
            });
        }
        self.transition(requested, completion, blocking_reason)
    }

    /// Applies a lifecycle transition and an external publication while the
    /// lifecycle lock remains held. If publication fails, restore the complete
    /// pre-transition snapshot before another worker can claim the routine.
    pub(super) fn transition_from_with_rollback<F>(
        &mut self,
        expected: RoutineState,
        requested: RoutineState,
        completion: Option<RoutineCompletion>,
        blocking_reason: Option<BlockingReason>,
        publish: F,
    ) -> Result<(), RoutineError>
    where
        F: FnOnce() -> Result<(), String>,
    {
        let previous_state = self.state;
        let previous_scheduling = self.scheduling;
        self.transition_from(expected, requested, completion, blocking_reason)?;
        if let Err(message) = publish() {
            self.state = previous_state;
            self.scheduling = previous_scheduling;
            return Err(RoutineError::ContextTransfer { message });
        }
        Ok(())
    }

    pub(super) fn abandon(&mut self) -> Result<(), RoutineError> {
        self.transition(RoutineState::Dead, Some(RoutineCompletion::Abandoned), None)
    }
}

/// RAII exclusion for the short interval in which a stackful context is
/// executing or transferring, including the lifecycle transition immediately
/// before the assembly switch and the saved-context update immediately after it.
pub(crate) struct ContextTransferGuard<'a> {
    active: &'a std::sync::atomic::AtomicBool,
}

impl Drop for ContextTransferGuard<'_> {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

impl RoutineInner {
    pub(crate) fn begin_context_transfer(&self) -> Result<ContextTransferGuard<'_>, RoutineError> {
        match self.context_transfer_active.compare_exchange(
            false,
            true,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => Ok(ContextTransferGuard {
                active: &self.context_transfer_active,
            }),
            Err(already_active) => {
                debug_assert!(already_active);
                Err(RoutineError::ContextUnavailableWhileRunning)
            }
        }
    }

    pub(super) fn lock_lifecycle(&self) -> Result<MutexGuard<'_, RoutineLifecycle>, RoutineError> {
        match self.lifecycle.lock() {
            Ok(lifecycle) => Ok(lifecycle),
            Err(error) => Err(RoutineError::StateLockPoisoned {
                message: error.to_string(),
            }),
        }
    }

    pub(super) fn lock_stack(&self) -> Result<MutexGuard<'_, StackLease>, RoutineError> {
        match self.stack.lock() {
            Ok(stack) => Ok(stack),
            Err(error) => Err(RoutineError::StackLockPoisoned {
                message: error.to_string(),
            }),
        }
    }

    pub(super) fn lock_context(&self) -> Result<MutexGuard<'_, RoutineContext>, RoutineError> {
        match self.context.lock() {
            Ok(context) => Ok(context),
            Err(error) => Err(RoutineError::ContextLockPoisoned {
                message: error.to_string(),
            }),
        }
    }

    pub(super) fn try_lock_context(&self) -> Result<MutexGuard<'_, RoutineContext>, RoutineError> {
        match self.context.try_lock() {
            Ok(context) => Ok(context),
            Err(TryLockError::WouldBlock) => Err(RoutineError::ContextUnavailableWhileRunning),
            Err(TryLockError::Poisoned(error)) => Err(RoutineError::ContextLockPoisoned {
                message: error.to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RoutineLifecycle;
    use crate::routine::{RoutineError, RoutineState};

    #[test]
    fn scheduling_counter_overflow_preserves_lifecycle_and_snapshot() {
        let mut lifecycle = RoutineLifecycle::new();
        lifecycle.scheduling.runnable_entries = u64::MAX;

        assert!(matches!(
            lifecycle.transition(RoutineState::Runnable, None, None),
            Err(RoutineError::SchedulingCounterOverflow)
        ));
        assert_eq!(lifecycle.state(), RoutineState::Created);
        assert_eq!(lifecycle.scheduling.runnable_entries, u64::MAX);
        assert_eq!(lifecycle.scheduling.runnable_since, None);
    }
}
