use super::STAGE_COUNT;

/// A snapshot of allocations observed in one worker and dispatch stage.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StageSnapshot {
    /// Successful allocation and reallocation calls.
    pub calls: usize,
    /// Total requested bytes across those calls.
    pub bytes: usize,
    /// Successful reallocations included in `calls`.
    pub reallocations: usize,
}

/// Per-worker allocation data. The worker index identifies its native worker
/// thread because each Machine is permanently bound to one OS thread.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerSnapshot {
    /// Zero-based Machine/worker index.
    pub worker_index: usize,
    /// Counters in stage-enum order; scheduler-only stages remain zero.
    pub stages: [StageSnapshot; STAGE_COUNT],
}

/// A point-in-time copy of the allocation counters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllocationSnapshot {
    /// Per-native-worker counters.
    pub workers: Vec<WorkerSnapshot>,
    /// Scheduler-pump thread counters, in stage-enum order.
    pub scheduler_stages: [StageSnapshot; STAGE_COUNT],
    /// Allocations made outside an instrumented scheduler or worker stage.
    pub unclassified: StageSnapshot,
}
