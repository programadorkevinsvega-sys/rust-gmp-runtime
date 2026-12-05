use super::*;
use std::num::NonZeroUsize;
use std::panic::UnwindSafe;

pub(crate) type WorkerEntry = Box<dyn FnOnce() + Send + UnwindSafe + 'static>;

impl Routine {
    /// Returns context storage and stack bounds without claiming execution.
    ///
    /// # Errors
    /// Returns an error if lifecycle/context synchronization is poisoned or the
    /// routine is currently executing.
    pub fn context_info(&self) -> Result<super::super::RoutineContextInfo, RoutineError> {
        let lifecycle = self.inner.lock_lifecycle()?;
        if lifecycle.state() == RoutineState::Running {
            return Err(RoutineError::ContextUnavailableWhileRunning);
        }
        let context = self.inner.try_lock_context()?;
        let info = context.info();
        drop(context);
        drop(lifecycle);
        Ok(info)
    }

    pub(crate) fn has_started(&self) -> Result<bool, RoutineError> {
        let context = self.inner.lock_context()?;
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            Ok(context.started || context.resumable.is_started())
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            Ok(context.started)
        }
    }

    /// Executes one published routine entry on its owned stack.
    ///
    /// Panics are caught on the routine stack and returned with their payload.
    ///
    /// # Errors
    /// Returns the panic payload or a runtime error if the routine cannot start.
    pub fn run_once<F>(&self, entry: F) -> Result<(), super::super::RoutineRunError>
    where
        F: FnOnce() + std::panic::UnwindSafe,
    {
        self.run_once_inner(entry, None)
    }

    pub(crate) fn run_once_with_permit(
        &self,
        entry: Option<WorkerEntry>,
        permit: super::super::ExecutionPermit,
    ) -> Result<super::super::RoutineDispatchOutcome, super::super::RoutineRunError> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            self.run_resumable_with_permit(entry, permit)
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            self.run_once_inner(
                entry.ok_or(RoutineError::ContextAlreadyStarted)?,
                Some(permit),
            )
            .map(|()| super::super::RoutineDispatchOutcome::Completed)
        }
    }

    // The RoutineInner Arc fixes both context addresses; the permit keeps it alive.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[allow(unsafe_code)]
    fn run_resumable_with_permit(
        &self,
        entry: Option<WorkerEntry>,
        mut permit: super::super::ExecutionPermit,
    ) -> Result<super::super::RoutineDispatchOutcome, super::super::RoutineRunError> {
        use crate::context::resumable::{ResumableContext, ResumeOutcome};
        use std::pin::Pin;

        if !permit.belongs_to(&self.inner) {
            return Err(RoutineError::ExecutionPermitMismatch.into());
        }
        let bounds = self.stack_bounds()?;
        let initial_sp = crate::context::machine::MachineContext::initial_stack_pointer(
            bounds.usable_start,
            bounds.usable_end,
        )
        .map_err(RoutineError::from)?;

        let (machine_pointer, resumable_pointer, started) = {
            let mut context = self.inner.lock_context()?;
            let machine = &mut context.machine as *mut crate::context::machine::MachineContext;
            let resumable = &mut context.resumable as *mut ResumableContext;
            (machine, resumable, context.resumable.is_started())
        };
        let mut scheduler = crate::context::machine::MachineContext::empty();
        let entry = if started {
            if entry.is_some() {
                return Err(RoutineError::ContextAlreadyStarted.into());
            }
            None
        } else {
            entry
        };
        let initial_sp = (!started).then_some(initial_sp);

        // SAFETY: The permit retains the stable RoutineInner allocation.
        let machine = unsafe { &mut *machine_pointer };
        // SAFETY: RoutineContext is pinned by its containing Arc allocation.
        let resumable_storage = unsafe { &mut *resumable_pointer };
        // SAFETY: The storage address remains stable for the routine lifetime.
        let resumable = unsafe { Pin::new_unchecked(resumable_storage) };
        // SAFETY: The worker holds the sole permit; both context objects and the transfer hook
        // remain pinned and live until the resumable transfer returns.
        let mut transfer_control = permit.context_transfer_control();
        let outcome = unsafe {
            resumable.resume_with_control(
                machine,
                &mut scheduler,
                initial_sp,
                entry,
                &mut transfer_control,
            )
        }
        .map_err(RoutineError::from)?;

        // SAFETY: The permit still owns the stable RoutineInner allocation.
        let saved_stack_pointer = unsafe { (*machine_pointer).saved_stack_pointer() };
        let mut context = self.inner.lock_context()?;
        context.saved_stack_pointer = saved_stack_pointer.and_then(NonZeroUsize::new);
        drop(context);

        match outcome {
            ResumeOutcome::Completed(Ok(())) => {
                permit.complete()?;
                Ok(super::super::RoutineDispatchOutcome::Completed)
            }
            ResumeOutcome::Completed(Err(payload)) => {
                permit.complete_after_panic()?;
                Err(super::super::RoutineRunError::Panicked(payload))
            }
            ResumeOutcome::Yielded => match self.state()? {
                RoutineState::Waiting => Ok(super::super::RoutineDispatchOutcome::Waiting),
                RoutineState::Runnable => Ok(super::super::RoutineDispatchOutcome::Yielded),
                state @ (RoutineState::Created | RoutineState::Running | RoutineState::Syscall | RoutineState::Dead) => {
                    Err(RoutineError::ContextTransfer {
                        message: format!("suspended routine returned in unexpected state {state:?}"),
                    }.into())
                },
            }
        }
    }

    #[allow(unsafe_code)]
    fn run_once_inner<F>(
        &self,
        entry: F,
        supplied_permit: Option<super::super::ExecutionPermit>,
    ) -> Result<(), super::super::RoutineRunError>
    where
        F: FnOnce() + std::panic::UnwindSafe,
    {
        if supplied_permit
            .as_ref()
            .is_some_and(|permit| !permit.belongs_to(&self.inner))
        {
            return Err(RoutineError::ExecutionPermitMismatch.into());
        }
        let bounds = self.stack_bounds()?;
        let initial_sp = crate::context::machine::MachineContext::initial_stack_pointer(
            bounds.usable_start,
            bounds.usable_end,
        )
        .map_err(RoutineError::from)?;

        if self.inner.lock_context()?.started {
            return Err(RoutineError::ContextAlreadyStarted.into());
        }
        let permit = match supplied_permit {
            Some(permit) => permit,
            None => self.try_start()?,
        };
        let machine_pointer = {
            let mut context = self.inner.lock_context()?;
            if context.started {
                return Err(RoutineError::ContextAlreadyStarted.into());
            }
            context.started = true;
            &mut context.machine as *mut crate::context::machine::MachineContext
        };

        // SAFETY: The permit retains the stable RoutineInner allocation.
        let machine = unsafe { &mut *machine_pointer };
        // SAFETY: The worker owns the permit and the stack remains live.
        let outcome = unsafe { crate::context::switch::run_once(machine, initial_sp, entry) }
            .map_err(RoutineError::from)?;
        // SAFETY: The permit still retains the stable RoutineInner allocation.
        let saved_stack_pointer = unsafe { (*machine_pointer).saved_stack_pointer() };
        let mut context = self.inner.lock_context()?;
        context.saved_stack_pointer = saved_stack_pointer.and_then(NonZeroUsize::new);
        drop(context);

        if outcome.is_err() {
            permit.complete_after_panic()?;
        } else {
            permit.complete()?;
        }
        match outcome {
            Ok(()) => Ok(()),
            Err(payload) => Err(super::super::RoutineRunError::Panicked(payload)),
        }
    }
}
