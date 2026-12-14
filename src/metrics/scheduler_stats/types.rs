use crate::queue::QueueLockMetrics;

/// Cumulative queue-source selections and worker peer-steal operations.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueueSourceCounts {
    /// Compatibility field for the retired Processor-local Scheduler source; always zero.
    pub local: u64,
    /// Items selected from external injection.
    pub injection: u64,
    /// Items selected from the global queue.
    pub global: u64,
    /// Successful worker peer-steal operations; one operation may transfer a batch.
    pub stealing: u64,
    /// Suspended continuations selected for resumption.
    pub continuations: u64,
}

/// Cumulative claim and execution outcome counts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DispatchCounts {
    /// Dispatch claims attempted.
    pub attempted: u64,
    /// Dispatches completed.
    pub completed: u64,
    /// Dispatches failed.
    pub failed: u64,
}

/// Cumulative work-stealing outcomes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StealCounts {
    /// Victim probes attempted.
    pub attempted: u64,
    /// Victim probes that transferred work.
    pub successful: u64,
    /// Victim probes that found no work or failed.
    pub failed: u64,
}

/// Immutable queue-depth snapshot.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QueueDepths {
    /// Local runqueue depths in worker order.
    pub local: Vec<usize>,
    /// Global queue depth.
    pub global: usize,
    /// External injection queue depth.
    pub injection: usize,
    /// Suspended continuation depth.
    pub continuations: usize,
    /// Sum of all queue depths.
    pub total: usize,
}

/// Worker lifecycle and queue activity snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkerActivity {
    /// Workers in the parked or idle state.
    pub parked: usize,
    /// Workers currently executing.
    pub running: usize,
    /// Workers stopping or terminated.
    pub stopping_or_terminated: usize,
    /// Workers in a failed state.
    pub failed: usize,
    /// Workers still starting.
    pub starting: usize,
    /// Cumulative park transitions.
    pub park_transitions: u64,
    /// Cumulative wake transitions.
    pub wake_transitions: u64,
    /// Cumulative completed dispatches.
    pub completed_dispatches: u64,
    /// Tasks popped from local runqueues.
    pub local_queue_pops: u64,
    /// Successful injector batches drained.
    pub injector_batches: u64,
    /// Peer steal attempts.
    pub steal_attempts: u64,
    /// Successful peer steals.
    pub steal_successes: u64,
}

/// Immutable point-in-time scheduler metrics.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchedulerMetricsSnapshot {
    /// Current queue depths.
    pub queues: QueueDepths,
    /// Cumulative selection counts.
    pub selected: QueueSourceCounts,
    /// Cumulative dispatch outcomes.
    pub dispatches: DispatchCounts,
    /// Cumulative stealing outcomes.
    pub steals: StealCounts,
    /// Current worker activity.
    pub workers: WorkerActivity,
    /// Dispatch counts by Machine.
    pub dispatches_by_machine: Vec<u64>,
    /// Retired Processor-local queue metrics. Kept empty for source compatibility;
    /// production work queues are owned and measured by native workers.
    pub local_queue_locks: Vec<QueueLockMetrics>,
    /// Global queue lock metrics.
    pub global_queue_locks: QueueLockMetrics,
    /// Legacy scheduler injection-queue lock metrics; worker-ingress depth is reported separately.
    pub injection_queue_locks: QueueLockMetrics,
}
