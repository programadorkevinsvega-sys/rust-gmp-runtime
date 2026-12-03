//! Operating-system virtual-memory primitives used by the stack allocator.
use std::io;
use std::ptr::NonNull;

#[derive(Debug)]
pub(crate) enum MemoryError {
    UnsupportedPlatform,
    InvalidSystemValue { operation: &'static str, value: i64 },
    SystemCall { operation: &'static str, source: io::Error },
    CleanupFailure { operation: &'static str, source: io::Error },
    IntegerConversion { operation: &'static str, source: std::num::TryFromIntError },
    CleanupAfterFailure { original: Box<Self>, cleanup: Box<Self> },
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux_x86_64 {
    use std::ffi::{c_int, c_long, c_void};
    use std::io;
    use std::ptr::{self, NonNull};

    use super::MemoryError;

    const SC_PAGESIZE: c_int = 30;
    const PROT_NONE: c_int = 0;
    const PROT_READ: c_int = 0x1;
    const PROT_WRITE: c_int = 0x2;
    const MAP_PRIVATE: c_int = 0x02;
    const MAP_ANONYMOUS: c_int = 0x20;

    // SAFETY: These declarations match the Linux C ABI. Call sites validate
    // lengths and retain unique ownership of every successful mapping.
    unsafe extern "C" {
        fn sysconf(name: c_int) -> c_long;
        fn mmap(address: *mut c_void, length: usize, protection: c_int, flags: c_int,
            file_descriptor: c_int, offset: i64) -> *mut c_void;
        fn mprotect(address: *mut c_void, length: usize, protection: c_int) -> c_int;
        fn munmap(address: *mut c_void, length: usize) -> c_int;
    }

    pub(super) fn page_size() -> Result<usize, MemoryError> {
        // SAFETY: sysconf reads a process setting and retains no pointer.
        let value = unsafe { sysconf(SC_PAGESIZE) };
        if value <= 0 {
            return Err(MemoryError::InvalidSystemValue {
                operation: "sysconf(_SC_PAGESIZE)", value: value as i64,
            });
        }
        usize::try_from(value).map_err(|source| MemoryError::IntegerConversion {
            operation: "sysconf(_SC_PAGESIZE) result", source,
        })
    }

    pub(super) fn reserve(length: usize) -> Result<NonNull<u8>, MemoryError> {
        // SAFETY: null is an address hint; length is checked by Stack and the
        // successful anonymous private mapping is owned by the caller.
        let address = unsafe {
            mmap(ptr::null_mut(), length, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)
        };
        if address as usize == usize::MAX {
            return Err(MemoryError::SystemCall {
                operation: "mmap", source: io::Error::last_os_error(),
            });
        }
        match NonNull::new(address.cast::<u8>()) {
            Some(address) => Ok(address),
            None => {
                let original = MemoryError::InvalidSystemValue { operation: "mmap", value: 0 };
                match release_null_mapping(length) {
                    Ok(()) => Err(original),
                    Err(cleanup) => Err(MemoryError::CleanupAfterFailure {
                        original: Box::new(original), cleanup: Box::new(cleanup),
                    }),
                }
            }
        }
    }

    pub(super) fn enable_stack(
        base: NonNull<u8>, guard_size: usize, usable_size: usize,
    ) -> Result<(), MemoryError> {
        // SAFETY: base is a live mapping and guard_size/usable_size describe
        // page-aligned subranges within the reservation.
        let address = unsafe { base.as_ptr().add(guard_size) };
        // SAFETY: the range belongs to the live reservation and only its
        // access permissions are changed.
        let result = unsafe {
            mprotect(address.cast::<c_void>(), usable_size, PROT_READ | PROT_WRITE)
        };
        if result == -1 {
            return Err(MemoryError::SystemCall {
                operation: "mprotect", source: io::Error::last_os_error(),
            });
        }
        if result != 0 {
            return Err(MemoryError::InvalidSystemValue {
                operation: "mprotect", value: i64::from(result),
            });
        }
        Ok(())
    }

    pub(super) fn release(base: NonNull<u8>, length: usize) -> Result<(), MemoryError> {
        // SAFETY: base and length identify the unique live mapping returned by mmap.
        let result = unsafe { munmap(base.as_ptr().cast::<c_void>(), length) };
        check_release_result(result)
    }

    fn release_null_mapping(length: usize) -> Result<(), MemoryError> {
        // SAFETY: mmap returned a valid mapping at address zero; release its exact range.
        let result = unsafe { munmap(ptr::null_mut(), length) };
        check_release_result(result)
    }

    fn check_release_result(result: c_int) -> Result<(), MemoryError> {
        if result == 0 { return Ok(()); }
        if result == -1 {
            return Err(MemoryError::CleanupFailure {
                operation: "munmap", source: io::Error::last_os_error(),
            });
        }
        Err(MemoryError::InvalidSystemValue { operation: "munmap", value: i64::from(result) })
    }

    #[cfg(test)]
    mod tests {
        use super::{check_release_result, MemoryError};

        #[test]
        fn reports_release_syscall_failure() {
            assert!(matches!(check_release_result(-1),
                Err(MemoryError::CleanupFailure { operation: "munmap", .. })));
        }

        #[test]
        fn rejects_unexpected_release_result() {
            assert!(matches!(check_release_result(1),
                Err(MemoryError::InvalidSystemValue { operation: "munmap", value: 1 })));
        }

        #[test]
        fn reports_unaligned_unmap_as_cleanup_failure() {
            assert!(matches!(super::release(std::ptr::NonNull::dangling(), 4096),
                Err(MemoryError::CleanupFailure { operation: "munmap", .. })));
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn page_size() -> Result<usize, MemoryError> { linux_x86_64::page_size() }
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) fn page_size() -> Result<usize, MemoryError> { Err(MemoryError::UnsupportedPlatform) }

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn reserve(length: usize) -> Result<NonNull<u8>, MemoryError> {
    linux_x86_64::reserve(length)
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) fn reserve(_length: usize) -> Result<NonNull<u8>, MemoryError> {
    Err(MemoryError::UnsupportedPlatform)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn enable_stack(base: NonNull<u8>, guard: usize, usable: usize) -> Result<(), MemoryError> {
    linux_x86_64::enable_stack(base, guard, usable)
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) fn enable_stack(_base: NonNull<u8>, _guard: usize, _usable: usize) -> Result<(), MemoryError> {
    Err(MemoryError::UnsupportedPlatform)
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn release(base: NonNull<u8>, length: usize) -> Result<(), MemoryError> {
    linux_x86_64::release(base, length)
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) fn release(_base: NonNull<u8>, _length: usize) -> Result<(), MemoryError> {
    Err(MemoryError::UnsupportedPlatform)
}
