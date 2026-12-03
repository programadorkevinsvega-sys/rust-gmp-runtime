//! Platform-owned virtual-memory operations; callers retain allocation policy.
use std::ptr::NonNull;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Access { None, ReadWrite }

#[derive(Debug)]
pub(crate) enum MemoryError {
    UnsupportedPlatform,
    InvalidSystemValue { operation: &'static str, value: i64 },
    SystemCall { operation: &'static str, source: std::io::Error },
    CleanupFailure { operation: &'static str, source: std::io::Error },
    IntegerConversion { operation: &'static str, source: std::num::TryFromIntError },
    CleanupAfterFailure { original: Box<Self>, cleanup: Box<Self> },
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "memory/linux.rs"]
mod linux;

pub(crate) fn page_size() -> Result<usize, MemoryError> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { return linux::page_size(); }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    { Err(MemoryError::UnsupportedPlatform) }
}

pub(crate) fn reserve(length: usize) -> Result<NonNull<u8>, MemoryError> {
    reserve_with_operation(length, "mmap")
}

pub(crate) fn reserve_with_operation(
    length: usize, operation: &'static str,
) -> Result<NonNull<u8>, MemoryError> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { return linux::reserve(length, operation); }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    { let _ = (length, operation); Err(MemoryError::UnsupportedPlatform) }
}

pub(crate) fn enable_stack(
    base: NonNull<u8>, guard: usize, usable: usize,
) -> Result<(), MemoryError> {
    // SAFETY: Stack passes a live mapping and its checked guard offset.
    let address = unsafe { base.as_ptr().add(guard) } as usize;
    protect_range(address, usable, Access::ReadWrite, "mprotect")
}

pub(crate) fn protect_range(
    address: usize, length: usize, access: Access, operation: &'static str,
) -> Result<(), MemoryError> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { return linux::protect(address, length, access, operation); }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    { let _ = (address, length, access, operation); Err(MemoryError::UnsupportedPlatform) }
}

pub(crate) fn release(base: NonNull<u8>, length: usize) -> Result<(), MemoryError> {
    release_address(base.as_ptr() as usize, length, "munmap")
}

pub(crate) fn release_address(
    address: usize, length: usize, operation: &'static str,
) -> Result<(), MemoryError> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { return linux::release(address, length, operation); }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    { let _ = (address, length, operation); Err(MemoryError::UnsupportedPlatform) }
}

pub(crate) fn discard_range(
    address: usize, length: usize, operation: &'static str,
) -> Result<(), MemoryError> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { return linux::discard(address, length, operation); }
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    { let _ = (address, length, operation); Err(MemoryError::UnsupportedPlatform) }
}
