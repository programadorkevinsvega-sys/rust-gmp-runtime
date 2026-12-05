use std::sync::Arc;

use super::error::RoutineError;
use super::handle::RoutineInner;
use super::id::RoutineId;
use super::lifecycle::RoutineLifecycle;
use super::scheduling::{BlockingReason, WaitReason};
use super::state::{RoutineCompletion, RoutineState};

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
    pub fn yield_current() -> Result<(), RoutineError> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        { crate::context::resumable::yield_current().map_err(RoutineError::from) }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        { Err(RoutineError::UnsupportedContextArchitecture) }
    }

    /// Yields the routine back to Runnable. Outside a resumable context this
    /// preserves the lifecycle-only behavior used by scheduler bookkeeping.
    pub fn yield_to_scheduler(self) -> Result<(), RoutineError> {
        self.transition(RoutineState::Runnable, None, None)
    }

    /// Creates the opaque suspension hook used during this worker-owned resume.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub(crate) fn context_transfer_control(&mut self) -> crate::context::resumable::TransferControl {
        crate::context::resumable::TransferControl::new(
            (self as *mut Self).cast(),
            Self::suspend_from_context,
        )
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[allow(unsafe_code)]
    unsafe fn suspend_from_context(
        data: *mut (),
        suspension: crate::context::resumable::Suspension,
    ) -> Result<(), String> {
        // SAFETY: Context invokes the hook only while the worker permit is live.
        let permit = unsafe { data.cast::<Self>().as_mut() }
            .ok_or_else(|| "active execution permit is unavailable".to_owned())?;
        if !permit.active {
            return Err("execution permit has already been yielded".into());
        }
        let (next, blocking_reason) = match suspension {
            crate::context::resumable::Suspension::Yield => (RoutineState::Runnable, None),
            crate::context::resumable::Suspension::Wait(reason) => {
                let blocking = match reason {
                    crate::context::resumable::ContextWaitReason::Synchronization => BlockingReason::Synchronization,
                    crate::context::resumable::ContextWaitReason::Io => BlockingReason::Io,
                    crate::context::resumable::ContextWaitReason::Timer => BlockingReason::Timer,
                    crate::context::resumable::ContextWaitReason::External => BlockingReason::External,
                };
                (RoutineState::Waiting, Some(blocking))
            }
        };
        let mut lifecycle = permit.inner.lock_lifecycle().map_err(|error| error.to_string())?;
        lifecycle.transition_from(RoutineState::Running, next, None, blocking_reason)
            .map_err(|error| error.to_string())?;
        permit.active = false;
        Ok(())
    }

    /// Suspends the currently executing stackful routine until it is awakened.
    ///
    /// Call from the routine's own stack, just like yield_current.
    pub fn wait_current(reason: WaitReason) -> Result<(), RoutineError> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        { crate::context::resumable::wait_current(context_wait_reason(reason)).map_err(RoutineError::from) }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        { let _ = reason; Err(RoutineError::UnsupportedContextArchitecture) }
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn context_wait_reason(reason: WaitReason) -> crate::context::resumable::ContextWaitReason {
    match reason {
        WaitReason::Synchronization => crate::context::resumable::ContextWaitReason::Synchronization,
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
