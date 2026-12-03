use std::ffi::{c_int, c_long, c_void};
use std::io;
use std::ptr::{self, NonNull};

use super::{Access, MemoryError};

const SC_PAGESIZE: c_int = 30;
const PROT_NONE: c_int = 0;
const PROT_READ: c_int = 0x1;
const PROT_WRITE: c_int = 0x2;
const MAP_PRIVATE: c_int = 0x02;
const MAP_ANONYMOUS: c_int = 0x20;
#[cfg(feature = "allocator-benchmark")]
const MADV_DONTNEED: c_int = 4;

// SAFETY: These declarations match the Linux C ABI. Every range is validated
// by the Stack owner and each successful reservation has one RAII owner.
unsafe extern "C" {
    fn sysconf(name: c_int) -> c_long;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        file_descriptor: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn mprotect(address: *mut c_void, length: usize, protection: c_int) -> c_int;
    #[cfg(feature = "allocator-benchmark")]
    fn madvise(address: *mut c_void, length: usize, advice: c_int) -> c_int;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
}

pub(super) fn page_size() -> Result<usize, MemoryError> {
    // SAFETY: sysconf reads a process setting and retains no pointer.
    let value = unsafe { sysconf(SC_PAGESIZE) };
    if value <= 0 {
        return Err(MemoryError::InvalidSystemValue {
            operation: "sysconf(_SC_PAGESIZE)",
            value: value as i64,
        });
    }
    usize::try_from(value).map_err(|source| MemoryError::IntegerConversion {
        operation: "sysconf(_SC_PAGESIZE) result",
        source,
    })
}

pub(super) fn reserve(
    length: usize,
    operation: &'static str,
) -> Result<NonNull<u8>, MemoryError> {
    // SAFETY: null is an address hint; the successful anonymous mapping is owned by caller.
    let address = unsafe {
        mmap(
            ptr::null_mut(),
            length,
            PROT_NONE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    if address as usize == usize::MAX {
        return Err(MemoryError::SystemCall {
            operation,
            source: io::Error::last_os_error(),
        });
    }
    match NonNull::new(address.cast::<u8>()) {
        Some(address) => Ok(address),
        None => {
            let original = MemoryError::InvalidSystemValue {
                operation,
                value: 0,
            };
            match release(0, length, "munmap(null mapping)") {
                Ok(()) => Err(original),
                Err(cleanup) => Err(MemoryError::CleanupAfterFailure {
                    original: Box::new(original),
                    cleanup: Box::new(cleanup),
                }),
            }
        }
    }
}

pub(super) fn protect(
    address: usize,
    length: usize,
    access: Access,
    operation: &'static str,
) -> Result<(), MemoryError> {
    let protection = match access {
        #[cfg(feature = "allocator-benchmark")]
        Access::None => PROT_NONE,
        Access::ReadWrite => PROT_READ | PROT_WRITE,
    };
    // SAFETY: caller owns the live mapping and validates this page-aligned subrange.
    let result = unsafe { mprotect(address as *mut c_void, length, protection) };
    if result == 0 {
        return Ok(());
    }
    if result == -1 {
        return Err(MemoryError::SystemCall {
            operation,
            source: io::Error::last_os_error(),
        });
    }
    Err(MemoryError::InvalidSystemValue {
        operation,
        value: i64::from(result),
    })
}

pub(super) fn release(
    address: usize,
    length: usize,
    operation: &'static str,
) -> Result<(), MemoryError> {
    // SAFETY: caller transfers the exact reservation to be released.
    let result = unsafe { munmap(address as *mut c_void, length) };
    if result == 0 {
        return Ok(());
    }
    if result == -1 {
        return Err(MemoryError::CleanupFailure {
            operation,
            source: io::Error::last_os_error(),
        });
    }
    Err(MemoryError::InvalidSystemValue {
        operation,
        value: i64::from(result),
    })
}

#[cfg(feature = "allocator-benchmark")]
pub(super) fn discard(
    address: usize,
    length: usize,
    operation: &'static str,
) -> Result<(), MemoryError> {
    // SAFETY: caller identifies a page-aligned subrange of its live reservation.
    let result = unsafe { madvise(address as *mut c_void, length, MADV_DONTNEED) };
    if result == 0 {
        return Ok(());
    }
    Err(MemoryError::SystemCall {
        operation,
        source: io::Error::last_os_error(),
    })
}

#[cfg(test)]
mod tests {
    use super::{MemoryError, page_size, protect, release, reserve};
    use crate::platform::memory::Access;

    #[test]
    fn reports_release_syscall_failure() {
        assert!(matches!(
            release(1, 4096, "munmap(test)"),
            Err(MemoryError::CleanupFailure { .. })
        ));
    }

    #[test]
    fn reserves_and_releases_a_real_mapping() -> Result<(), MemoryError> {
        let page = page_size()?;
        let base = reserve(page, "mmap(test)")?;
        release(base.as_ptr() as usize, page, "munmap(test)")
    }

    #[test]
    fn reports_protection_failure_for_unaligned_range() -> Result<(), MemoryError> {
        let page = page_size()?;
        let base = reserve(page * 2, "mmap(test)")?;
        let result = protect(
            base.as_ptr() as usize + 1,
            page,
            Access::ReadWrite,
            "mprotect(test)",
        );
        release(base.as_ptr() as usize, page * 2, "munmap(test)")?;
        assert!(matches!(result, Err(MemoryError::SystemCall { .. })));
        Ok(())
    }
}
