#[path = "counting_allocator.rs"]
mod counting_allocator;

pub use counting_allocator::*;

/// Resets per-process allocation measurements before the migration benchmark.
pub fn reset() {
    ALLOCATION_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    ALLOCATION_BYTES.store(0, std::sync::atomic::Ordering::Relaxed);
    REALLOCATION_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
}
