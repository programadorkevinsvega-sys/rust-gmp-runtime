//! Low-level context transfer, independent from routines and scheduling.

use super::error::ContextError;
use super::machine::MachineContext;
use std::marker::PhantomPinned;
use std::num::NonZeroUsize;
use std::pin::Pin;

pub(crate) type ContextPanicPayload = Box<dyn std::any::Any + Send + 'static>;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) type BoxedEntry = Box<dyn FnOnce() + Send + std::panic::UnwindSafe + 'static>;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) struct SwitchFrame {
    pub(crate) scheduler: *mut MachineContext,
    pub(crate) routine: *mut MachineContext,
    pub(crate) invoke_entry: unsafe fn(*mut ()) -> Result<(), ContextPanicPayload>,
    pub(crate) entry_data: *mut (),
    pub(crate) outcome: Option<Result<(), ContextPanicPayload>>,
    yielded: bool,
    boxed_entry: Option<BoxedEntry>,
}

// SAFETY: A frame is only transferred between workers while its owning
// ResumableContext is suspended. resume() installs fresh worker-local pointers
// before entering the routine and clears both pointers before returning. The
// frame is pinned for its entire initialized lifetime, so the trampoline's
// saved frame address and boxed-entry slot remain stable across migration.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
unsafe impl Send for SwitchFrame {}

/// Reusable continuation state for one stackful routine.
///
/// Pin this value before its first resume and keep it pinned until completion.
/// The containing RoutineContext is allocated inside the stable RoutineInner
/// allocation, which provides this pinning without a per-yield allocation.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) struct ResumableContext {
    frame: SwitchFrame,
    started: bool,
    finished: bool,
    _pin: PhantomPinned,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) enum ResumeOutcome {
    Yielded,
    Completed(Result<(), ContextPanicPayload>),
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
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
    /// On the first call both `initial_stack_pointer` and `entry` must be
    /// present. On later calls both must be absent. The caller must keep
    /// `machine`, `scheduler`, the routine stack and this pinned context alive
    /// and exclusively owned for the complete transfer. Neither context may
    /// overlap the routine stack. No lock guard may be held across this call.
    ///
    /// # Safety
    ///
    /// The caller must prove the stack bounds/ABI layout, exclusive routine
    /// execution, stable pinned frame and MachineContext storage, and that
    /// neither stack is unmapped or reused while suspended.
    pub(crate) unsafe fn resume(
        self: Pin<&mut Self>,
        machine: &mut MachineContext,
        scheduler: &mut MachineContext,
        initial_stack_pointer: Option<usize>,
        entry: Option<BoxedEntry>,
    ) -> Result<ResumeOutcome, ContextError> {
        // SAFETY: Pin guarantees the frame address remains stable for the
        // initialized lifetime; the caller guarantees the other storage.
        let this = unsafe { self.get_unchecked_mut() };
        if this.finished {
            return Err(ContextError::ContextAlreadyFinished);
        }

        if !this.started {
            let stack_pointer =
                initial_stack_pointer.ok_or(ContextError::MissingInitialContext)?;
            let entry = entry.ok_or(ContextError::MissingInitialEntry)?;
            this.frame.boxed_entry = Some(entry);
            this.frame.invoke_entry = invoke_boxed_entry;
            this.frame.entry_data =
                (&mut this.frame.boxed_entry as *mut Option<BoxedEntry>).cast();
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
        let guard = CurrentFrameGuard::install(frame_pointer)?;

        // SAFETY: The caller guarantees both contexts and stacks are live,
        // non-overlapping and exclusively owned until the transfer returns.
        unsafe { super::arch::x86_64::switch(scheduler, machine) };
        drop(guard);

        // A scheduler context belongs only to the worker invocation that just
        // returned. Never retain its pointer while this routine is suspended.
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
thread_local! {
    static CURRENT_FRAME: std::cell::Cell<*mut SwitchFrame> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct CurrentFrameGuard(*mut SwitchFrame);

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl CurrentFrameGuard {
    fn install(frame: *mut SwitchFrame) -> Result<Self, ContextError> {
        CURRENT_FRAME.with(|current| {
            if !current.get().is_null() {
                return Err(ContextError::NestedContextResume);
            }
            current.set(frame);
            Ok(Self(frame))
        })
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Drop for CurrentFrameGuard {
    fn drop(&mut self) {
        CURRENT_FRAME.with(|current| {
            if current.get() == self.0 {
                current.set(std::ptr::null_mut());
            } else {
                abort_context("current routine frame changed during context transfer");
            }
        });
    }
}

/// Suspends the currently executing resumable routine and returns to its worker.
///
/// This is an internal primitive. Routine lifecycle transitions and queue
/// publication must be completed by the caller before invoking it.
///
/// # Errors
///
/// Returns an error when called outside a resumable routine context.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn yield_current() -> Result<(), ContextError> {
    let frame_pointer = CURRENT_FRAME.with(std::cell::Cell::get);
    if frame_pointer.is_null() {
        return Err(ContextError::NoCurrentRoutine);
    }

    // SAFETY: CurrentFrameGuard installs this pointer only while the pinned
    // frame, routine context and worker scheduler context are live. The routine
    // is exclusively executing on this worker until the switch below.
    unsafe {
        let frame = &mut *frame_pointer;
        if frame.scheduler.is_null() || frame.routine.is_null() || frame.yielded {
            return Err(ContextError::NoCurrentRoutine);
        }
        frame.yielded = true;
        let routine = &mut *frame.routine;
        let scheduler = &*frame.scheduler;
        super::arch::x86_64::switch(routine, scheduler);
    }
    Ok(())
}

/// Runs an entry on a prepared machine context. Lifecycle and stack ownership
/// remain with the caller.
///
/// # Safety
///
/// `initial_stack_pointer` must point into the live, writable stack allocation
/// owned by the caller, must satisfy the target ABI's initial-entry alignment
/// and layout, and must not overlap the currently executing stack. That
/// allocation must remain alive and must not be unmapped or repurposed until
/// this function returns. `context` must be valid, exclusively borrowed for
/// this transfer, and stored outside the destination stack allocation. The caller must
/// hold the lifecycle capability that authorizes this one-shot execution and
/// must prevent concurrent or reentrant use of the context.
///
/// # Errors
///
/// Returns an error when the target has no supported context backend.
pub(crate) unsafe fn run_once<F>(
    context: &mut MachineContext,
    initial_stack_pointer: usize,
    entry: F,
) -> Result<Result<(), ContextPanicPayload>, ContextError>
where
    F: FnOnce() + std::panic::UnwindSafe,
{
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    {
        drop((context, initial_stack_pointer, entry));
        return Err(ContextError::UnsupportedArchitecture);
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        let mut scheduler = MachineContext::empty();
        let mut entry = Some(entry);
        let mut frame = SwitchFrame {
            scheduler: &mut scheduler,
            routine: context,
            invoke_entry: invoke_entry::<F>,
            entry_data: (&mut entry as *mut Option<F>).cast(),
            outcome: None,
            yielded: false,
            boxed_entry: None,
        };
        context.initialize(
            initial_stack_pointer,
            (&mut frame as *mut SwitchFrame).cast(),
        );

        // SAFETY: The caller supplies an ABI-prepared pointer into a live stack
        // allocation distinct from the scheduler stack, holds the execution
        // permit, and keeps both contexts exclusively locked and alive until
        // this one-shot transfer returns.
        unsafe { super::arch::x86_64::switch(&mut scheduler, context) };

        let outcome = match frame.outcome.take() {
            Some(outcome) => outcome,
            None => abort_context("routine trampoline returned without an outcome"),
        };
        if context
            .saved_stack_pointer()
            .and_then(NonZeroUsize::new)
            .is_none()
        {
            abort_context("context switch returned without saving its stack pointer");
        }
        Ok(outcome)
    }
}

/// Enters a prepared routine context from the architecture bootstrap.
///
/// # Safety
///
/// `frame_pointer` must point to a live, initialized `SwitchFrame` on the
/// suspended scheduler stack or in a pinned ResumableContext. Its context
/// pointers and entry slot must remain valid and exclusively owned for the
/// complete transfer back to the scheduler.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) unsafe extern "C" fn enter_routine(frame_pointer: *mut SwitchFrame) -> ! {
    // SAFETY: The initial context stores the address of the live frame on the
    // suspended scheduler stack or in the pinned routine context.
    let (invoke_entry, entry_data) = unsafe {
        let frame = &*frame_pointer;
        (frame.invoke_entry, frame.entry_data)
    };
    // SAFETY: The entry slot remains live until the callback returns.
    let outcome = unsafe { invoke_entry(entry_data) };
    // SAFETY: The frame remains live and exclusively owned by this routine.
    let frame = unsafe { &mut *frame_pointer };
    frame.outcome = Some(outcome);
    // SAFETY: Both contexts are owned by the live frame and the scheduler stack
    // remains suspended until this transfer completes.
    let routine_context = unsafe { &mut *frame.routine };
    // SAFETY: The scheduler context is valid and does not alias the routine.
    let scheduler_context = unsafe { &*frame.scheduler };
    // SAFETY: The saved scheduler context and routine context remain live.
    unsafe { super::arch::x86_64::switch(routine_context, scheduler_context) };
    abort_context("completed context was resumed");
}

/// Invokes the one-shot entry stored in the suspended scheduler frame.
///
/// # Safety
///
/// `entry_data` must point to a live `Option<F>` slot initialized with exactly
/// one entry value; this function consumes that value at most once.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
unsafe fn invoke_entry<F>(entry_data: *mut ()) -> Result<(), ContextPanicPayload>
where
    F: FnOnce() + std::panic::UnwindSafe,
{
    // SAFETY: run_once keeps the typed entry slot alive on the scheduler stack.
    let entry = unsafe { (*entry_data.cast::<Option<F>>()).take() };
    let entry = match entry {
        Some(entry) => entry,
        None => abort_context("context trampoline invoked an empty entry"),
    };
    std::panic::catch_unwind(entry)
}

/// Invokes the type-erased entry stored in the pinned resumable frame.
///
/// # Safety
///
/// `entry_data` must point to the live boxed-entry slot in a pinned
/// `SwitchFrame`. The slot is consumed exactly once by the initial trampoline.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
unsafe fn invoke_boxed_entry(entry_data: *mut ()) -> Result<(), ContextPanicPayload> {
    // SAFETY: ResumableContext pins the frame and retains it until completion.
    let entry = unsafe { (*entry_data.cast::<Option<BoxedEntry>>()).take() };
    let entry = match entry {
        Some(entry) => entry,
        None => abort_context("resumable context trampoline invoked an empty entry"),
    };
    std::panic::catch_unwind(entry)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn abort_context(message: &str) -> ! {
    eprintln!("fatal: {message}");
    std::process::abort()
}
