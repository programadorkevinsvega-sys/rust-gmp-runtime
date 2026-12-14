use std::arch::asm;

pub(crate) struct FpControlGuard {
    original_x87: u16,
    original_mxcsr: u32,
}

impl FpControlGuard {
    pub(crate) fn with_rounding_toward_zero() -> Self {
        let mut original_x87 = 0_u16;
        let mut original_mxcsr = 0_u32;
        // SAFETY: The instruction writes one fixed-size value to a valid local.
        unsafe {
            asm!(
                "fnstcw [{pointer}]",
                pointer = in(reg) &mut original_x87,
                options(nostack, preserves_flags)
            );
        }
        // SAFETY: The instruction writes one fixed-size value to a valid local.
        unsafe {
            asm!(
                "stmxcsr [{pointer}]",
                pointer = in(reg) &mut original_mxcsr,
                options(nostack, preserves_flags)
            );
        }
        let test_x87 = (original_x87 & !0x0c00) | 0x0c00;
        let test_mxcsr = (original_mxcsr & !0x6000) | 0x6000;
        // SAFETY: This valid control word changes only the current thread's
        // x87 rounding mode.
        unsafe {
            asm!(
                "fldcw [{pointer}]",
                pointer = in(reg) &test_x87,
                options(nostack, preserves_flags)
            );
        }
        // SAFETY: This valid control word changes only the current thread's
        // MXCSR rounding mode.
        unsafe {
            asm!(
                "ldmxcsr [{pointer}]",
                pointer = in(reg) &test_mxcsr,
                options(nostack, preserves_flags)
            );
        }
        Self {
            original_x87,
            original_mxcsr,
        }
    }

    pub(crate) fn current_control_words() -> (u16, u32) {
        let mut x87 = 0_u16;
        let mut mxcsr = 0_u32;
        // SAFETY: The instruction writes one fixed-size value to a valid local.
        unsafe {
            asm!(
                "fnstcw [{pointer}]",
                pointer = in(reg) &mut x87,
                options(nostack, preserves_flags)
            );
        }
        // SAFETY: The instruction writes one fixed-size value to a valid local.
        unsafe {
            asm!(
                "stmxcsr [{pointer}]",
                pointer = in(reg) &mut mxcsr,
                options(nostack, preserves_flags)
            );
        }
        (x87, mxcsr)
    }
}

impl Drop for FpControlGuard {
    fn drop(&mut self) {
        // SAFETY: This is the x87 control word saved from this thread.
        unsafe {
            asm!(
                "fldcw [{pointer}]",
                pointer = in(reg) &self.original_x87,
                options(nostack, preserves_flags)
            );
        }
        // SAFETY: This is the MXCSR control word saved from this thread.
        unsafe {
            asm!(
                "ldmxcsr [{pointer}]",
                pointer = in(reg) &self.original_mxcsr,
                options(nostack, preserves_flags)
            );
        }
    }
}

/// Set non-default x87 and MXCSR rounding controls on the current worker.
///
/// The routine context switch must preserve these control bits independently
/// of the native worker that resumes the continuation.
pub(crate) fn set_test_rounding_toward_zero() -> (u16, u32) {
    let mut x87 = 0_u16;
    let mut mxcsr = 0_u32;
    // SAFETY: Writes one fixed-size value to a valid local.
    unsafe {
        asm!(
            "fnstcw [{pointer}]",
            pointer = in(reg) &mut x87,
            options(nostack, preserves_flags)
        );
    }
    // SAFETY: Writes one fixed-size value to a valid local.
    unsafe {
        asm!(
            "stmxcsr [{pointer}]",
            pointer = in(reg) &mut mxcsr,
            options(nostack, preserves_flags)
        );
    }
    let expected_x87 = (x87 & !0x0c00) | 0x0c00;
    let expected_mxcsr = (mxcsr & !0x6000) | 0x6000;
    // SAFETY: Valid x87 control word derived from the current CPU state.
    unsafe {
        asm!(
            "fldcw [{pointer}]",
            pointer = in(reg) &expected_x87,
            options(nostack, preserves_flags)
        );
    }
    // SAFETY: Valid MXCSR control word derived from the current CPU state.
    unsafe {
        asm!(
            "ldmxcsr [{pointer}]",
            pointer = in(reg) &expected_mxcsr,
            options(nostack, preserves_flags)
        );
    }
    (expected_x87, expected_mxcsr)
}

/// Read the current worker's x87 and MXCSR control words.
pub(crate) fn read_test_control_words() -> (u16, u32) {
    let mut x87 = 0_u16;
    let mut mxcsr = 0_u32;
    // SAFETY: Writes one fixed-size value to a valid local.
    unsafe {
        asm!(
            "fnstcw [{pointer}]",
            pointer = in(reg) &mut x87,
            options(nostack, preserves_flags)
        );
    }
    // SAFETY: Writes one fixed-size value to a valid local.
    unsafe {
        asm!(
            "stmxcsr [{pointer}]",
            pointer = in(reg) &mut mxcsr,
            options(nostack, preserves_flags)
        );
    }
    (x87, mxcsr)
}
