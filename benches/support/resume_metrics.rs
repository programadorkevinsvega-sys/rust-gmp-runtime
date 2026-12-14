use std::sync::atomic::AtomicUsize;

#[path = "resume_metrics/measure.rs"]
mod measure;
pub use measure::measure_sample;

pub static ROUTINES_STARTED: AtomicUsize = AtomicUsize::new(0);
pub static ROUTINES_RESUMED: AtomicUsize = AtomicUsize::new(0);
pub static ROUTINES_COMPLETED: AtomicUsize = AtomicUsize::new(0);
/// Serial benchmark gate: 1 starts the routine, each later value releases one resume.
pub static RESUME_GATE: AtomicUsize = AtomicUsize::new(0);

pub fn percentile(sorted: &[u128], percentile: usize) -> u128 {
    let rank = sorted.len().saturating_mul(percentile).div_ceil(100);
    sorted[rank.saturating_sub(1)]
}

#[derive(Clone, Copy, Debug)]
pub struct StackMetricsBaseline {
    pub allocations: u64,
    pub mmap_calls: u64,
    pub mprotect_calls: u64,
}
