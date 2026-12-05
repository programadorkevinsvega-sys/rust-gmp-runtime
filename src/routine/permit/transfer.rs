use super::super::scheduling::BlockingReason;
use super::super::state::RoutineState;
use super::ExecutionPermit;

impl ExecutionPermit {
    /// Creates the opaque suspension hook used during this worker-owned resume.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub(crate) fn context_transfer_control(
        &mut self,
    ) -> crate::context::resumable::TransferControl {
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
                    crate::context::resumable::ContextWaitReason::Synchronization => {
                        BlockingReason::Synchronization
                    }
                    crate::context::resumable::ContextWaitReason::Io => BlockingReason::Io,
                    crate::context::resumable::ContextWaitReason::Timer => BlockingReason::Timer,
                    crate::context::resumable::ContextWaitReason::External => {
                        BlockingReason::External
                    }
                };
                (RoutineState::Waiting, Some(blocking))
            }
        };
        let mut lifecycle = permit
            .inner
            .lock_lifecycle()
            .map_err(|error| error.to_string())?;
        lifecycle
            .transition_from(RoutineState::Running, next, None, blocking_reason)
            .map_err(|error| error.to_string())?;
        permit.active = false;
        Ok(())
    }
}
