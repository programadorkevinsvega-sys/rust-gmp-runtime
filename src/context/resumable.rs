//! Reusable stackful continuations and the worker-local transfer bridge.

use super::error::ContextError;
use super::machine::MachineContext;
use super::switch::{BoxedEntry, ContextPanicPayload, SwitchFrame, abort_context};
use std::marker::PhantomPinned;
use std::pin::Pin;

/// Reusable continuation state for one stackful routine.
///
/// Pin before the first resume; keep pinned until completion.
pub(crate) struct ResumableContext {
    frame: SwitchFrame,
    started: bool,
    finished: bool,
    _pin: PhantomPinned,
}

pub(crate) enum ResumeOutcome {
    /// The routine yielded and its continuation is ready for a later dispatch.
    Yielded,
    /// The routine returned or panicked and is now terminal.
    Completed(Result<(), ContextPanicPayload>),
}

impl ResumableContext {
    pub(crate) const fn new() -> Self {
        Self {
            frame: SwitchFrame {
                scheduler: std::ptr::null_mut(),
                routine: std::ptr::null_mut(),
                invoke_entry: invoke_boxed_entry,
                entry_data: std::ptr::null_mut(),
                outcome: None,
                yielded: false,
                boxed_entry: None,
            },
            started: false,
            finished: false,
            _pin: PhantomPinned,
        }
    }

    /// Transfers to this routine, or resumes its saved continuation.
    ///
    pub(crate) fn is_started(&self) -> bool {
        self.started
    }

    ///
    /// # Safety
    ///
    /// Keep storage pinned, live, stable, non-overlapping and exclusively owned.
    #[cfg(test)]
    pub(crate) unsafe fn resume(
        self: Pin<&mut Self>,
        machine: &mut MachineContext,
        scheduler: &mut MachineContext,
        initial_stack_pointer: Option<usize>,
        entry: Option<BoxedEntry>,
    ) -> Result<ResumeOutcome, ContextError> {
        // SAFETY: this compatibility entry point is used by context-level
        // tests and callers without a lifecycle owner.
        unsafe { self.resume_with_permit(machine, scheduler, initial_stack_pointer, entry, std::ptr::null_mut()) }
    }

    /// Resume while associating the worker-owned execution permit with this
    /// worker-local context transfer.
    ///
    /// # Safety
    /// Same requirements as resume; a non-null permit must remain owned by the
    /// worker stack until this call returns.
    pub(crate) unsafe fn resume_with_permit(
        self: Pin<&mut Self>,
        machine: &mut MachineContext,
        scheduler: &mut MachineContext,
        initial_stack_pointer: Option<usize>,
        entry: Option<BoxedEntry>,
        permit: *mut crate::routine::ExecutionPermit,
    ) -> Result<ResumeOutcome, ContextError> {
        // SAFETY: Pin guarantees the frame address remains stable; the caller
        // guarantees the machine, scheduler and stack storage.
        let this = unsafe { self.get_unchecked_mut() };
        if this.finished {
            return Err(ContextError::ContextAlreadyFinished);
        }

        if !this.started {
            let stack_pointer = initial_stack_pointer.ok_or(ContextError::MissingInitialContext)?;
            let entry = entry.ok_or(ContextError::MissingInitialEntry)?;
            this.frame.boxed_entry = Some(entry);
            this.frame.invoke_entry = invoke_boxed_entry;
            this.frame.entry_data = (&mut this.frame.boxed_entry as *mut Option<BoxedEntry>).cast();
            this.frame.outcome = None;
            this.frame.yielded = false;
            this.frame.routine = machine;
            machine.initialize(stack_pointer, (&mut this.frame as *mut SwitchFrame).cast());
            this.started = true;
        } else if initial_stack_pointer.is_some() || entry.is_some() {
            return Err(ContextError::UnexpectedResumeInitialization);
        }

        this.frame.scheduler = scheduler;
        this.frame.routine = machine;
        this.frame.yielded = false;

        let frame_pointer = &mut this.frame as *mut SwitchFrame;
        let guard = CurrentFrameGuard::install(frame_pointer, permit)?;

        // SAFETY: Caller guarantees live, distinct contexts and exclusive ownership.
        unsafe { super::arch::x86_64::switch(scheduler, machine) };
        drop(guard);

        // Never retain worker pointers while this routine is suspended.
        this.frame.scheduler = std::ptr::null_mut();
        this.frame.routine = std::ptr::null_mut();
        this.frame.entry_data = std::ptr::null_mut();

        if this.frame.yielded {
            return Ok(ResumeOutcome::Yielded);
        }

        match this.frame.outcome.take() {
            Some(Ok(())) => {
                this.finished = true;
                Ok(ResumeOutcome::Completed(Ok(())))
            }
            Some(Err(payload)) => {
                this.finished = true;
                Ok(ResumeOutcome::Completed(Err(payload)))
            }
            None => Err(ContextError::MissingResumeOutcome),
        }
    }
}

thread_local! {
    static CURRENT_FRAME: std::cell::Cell<*mut SwitchFrame> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
    static CURRENT_PERMIT: std::cell::Cell<*mut crate::routine::ExecutionPermit> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

struct CurrentFrameGuard(*mut SwitchFrame);

impl CurrentFrameGuard {
    fn install(frame: *mut SwitchFrame, permit: *mut crate::routine::ExecutionPermit) -> Result<Self, ContextError> {
        CURRENT_FRAME.with(|current| {
            if !current.get().is_null() { return Err(ContextError::NestedContextResume); }
            current.set(frame);
            CURRENT_PERMIT.with(|slot| slot.set(permit));
            Ok(Self(frame))
        })
    }
}

impl Drop for CurrentFrameGuard {
    fn drop(&mut self) {
        CURRENT_FRAME.with(|current| {
            if current.get() == self.0 {
                current.set(std::ptr::null_mut());
            } else {
                abort_context("current routine frame changed during context transfer");
            }
        });
        CURRENT_PERMIT.with(|current| current.set(std::ptr::null_mut()));
    }
}

/// Transitions Running -> Runnable and switches to the current worker context.
pub(crate) fn yield_current() -> Result<(), ContextError> {
    suspend_current(None)
}

/// Transitions Running -> Waiting and suspends the current stackful routine.
pub(crate) fn wait_current(reason: crate::routine::WaitReason) -> Result<(), ContextError> {
    suspend_current(Some(reason))
}

fn suspend_current(wait_reason: Option<crate::routine::WaitReason>) -> Result<(), ContextError> {
    let frame_pointer = CURRENT_FRAME.with(std::cell::Cell::get);
    let permit_pointer = CURRENT_PERMIT.with(std::cell::Cell::get);
    if frame_pointer.is_null() || permit_pointer.is_null() {
        return Err(ContextError::NoCurrentRoutine);
    }

    // The worker retains the permit object; this transition disarms it before
    // switching stacks, so its Drop cannot abandon the suspended routine.
    if let Some(reason) = wait_reason {
        // SAFETY: The active worker guard installed this live permit pointer.
        unsafe { crate::routine::ExecutionPermit::wait_from_context(permit_pointer, reason) }
            .map_err(|error| ContextError::YieldTransition(error.to_string()))?;
    } else {
        // SAFETY: The active worker guard installed this live permit pointer.
        unsafe { crate::routine::ExecutionPermit::yield_from_context(permit_pointer) }
            .map_err(|error| ContextError::YieldTransition(error.to_string()))?;
    }

    // SAFETY: The TLS guard owns the pinned frame for this transfer.
    let frame = unsafe { &mut *frame_pointer };
    if frame.scheduler.is_null() || frame.routine.is_null() || frame.yielded {
        abort_context("invalid resumable frame during cooperative suspension");
    }
    frame.yielded = true;
    // SAFETY: resume() installed live, distinct worker and routine contexts.
    let routine = unsafe { &mut *frame.routine };
    let scheduler = unsafe { &*frame.scheduler };
    unsafe { super::arch::x86_64::switch(routine, scheduler) };
    Ok(())
}

/// Invokes the type-erased entry stored in the pinned resumable frame.
///
/// # Safety
///
/// `entry_data` must point to the live boxed-entry slot in a pinned
/// `SwitchFrame`. The slot is consumed exactly once by the initial trampoline.
unsafe fn invoke_boxed_entry(entry_data: *mut ()) -> Result<(), ContextPanicPayload> {
    // SAFETY: ResumableContext pins the frame and retains it until completion.
    let entry = unsafe { (*entry_data.cast::<Option<BoxedEntry>>()).take() };
    let entry = match entry {
        Some(entry) => entry,
        None => abort_context("resumable context trampoline invoked an empty entry"),
    };
    std::panic::catch_unwind(entry)
}

impl std::fmt::Debug for ResumableContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ResumableContext")
            .field("started", &self.started)
            .field("finished", &self.finished)
            .finish()
    }
}
