use std::ptr::NonNull;

use super::super::error::StackError;
use crate::platform::memory::{self, MemoryError};

pub(in crate::stack) fn page_size() -> Result<usize, StackError> {
    memory::page_size().map_err(map_error)
}

pub(in crate::stack) fn reserve(length: usize) -> Result<NonNull<u8>, StackError> {
    memory::reserve(length).map_err(map_error)
}

pub(in crate::stack) fn enable_stack(
    base: NonNull<u8>,
    guard_size: usize,
    usable_size: usize,
) -> Result<(), StackError> {
    memory::enable_stack(base, guard_size, usable_size).map_err(map_error)
}

pub(in crate::stack) fn release(base: NonNull<u8>, length: usize) -> Result<(), StackError> {
    memory::release(base, length).map_err(map_error)
}

pub(in crate::stack) fn map_error(error: MemoryError) -> StackError {
    match error {
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        MemoryError::UnsupportedPlatform => StackError::UnsupportedPlatform,
        MemoryError::InvalidSystemValue { operation, value } => {
            StackError::InvalidSystemValue { operation, value }
        }
        MemoryError::SystemCall { operation, source } => {
            StackError::SystemCall { operation, source }
        }
        MemoryError::CleanupFailure { operation, source } => {
            StackError::CleanupFailure { operation, source }
        }
        MemoryError::IntegerConversion { operation, source } => {
            StackError::IntegerConversion { operation, source }
        }
        MemoryError::CleanupAfterFailure { original, cleanup } => {
            StackError::CleanupAfterFailure {
                original: Box::new(map_error(*original)),
                cleanup: Box::new(map_error(*cleanup)),
            }
        }
    }
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::{enable_stack, page_size, release, reserve};
    use crate::stack::StackError;

    #[test]
    fn reports_mprotect_failure_for_unaligned_range() -> Result<(), StackError> {
        let page_size = page_size()?;
        let reservation_size = page_size * 2;
        let base = reserve(reservation_size)?;
        let result = enable_stack(base, 1, page_size);
        release(base, reservation_size)?;

        assert!(matches!(
            result,
            Err(StackError::SystemCall {
                operation: "mprotect",
                ..
            })
        ));
        Ok(())
    }
}
