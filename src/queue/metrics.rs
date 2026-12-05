/// Cumulative synchronization measurements for one queue.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueueLockMetrics {
    /// Number of successful lock acquisitions.
    pub acquisitions: u64,
    /// Number of acquisitions that found the mutex already held.
    pub contended_acquisitions: u64,
    /// Total time spent waiting after a contended try-lock.
    pub wait_ns_total: u64,
    /// Longest observed wait after a contended try-lock since queue creation.
    pub wait_ns_max: u64,
}
