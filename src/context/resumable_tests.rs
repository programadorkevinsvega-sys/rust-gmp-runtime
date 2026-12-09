use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::machine::MachineContext;
use super::resumable::{ResumableContext, ResumeOutcome};
use super::switch::BoxedEntry;

#[test]
fn resumable_context_yields_and_resumes_the_same_stack_repeatedly() -> Result<(), Box<dyn Error>> {
    let mut stack = vec![0_u8; 64 * 1024];
    let stack_start = stack.as_mut_ptr() as usize;
    let stack_end = stack_start + stack.len();
    let initial_sp = MachineContext::initial_stack_pointer(stack_start, stack_end)?;
    let mut machine = MachineContext::empty();
    let mut scheduler = MachineContext::empty();
    let mut context = Box::pin(ResumableContext::new());
    let progress = Arc::new(AtomicUsize::new(0));
    let observed_address = Arc::new(AtomicUsize::new(0));
    let progress_entry = Arc::clone(&progress);
    let address_entry = Arc::clone(&observed_address);

    let entry: BoxedEntry = Box::new(move || {
        let stack_local = 0x5a_u8;
        let stack_local_address = (&stack_local as *const u8) as usize;
        address_entry.store(stack_local_address, Ordering::Release);
        progress_entry.fetch_add(1, Ordering::AcqRel);
        assert!(super::resumable::yield_current().is_ok());
        assert_eq!((&stack_local as *const u8) as usize, stack_local_address);
        progress_entry.fetch_add(1, Ordering::AcqRel);
        assert!(super::resumable::yield_current().is_ok());
        assert_eq!((&stack_local as *const u8) as usize, stack_local_address);
        progress_entry.fetch_add(1, Ordering::AcqRel);
    });

    // SAFETY: the Vec owns a stable stack; contexts are distinct and live;
    // the continuation is pinned and all transfers are sequential.
    let first = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, Some(initial_sp), Some(entry))?
    };
    assert!(matches!(first, ResumeOutcome::Yielded));
    assert_eq!(progress.load(Ordering::Acquire), 1);

    // SAFETY: same live stack and contexts; this resumes the saved continuation.
    let second = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, None, None)?
    };
    assert!(matches!(second, ResumeOutcome::Yielded));
    assert_eq!(progress.load(Ordering::Acquire), 2);

    // SAFETY: sequential resume of the same exclusively owned continuation.
    let third = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, None, None)?
    };
    assert!(matches!(third, ResumeOutcome::Completed(Ok(()))));
    assert_eq!(progress.load(Ordering::Acquire), 3);
    let address = observed_address.load(Ordering::Acquire);
    assert!((stack_start..stack_end).contains(&address));

    // SAFETY: a completed context is rejected before any transfer.
    assert!(matches!(
        unsafe {
            context
                .as_mut()
                .resume(&mut machine, &mut scheduler, None, None)
        },
        Err(super::ContextError::ContextAlreadyFinished)
    ));
    Ok(())
}

#[test]
fn resumable_switch_restores_x87_and_mxcsr_after_real_yield_resume() -> Result<(), Box<dyn Error>> {
    use super::abi_test_support::FpControlGuard;
    use std::sync::atomic::AtomicUsize;

    let mut stack = vec![0_u8; 64 * 1024];
    let stack_start = stack.as_mut_ptr() as usize;
    let stack_end = stack_start + stack.len();
    let initial_sp = MachineContext::initial_stack_pointer(stack_start, stack_end)?;
    let mut machine = MachineContext::empty();
    let mut scheduler = MachineContext::empty();
    let mut context = Box::pin(ResumableContext::new());
    let observed = Arc::new(AtomicUsize::new(0));
    let observed_entry = Arc::clone(&observed);
    let entry: BoxedEntry = Box::new(move || {
        let _restore_on_exit = FpControlGuard::with_rounding_toward_zero();
        let expected = FpControlGuard::current_control_words();
        assert_eq!(expected.0 & 0x0c00, 0x0c00);
        assert_eq!(expected.1 & 0x6000, 0x6000);
        assert!(super::resumable::yield_current().is_ok());
        let actual = FpControlGuard::current_control_words();
        let valid = (actual.0 & 0x0c00) == (expected.0 & 0x0c00)
            && (actual.1 & 0x6000) == (expected.1 & 0x6000);
        observed_entry.store(usize::from(valid), Ordering::Release);
    });

    // SAFETY: The stack and both contexts remain live; the continuation is
    // pinned and all transfers are sequential.
    let first = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, Some(initial_sp), Some(entry))?
    };
    assert!(matches!(first, ResumeOutcome::Yielded));

    // MachineContext::empty() restores the scheduler's default FP controls;
    // this second transfer must restore the routine's saved non-default state.
    // SAFETY: Resume the same pinned continuation with the same live stack.
    let second = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, None, None)?
    };
    assert!(matches!(second, ResumeOutcome::Completed(Ok(()))));
    assert_eq!(observed.load(Ordering::Acquire), 1);
    Ok(())
}

#[test]
fn resumable_yield_is_rejected_outside_a_routine_context() {
    assert!(matches!(
        super::resumable::yield_current(),
        Err(super::ContextError::NoCurrentRoutine)
    ));
}

extern "C" fn resumable_yield_callback() {
    if super::resumable::yield_current().is_err() {
        std::process::abort();
    }
}

#[test]
fn resumable_switch_preserves_all_system_v_amd64_callee_saved_registers()
-> Result<(), Box<dyn Error>> {
    use std::sync::atomic::AtomicUsize;

    let mut stack = vec![0_u8; 64 * 1024];
    let stack_start = stack.as_mut_ptr() as usize;
    let stack_end = stack_start + stack.len();
    let initial_sp = MachineContext::initial_stack_pointer(stack_start, stack_end)?;
    let mut machine = MachineContext::empty();
    let mut scheduler = MachineContext::empty();
    let mut context = Box::pin(ResumableContext::new());
    let observed = Arc::new(AtomicUsize::new(0));
    let observed_entry = Arc::clone(&observed);
    let entry: BoxedEntry = Box::new(move || {
        // SAFETY: The helper preserves the six System V AMD64 callee-saved
        // registers around a callback that yields this live stackful context.
        let preserved = unsafe {
            crate::context::abi_resumable_test_support::oxido_test_call_preserving_registers(
                resumable_yield_callback,
            )
        };
        observed_entry.store(preserved as usize, Ordering::Release);
    });

    // SAFETY: The Vec owns a stable stack, the contexts are distinct/live,
    // and the continuation remains pinned for both sequential transfers.
    let first = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, Some(initial_sp), Some(entry))?
    };
    assert!(matches!(first, ResumeOutcome::Yielded));
    assert_eq!(observed.load(Ordering::Acquire), 0);

    // SAFETY: Resume the same pinned continuation with the same live stack.
    let second = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, None, None)?
    };
    assert!(matches!(second, ResumeOutcome::Completed(Ok(()))));
    assert_eq!(observed.load(Ordering::Acquire), 0x3f);
    Ok(())
}

#[test]
fn resumable_switch_clears_df_and_preserves_all_128_red_zone_bytes() -> Result<(), Box<dyn Error>> {
    use std::sync::atomic::AtomicUsize;

    let mut stack = vec![0_u8; 64 * 1024];
    let stack_start = stack.as_mut_ptr() as usize;
    let stack_end = stack_start + stack.len();
    let initial_sp = MachineContext::initial_stack_pointer(stack_start, stack_end)?;
    let mut machine = MachineContext::empty();
    let mut scheduler = MachineContext::empty();
    let mut context = Box::pin(ResumableContext::new());
    let resumed = Arc::new(AtomicUsize::new(0));
    let resumed_entry = Arc::clone(&resumed);
    let entry: BoxedEntry = Box::new(move || {
        // In test builds, each yield enters oxido_test_switch_abi_probe:
        // it sets DF, plants 16 sentinels across 128 bytes below the switch
        // call frame, switches stacks, then verifies DF=0 and every sentinel.
        assert!(super::resumable::yield_current().is_ok());
        resumed_entry.fetch_add(1, Ordering::Release);
        assert!(super::resumable::yield_current().is_ok());
        resumed_entry.fetch_add(1, Ordering::Release);
    });

    // SAFETY: The Vec owns a stable stack; contexts are distinct and live;
    // the continuation remains pinned for all sequential transfers.
    let first = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, Some(initial_sp), Some(entry))?
    };
    assert!(matches!(first, ResumeOutcome::Yielded));
    assert_eq!(resumed.load(Ordering::Acquire), 0);

    // SAFETY: Resume the same pinned continuation and stack exclusively.
    let second = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, None, None)?
    };
    assert!(matches!(second, ResumeOutcome::Yielded));
    assert_eq!(resumed.load(Ordering::Acquire), 1);

    // SAFETY: Resume the same pinned continuation for its terminal return.
    let third = unsafe {
        context
            .as_mut()
            .resume(&mut machine, &mut scheduler, None, None)?
    };
    assert!(matches!(third, ResumeOutcome::Completed(Ok(()))));
    assert_eq!(resumed.load(Ordering::Acquire), 2);
    Ok(())
}
