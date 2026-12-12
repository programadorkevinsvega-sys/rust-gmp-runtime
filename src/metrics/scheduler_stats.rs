//! Low-overhead, cumulative scheduler diagnostics.

use std::sync::atomic::{AtomicU64, Ordering};

#[path = "scheduler_stats/types.rs"]
mod types;

pub use types::{
    DispatchCounts, QueueDepths, QueueSourceCounts, SchedulerMetricsSnapshot, StealCounts,
    WorkerActivity,
};

#[derive(Debug, Default)]
pub(crate) struct SchedulerStats {
    injection: AtomicU64,
    global: AtomicU64,
    continuations: AtomicU64,
    attempted: AtomicU64,
    completed: AtomicU64,
    failed: AtomicU64,
    machines: Vec<AtomicU64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum QueueSource {
    Injection,
    Global,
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
            QueueSource::Injection => &self.injection,
            QueueSource::Global => &self.global,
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

    pub(crate) fn snapshot(&self) -> (QueueSourceCounts, DispatchCounts, StealCounts, Vec<u64>) {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        (
            QueueSourceCounts {
                // Kept as a zero-valued compatibility field: Processor-local
                // queues are not a Scheduler worker-selection source.
                local: 0,
                injection: load(&self.injection),
                global: load(&self.global),
                stealing: 0,
                continuations: load(&self.continuations),
            },
            DispatchCounts {
                attempted: load(&self.attempted),
                completed: load(&self.completed),
                failed: load(&self.failed),
            },
            StealCounts::default(),
            self.machines.iter().map(load).collect(),
        )
    }
}
