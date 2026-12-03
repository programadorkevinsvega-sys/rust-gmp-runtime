use crate::platform::memory::{self, Access};
use crate::stack::StackError;

#[derive(Debug)]
pub(super) struct Mapping {
    base: usize,
    length: usize,
}

impl Mapping {
    pub(super) fn reserve(length: usize) -> Result<Self, StackError> {
        let address = memory::reserve_with_operation(length, "mmap(block arena)")
            .map_err(crate::stack::protection::dispatch::map_error)?;
        Ok(Self {
            base: address.as_ptr() as usize,
            length,
        })
    }

    pub(super) fn release(&mut self) -> Result<(), StackError> {
        if self.base == 0 {
            return Err(StackError::MetricsOverflow);
        }
        memory::release_address(self.base, self.length, "munmap(block arena)")
            .map_err(crate::stack::protection::dispatch::map_error)?;
        self.base = 0;
        Ok(())
    }

    pub(super) fn address(&self, offset: usize, length: usize) -> Result<usize, StackError> {
        self.checked_address(offset, length)
    }

    pub(super) fn enable_at(address: usize, length: usize) -> Result<(), StackError> {
        Self::protect_at(
            address,
            length,
            Access::ReadWrite,
            "mprotect(enable block slot)",
        )
    }

    pub(super) fn disable_at(address: usize, length: usize) -> Result<(), StackError> {
        Self::protect_at(
            address,
            length,
            Access::None,
            "mprotect(disable block slot)",
        )
    }

    pub(super) fn discard_at(address: usize, length: usize) -> Result<(), StackError> {
        if address == 0 || length == 0 {
            return Err(StackError::SizeOverflow);
        }
        memory::discard_range(address, length, "madvise(MADV_DONTNEED)")
            .map_err(crate::stack::protection::dispatch::map_error)
    }

    fn protect_at(
        address: usize,
        length: usize,
        access: Access,
        operation: &'static str,
    ) -> Result<(), StackError> {
        if address == 0 || length == 0 {
            return Err(StackError::SizeOverflow);
        }
        memory::protect_range(address, length, access, operation)
            .map_err(crate::stack::protection::dispatch::map_error)
    }

    fn checked_address(&self, offset: usize, length: usize) -> Result<usize, StackError> {
        let end = offset
            .checked_add(length)
            .filter(|end| *end <= self.length)
            .ok_or(StackError::SizeOverflow)?;
        self.base
            .checked_add(offset)
            .filter(|_| end > offset)
            .ok_or(StackError::SizeOverflow)
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        if self.base != 0 {
            if let Err(error) = self.release() {
                eprintln!("fatal: failed to release experimental block arena: {error}");
                std::process::abort();
            }
        }
    }
}
