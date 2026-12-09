//! Low-overhead, cumulative scheduler diagnostics.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::queue::QueueLockMetrics;

/// Cumulative work-selection counts by queue source.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueueSourceCounts {
    /// Items selected from Processor-local queues.
    pub local: u64,
    /// Items selected from the external injection queue.
    pub injection: u64,
    /// Items selected from the global queue.
    pub global: u64,
    /// Items transferred from another Processor by work stealing.
    pub stealing: u64,
    /// Suspended continuations selected for another execution slice.
    pub continuations: u64,
}

/// Cumulative dispatch outcomes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DispatchCounts {
    /// Items for which the Scheduler attempted to claim and dispatch a Routine.
    pub attempted: u64,
    /// Items whose execution completed successfully.
    pub completed: u64,
    /// Items that failed during claim, transport, or execution.
    pub failed: u64,
}

/// Cumulative work-stealing probe outcomes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StealCounts {
    /// Number of victim-queue probes performed by workers.
    pub attempted: u64,
    /// Number of probes that transferred a work item.
    pub successful: u64,
    /// Number of probes that found no item or returned an error.
    pub failed: u64,
}

/// Current queue occupancy, sampled independently from cumulative counters.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QueueDepths {
    /// Local queue lengths in stable Processor ID order.
    pub local: Vec<usize>,
    /// Number of items waiting in the global queue.
    pub global: usize,
    /// Number of items waiting in the injection queue.
    pub injection: usize,
    /// Number of scheduler-owned suspended continuations awaiting another slice.
    pub continuations: usize,
    /// Sum of all sampled queue lengths.
    pub total: usize,
}

/// Current worker activity sampled from Machine lifecycle snapshots.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkerActivity {
    /// Workers idle and available for a command (including blocked receivers).
    pub parked: usize,
    /// Workers currently executing a Routine.
    pub running: usize,
    /// Workers stopping or already terminated.
    pub stopping_or_terminated: usize,
    /// Workers whose lifecycle is failed.
    pub failed: usize,
    /// Workers still starting.
    pub starting: usize,
    /// Cumulative transitions into the parked/idle state across workers.
    pub park_transitions: u64,
    /// Cumulative command wake-ups across workers.
    pub wake_transitions: u64,
    /// Cumulative completed Routine dispatches across workers.
    pub completed_dispatches: u64,
    /// Tasks popped from worker-owned local deques.
    pub local_queue_pops: u64,
    /// Successful external-injector batches drained into local deques.
    pub injector_batches: u64,
    /// Peer work-stealing attempts.
    pub steal_attempts: u64,
    /// Successful peer work-stealing transfers.
    pub steal_successes: u64,
}

/// Immutable point-in-time diagnostics for the Scheduler.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchedulerMetricsSnapshot {
    /// Current queue occupancy.
    pub queues: QueueDepths,
    /// Cumulative selection counts.
    pub selected: QueueSourceCounts,
    /// Cumulative dispatch outcomes.
    pub dispatches: DispatchCounts,
    /// Cumulative work-stealing probe outcomes.
    pub steals: StealCounts,
    /// Current worker activity.
    pub workers: WorkerActivity,
    /// Cumulative dispatch count for each Machine in stable Machine ID order.
    pub dispatches_by_machine: Vec<u64>,
    /// Cumulative mutex contention for the local queues, in Processor ID order.
    pub local_queue_locks: Vec<QueueLockMetrics>,
    /// Cumulative mutex contention for the shared global queue.
    pub global_queue_locks: QueueLockMetrics,
    /// Cumulative mutex contention for the shared injection queue.
    pub injection_queue_locks: QueueLockMetrics,
}

#[derive(Debug, Default)]
pub(crate) struct SchedulerStats {
    local: AtomicU64,
    injection: AtomicU64,
    global: AtomicU64,
    stealing: AtomicU64,
    continuations: AtomicU64,
    attempted: AtomicU64,
    completed: AtomicU64,
    failed: AtomicU64,
    steal_attempted: AtomicU64,
    steal_successful: AtomicU64,
    steal_failed: AtomicU64,
    machines: Vec<AtomicU64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum QueueSource {
    Local,
    Injection,
    Global,
    Stealing,
    Continuation,
}

impl SchedulerStats {
    pub(crate) fn new(machine_count: usize) -> Self {
        Self {
            machines: (0..machine_count).map(|_| AtomicU64::new(0)).collect(),
            ..Self::default()
        }
    }

    pub(crate) fn selected(&self, source: QueueSource) {
        let counter = match source {
            QueueSource::Local => &self.local,
            QueueSource::Injection => &self.injection,
            QueueSource::Global => &self.global,
            QueueSource::Stealing => &self.stealing,
            QueueSource::Continuation => &self.continuations,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn attempted(&self, machine_index: usize) {
        self.attempted.fetch_add(1, Ordering::Relaxed);
        if let Some(counter) = self.machines.get(machine_index) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn completed(&self) {
        self.completed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn failed(&self) {
        self.failed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn steal_attempted(&self) {
        self.steal_attempted.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn steal_successful(&self) {
        self.steal_successful.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn steal_failed(&self) {
        self.steal_failed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> (QueueSourceCounts, DispatchCounts, StealCounts, Vec<u64>) {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        (
            QueueSourceCounts {
                local: load(&self.local),
                injection: load(&self.injection),
                global: load(&self.global),
                stealing: load(&self.stealing),
                continuations: load(&self.continuations),
            },
            DispatchCounts {
                attempted: load(&self.attempted),
                completed: load(&self.completed),
                failed: load(&self.failed),
            },
            StealCounts {
                attempted: load(&self.steal_attempted),
                successful: load(&self.steal_successful),
                failed: load(&self.steal_failed),
            },
            self.machines.iter().map(load).collect(),
        )
    }
}
