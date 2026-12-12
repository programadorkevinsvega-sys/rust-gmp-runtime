use std::sync::Arc;

use super::error::RoutineError;
use super::handle::RoutineInner;
use super::id::RoutineId;
use super::lifecycle::RoutineLifecycle;
use super::scheduling::BlockingReason;
use super::state::{RoutineCompletion, RoutineState};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod transfer;
mod wait;

/// Exclusive capability to advance one routine from `Running`.
#[derive(Debug)]
pub struct ExecutionPermit {
    pub(super) inner: Arc<RoutineInner>,
    pub(super) active: bool,
}

impl ExecutionPermit {
    /// Returns whether this capability belongs to the supplied routine.
    pub(super) fn belongs_to(&self, routine: &Arc<RoutineInner>) -> bool {
        Arc::ptr_eq(&self.inner, routine)
    }

    /// Returns the identifier of the exclusively claimed routine.
    pub fn routine_id(&self) -> RoutineId {
        self.inner.id
    }

    /// Cooperatively yields the currently executing resumable routine.
    /// The active worker permit is transitioned before control is transferred.
    ///
    /// # Errors
    ///
    /// Returns an error when called outside a resumable context or when the
    /// routine lifecycle cannot transition to Runnable.
    pub fn yield_current() -> Result<(), RoutineError> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            crate::context::resumable::yield_current().map_err(RoutineError::from)
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            Err(RoutineError::UnsupportedContextArchitecture)
        }
    }

    /// Yields the routine back to Runnable. Outside a resumable context this
    /// preserves the lifecycle-only behavior used by scheduler bookkeeping.
    ///
    /// # Errors
    ///
    /// Returns an error if the lifecycle lock is poisoned or the routine is not Running.
    pub fn yield_to_scheduler(self) -> Result<(), RoutineError> {
        self.transition(RoutineState::Runnable, None, None)
    }

    /// Marks the routine as executing an explicitly managed blocking syscall.
    ///
    /// # Errors
    ///
    /// Returns an error if the lifecycle lock is poisoned or the routine is no
    /// longer running.
    pub fn begin_syscall(self) -> Result<(), RoutineError> {
        self.transition(
            RoutineState::Syscall,
            None,
            Some(BlockingReason::ManagedSyscall),
        )
    }

    /// Records normal completion and makes the routine terminal.
    ///
    /// # Errors
    ///
    /// Returns an error if the lifecycle lock is poisoned or the routine is no
    /// longer running.
    pub fn complete(self) -> Result<(), RoutineError> {
        self.finish(RoutineCompletion::Completed)
    }

    pub(crate) fn complete_after_panic(self) -> Result<(), RoutineError> {
        self.finish(RoutineCompletion::Panicked)
    }

    fn finish(self, completion: RoutineCompletion) -> Result<(), RoutineError> {
        self.transition(RoutineState::Dead, Some(completion), None)
    }

    fn transition(
        mut self,
        next: RoutineState,
        completion: Option<RoutineCompletion>,
        blocking_reason: Option<BlockingReason>,
    ) -> Result<(), RoutineError> {
        let mut lifecycle = self.inner.lock_lifecycle()?;
        lifecycle.transition_from(RoutineState::Running, next, completion, blocking_reason)?;
        self.active = false;
        Ok(())
    }
}

impl Drop for ExecutionPermit {
    fn drop(&mut self) {
        if !self.active {
            return;
        }

        match self.inner.lifecycle.lock() {
            Ok(mut lifecycle) => {
                if let Err(error) = lifecycle.abandon() {
                    abort_invalid_permit_drop(&self.inner.id, error);
                }
            }
            Err(error) => {
                abort_poisoned_permit_drop(&self.inner.id, error);
            }
        }
    }
}

fn abort_invalid_permit_drop(id: &RoutineId, error: RoutineError) -> ! {
    eprintln!(
        "fatal: could not safely abandon routine {}: {error}",
        id.get()
    );
    std::process::abort()
}

fn abort_poisoned_permit_drop(
    id: &RoutineId,
    error: std::sync::PoisonError<std::sync::MutexGuard<'_, RoutineLifecycle>>,
) -> ! {
    eprintln!(
        "fatal: routine {} lifecycle lock poisoned during permit drop: {error}",
        id.get()
    );
    std::process::abort()
}
