#[expect(
    dead_code,
    reason = "support module is shared by benchmark targets with different measurement paths"
)]
#[path = "counting_allocator.rs"]
mod counting_allocator;

pub use counting_allocator::{
    ALLOCATION_BYTES, ALLOCATION_CALLS, REALLOCATION_CALLS, configure_allocation_counting,
};

/// Resets per-process allocation measurements before the migration benchmark.
pub fn reset() {
    ALLOCATION_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
    ALLOCATION_BYTES.store(0, std::sync::atomic::Ordering::Relaxed);
    REALLOCATION_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
}
