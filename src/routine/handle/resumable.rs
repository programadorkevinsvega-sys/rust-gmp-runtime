use super::context::WorkerEntry;
use super::*;
use std::num::NonZeroUsize;

impl Routine {
    // The RoutineInner Arc fixes both context addresses; the permit keeps it alive.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[allow(unsafe_code)]
    pub(super) fn run_resumable_with_permit(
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
        // Exclude context observers across the lifecycle transition, assembly
        // switch, and saved-stack-pointer publication. No mutex is held on either stack.
        let _context_transfer = self.inner.begin_context_transfer()?;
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
        // SAFETY: The worker holds the sole permit; both contexts and the transfer hook
        // remain pinned and live until the resumable transfer returns.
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
                state @ (RoutineState::Created
                | RoutineState::Running
                | RoutineState::Syscall
                | RoutineState::Dead) => Err(RoutineError::ContextTransfer {
                    message: format!("suspended routine returned in unexpected state {state:?}"),
                }
                .into()),
            },
        }
    }
}
