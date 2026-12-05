use super::super::error::ContextError;
use super::super::switch::{SwitchFrame, abort_context};

#[derive(Clone, Copy)]
pub(crate) enum WaitReason {
    Synchronization,
    Io,
    Timer,
    External,
}

pub(crate) enum Suspension {
    Yield,
    Wait(WaitReason),
}

pub(crate) struct TransferControl {
    data: *mut (),
    suspend: unsafe fn(*mut (), Suspension) -> Result<(), String>,
}

impl TransferControl {
    pub(crate) fn new(
        data: *mut (),
        suspend: unsafe fn(*mut (), Suspension) -> Result<(), String>,
    ) -> Self {
        Self { data, suspend }
    }

    #[allow(unsafe_code)]
    fn apply(&mut self, suspension: Suspension) -> Result<(), ContextError> {
        // SAFETY: The creator guarantees data remains valid for this resume.
        unsafe { (self.suspend)(self.data, suspension) }.map_err(ContextError::YieldTransition)
    }
}

thread_local! {
    static CURRENT_FRAME: std::cell::Cell<*mut SwitchFrame> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
    static CURRENT_CONTROL: std::cell::Cell<*mut TransferControl> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

pub(super) struct CurrentFrameGuard(*mut SwitchFrame);

impl CurrentFrameGuard {
    pub(super) fn install(
        frame: *mut SwitchFrame,
        control: *mut TransferControl,
    ) -> Result<Self, ContextError> {
        CURRENT_FRAME.with(|current| {
            if !current.get().is_null() {
                return Err(ContextError::NestedContextResume);
            }
            current.set(frame);
            CURRENT_CONTROL.with(|slot| slot.set(control));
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
        CURRENT_CONTROL.with(|current| current.set(std::ptr::null_mut()));
    }
}

pub(crate) fn yield_current() -> Result<(), ContextError> {
    suspend_current(Suspension::Yield)
}

pub(crate) fn wait_current(reason: WaitReason) -> Result<(), ContextError> {
    suspend_current(Suspension::Wait(reason))
}

#[allow(unsafe_code)]
fn suspend_current(suspension: Suspension) -> Result<(), ContextError> {
    let frame_pointer = CURRENT_FRAME.with(std::cell::Cell::get);
    let control_pointer = CURRENT_CONTROL.with(std::cell::Cell::get);
    if frame_pointer.is_null() {
        return Err(ContextError::NoCurrentRoutine);
    }

    // Context-level callers may resume without a runtime lifecycle owner. In
    // that mode yielding only transfers the stack; production workers install
    // a control hook to atomically update the routine lifecycle before switch.
    if !control_pointer.is_null() {
        // SAFETY: CURRENT_CONTROL is installed by the active resume guard and points to
        // the worker-owned transfer hook, which remains live until this stack switches.
        // The type-erased hook keeps Context independent from Routine and Stack.
        unsafe { &mut *control_pointer }.apply(suspension)?;
    }

    // SAFETY: The TLS guard owns the pinned frame for this transfer.
    let frame = unsafe { &mut *frame_pointer };
    if frame.scheduler.is_null() || frame.routine.is_null() || frame.yielded {
        abort_context("invalid resumable frame during cooperative suspension");
    }
    frame.yielded = true;
    // SAFETY: resume() installed live, distinct worker and routine contexts.
    let routine = unsafe { &mut *frame.routine };
    // SAFETY: The current frame guard pins the scheduler context for this transfer.
    let scheduler = unsafe { &*frame.scheduler };
    // SAFETY: Both contexts are distinct, initialized, and owned by this active frame.
    #[cfg(test)]
    {
        // The assembly probe deliberately enters the switch with DF set and
        // plants sentinels in its own 128-byte red zone. The switch must clear
        // DF before returning to Rust and must not overwrite the suspended
        // caller's red-zone storage while the other stack executes.
        // SAFETY: The active frame owns both nonaliasing contexts until resume.
        let preserved = unsafe {
            crate::context::abi_resumable_test_support::oxido_test_switch_abi_probe(
                routine,
                scheduler,
            )
        };
        if preserved != 0b11 {
            abort_context("resumable switch corrupted red zone or failed to clear DF");
        }
    }
    #[cfg(not(test))]
    // SAFETY: Both contexts are distinct, initialized, and owned by this active frame.
    unsafe { super::super::arch::x86_64::switch(routine, scheduler) };
    Ok(())
}
