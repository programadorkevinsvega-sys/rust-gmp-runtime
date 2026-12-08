//! Minimal allocation counter for the isolated stackful migration benchmark.
#![expect(
    unsafe_code,
    reason = "the benchmark installs a counting wrapper around the system allocator"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

pub static ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static ALLOCATION_BYTES: AtomicUsize = AtomicUsize::new(0);
pub static REALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);

struct CountingSystem;

unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
            ALLOCATION_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let resized = unsafe { System.realloc(pointer, layout, new_size) };
        if !resized.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
            ALLOCATION_BYTES.fetch_add(new_size, Ordering::Relaxed);
            REALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        resized
    }
}

#[global_allocator]
static GLOBAL: CountingSystem = CountingSystem;

/// Clears setup allocations so per-dispatch counters cover only the measured loop.
pub fn reset() {
    ALLOCATION_CALLS.store(0, Ordering::Relaxed);
    ALLOCATION_BYTES.store(0, Ordering::Relaxed);
    REALLOCATION_CALLS.store(0, Ordering::Relaxed);
}
