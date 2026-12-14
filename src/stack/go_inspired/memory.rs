use crate::platform::memory::{self, Access};
use crate::stack::StackError;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use super::metrics::AtomicMetrics;

#[derive(Debug)]
pub(super) struct SpanMapping {
    base: usize,
    length: usize,
    metrics: Arc<AtomicMetrics>,
    instrumented: bool,
    #[cfg(test)]
    fail_protect: AtomicBool,
    #[cfg(test)]
    fail_release: AtomicBool,
}

impl SpanMapping {
    #[cfg(test)]
    pub(super) fn fail_next_protection_for_test(&self) {
        self.fail_protect.store(true, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(super) fn fail_next_release_for_test(&self) {
        self.fail_release.store(true, Ordering::SeqCst);
    }

    pub(super) fn reserve(
        length: usize,
        metrics: Arc<AtomicMetrics>,
        instrumented: bool,
    ) -> Result<Self, StackError> {
        if length == 0 {
            return Err(StackError::InvalidSize {
                requested_bytes: length,
            });
        }
        let started = instrumented.then(Instant::now);
        let reservation = memory::reserve_with_operation(length, "mmap(Go-inspired stack span)");
        if let Some(started) = started {
            AtomicMetrics::record_elapsed(&metrics.mmap_ns, started);
            AtomicMetrics::record_call(&metrics.mmap_calls);
        }
        let address = reservation.map_err(crate::stack::protection::dispatch::map_error)?;
        Ok(Self {
            base: address.as_ptr() as usize,
            length,
            metrics,
            instrumented,
            #[cfg(test)]
            fail_protect: AtomicBool::new(false),
            #[cfg(test)]
            fail_release: AtomicBool::new(false),
        })
    }

    pub(super) fn bounds(&self) -> (usize, usize) {
        (self.base, self.length)
    }

    pub(super) fn slot_start(&self, index: usize, stride: usize) -> Result<usize, StackError> {
        let offset = index.checked_mul(stride).ok_or(StackError::SizeOverflow)?;
        let end = offset.checked_add(stride).ok_or(StackError::SizeOverflow)?;
        if end > self.length {
            return Err(StackError::SizeOverflow);
        }
        self.base
            .checked_add(offset)
            .ok_or(StackError::SizeOverflow)
    }

    pub(super) fn enable(
        &self,
        slot_start: usize,
        guard_size: usize,
        usable_size: usize,
    ) -> Result<(), StackError> {
        let start = slot_start
            .checked_add(guard_size)
            .ok_or(StackError::SizeOverflow)?;
        let end = start
            .checked_add(usable_size)
            .ok_or(StackError::SizeOverflow)?;
        let mapping_end = self
            .base
            .checked_add(self.length)
            .ok_or(StackError::SizeOverflow)?;
        if slot_start < self.base || end > mapping_end {
            return Err(StackError::SizeOverflow);
        }
        let started = self.instrumented.then(Instant::now);
        #[cfg(test)]
        let result = if self.fail_protect.swap(false, Ordering::SeqCst) {
            Err(StackError::SystemCall {
                operation: "mprotect(Go-inspired stack slot)",
                source: std::io::Error::other("injected test failure"),
            })
        } else {
            memory::protect_range(
                start,
                usable_size,
                Access::ReadWrite,
                "mprotect(Go-inspired stack slot)",
            )
            .map_err(crate::stack::protection::dispatch::map_error)
        };
        #[cfg(not(test))]
        let result = memory::protect_range(
            start,
            usable_size,
            Access::ReadWrite,
            "mprotect(Go-inspired stack slot)",
        )
        .map_err(crate::stack::protection::dispatch::map_error);
        if let Some(started) = started {
            AtomicMetrics::record_elapsed(&self.metrics.mprotect_ns, started);
            AtomicMetrics::record_call(&self.metrics.mprotect_calls);
        }
        result
    }

    pub(super) fn release(&mut self) -> Result<(), StackError> {
        if self.base == 0 {
            return Ok(());
        }
        #[cfg(test)]
        if self.fail_release.swap(false, Ordering::SeqCst) {
            return Err(StackError::SystemCall {
                operation: "munmap(Go-inspired stack span)",
                source: std::io::Error::other("injected test failure"),
            });
        }
        let started = self.instrumented.then(Instant::now);
        let result =
            memory::release_address(self.base, self.length, "munmap(Go-inspired stack span)")
                .map_err(crate::stack::protection::dispatch::map_error);
        if let Some(started) = started {
            AtomicMetrics::record_elapsed(&self.metrics.munmap_ns, started);
            AtomicMetrics::record_call(&self.metrics.munmap_calls);
        }
        if result.is_ok() {
            self.base = 0;
        }
        result
    }
}

impl Drop for SpanMapping {
    fn drop(&mut self) {
        if let Err(error) = self.release() {
            if let Err(metrics_error) = AtomicMetrics::add(&self.metrics.cleanup_failures, 1) {
                eprintln!(
                    "fatal: failed to account for Go-inspired span cleanup failure: {metrics_error}"
                );
            }
            eprintln!("fatal: failed to release Go-inspired stack span: {error}");
            std::process::abort();
        }
    }
}
