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
    /// Successful queue push operations.
    pub push_operations: u64,
    /// Successful queue pop operations.
    pub pop_operations: u64,
    /// Successful work-steal operations.
    pub steal_operations: u64,
    /// Cumulative push duration when scheduler-instrumentation is enabled.
    pub push_ns_total: u64,
    /// Cumulative pop duration when scheduler-instrumentation is enabled.
    pub pop_ns_total: u64,
    /// Cumulative steal duration when scheduler-instrumentation is enabled.
    pub steal_ns_total: u64,
}
