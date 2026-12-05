//! Low-level context transfer, independent from routines and scheduling.

use super::error::ContextError;
use super::machine::MachineContext;
use std::num::NonZeroUsize;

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
    pub(crate) yielded: bool,
    pub(crate) boxed_entry: Option<BoxedEntry>,
}

// SAFETY: A frame is only transferred between workers while its owning
// ResumableContext is suspended. resume() installs fresh worker-local pointers
// before entering the routine and clears both pointers before returning. The
// frame is pinned for its entire initialized lifetime, so the trampoline's
// saved frame address and boxed-entry slot remain stable across migration.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
unsafe impl Send for SwitchFrame {}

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
pub(crate) fn abort_context(message: &str) -> ! {
    eprintln!("fatal: {message}");
    std::process::abort()
}
