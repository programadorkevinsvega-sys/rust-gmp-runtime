use super::super::error::RoutineError;
use super::super::scheduling::{BlockingReason, WaitReason};
use super::super::state::RoutineState;
use super::ExecutionPermit;

impl ExecutionPermit {
    /// Suspends the currently executing stackful routine until it is awakened.
    ///
    /// Call from the routine's own stack, just like yield_current.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no active resumable context or the lifecycle
    /// cannot transition to Waiting.
    pub fn wait_current(reason: WaitReason) -> Result<(), RoutineError> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            crate::context::resumable::wait_current(context_wait_reason(reason))
                .map_err(RoutineError::from)
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            drop(reason);
            Err(RoutineError::UnsupportedContextArchitecture)
        }
    }

    /// Suspends the routine while a runtime-managed operation is pending.
    ///
    /// # Errors
    ///
    /// Returns an error if the lifecycle lock is poisoned or the routine is no
    /// longer running.
    pub fn wait(self) -> Result<(), RoutineError> {
        self.wait_for(WaitReason::Synchronization)
    }

    /// Suspends the routine and records the kind of event it awaits.
    ///
    /// # Errors
    ///
    /// Returns an error if the lifecycle lock is poisoned or the routine is no
    /// longer running.
    pub fn wait_for(mut self, reason: WaitReason) -> Result<(), RoutineError> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            match crate::context::resumable::wait_current(context_wait_reason(reason)) {
                Ok(()) => {
                    self.active = false;
                    Ok(())
                }
                Err(crate::context::ContextError::NoCurrentRoutine) => {
                    let blocking_reason = blocking_reason(reason);
                    self.transition(RoutineState::Waiting, None, Some(blocking_reason))
                }
                Err(error) => Err(RoutineError::from(error)),
            }
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            let blocking_reason = blocking_reason(reason);
            self.transition(RoutineState::Waiting, None, Some(blocking_reason))
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn context_wait_reason(reason: WaitReason) -> crate::context::resumable::ContextWaitReason {
    match reason {
        WaitReason::Synchronization => {
            crate::context::resumable::ContextWaitReason::Synchronization
        }
        WaitReason::Io => crate::context::resumable::ContextWaitReason::Io,
        WaitReason::Timer => crate::context::resumable::ContextWaitReason::Timer,
        WaitReason::External => crate::context::resumable::ContextWaitReason::External,
    }
}

fn blocking_reason(reason: WaitReason) -> BlockingReason {
    match reason {
        WaitReason::Synchronization => BlockingReason::Synchronization,
        WaitReason::Io => BlockingReason::Io,
        WaitReason::Timer => BlockingReason::Timer,
        WaitReason::External => BlockingReason::External,
    }
}
