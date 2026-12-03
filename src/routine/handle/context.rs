use super::*;

impl Routine {
    /// Returns context storage and stack bounds without claiming it is executable.
    ///
    /// # Errors
    ///
    /// Returns an error if the context or lifecycle lock is poisoned, or if
    /// the routine is currently executing.
    pub fn context_info(&self) -> Result<super::super::RoutineContextInfo, RoutineError> {
        if self.inner.lock_lifecycle()?.state() == RoutineState::Running {
            return Err(RoutineError::ContextUnavailableWhileRunning);
        }
        let context = self.inner.try_lock_context()?;
        Ok(context.info())
    }

    /// Executes one published routine entry on its owned stack and returns to
    /// the calling stack when the entry returns.
    ///
    /// Panics are caught on the routine stack and returned with their original
    /// payload. The entry must be UnwindSafe; unwind does not cross Assembly.
    ///
    /// # Errors
    ///
    /// Returns a panic payload if the entry panicked, or a runtime error if the
    /// routine could not be safely started.
    pub fn run_once<F>(&self, entry: F) -> Result<(), super::super::RoutineRunError>
    where
        F: FnOnce() + std::panic::UnwindSafe,
    {
        self.run_once_inner(entry, None)
    }

    pub(crate) fn run_once_with_permit<F>(
        &self,
        entry: F,
        permit: super::super::ExecutionPermit,
    ) -> Result<(), super::super::RoutineRunError>
    where
        F: FnOnce() + std::panic::UnwindSafe,
    {
        self.run_once_inner(entry, Some(permit))
    }

    // This is the single caller-side unsafe boundary: Routine owns the live stack,
    // exclusive context lock, and matching execution permit required by the backend.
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
        let initial_stack_pointer = crate::context::machine::MachineContext::initial_stack_pointer(
            bounds.usable_start,
            bounds.usable_end,
        )
        .map_err(RoutineError::from)?;
        let mut context = self.inner.lock_context()?;
        if context.started {
            return Err(RoutineError::ContextAlreadyStarted.into());
        }
        let permit = match supplied_permit {
            Some(permit) => permit,
            None => self.try_start()?,
        };
        context.started = true;
        // SAFETY: `initial_stack_pointer` comes from this Routine's separately
        // allocated stack bounds, which remain live through the Routine and
        // permit ownership. `context` is exclusively locked, and `permit`
        // authorizes this exact Routine for the one-shot transfer.
        let outcome = unsafe {
            crate::context::switch::run_once(&mut context.machine, initial_stack_pointer, entry)
        }
        .map_err(RoutineError::from)?;
        context.saved_stack_pointer = context
            .machine
            .saved_stack_pointer()
            .and_then(std::num::NonZeroUsize::new);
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
