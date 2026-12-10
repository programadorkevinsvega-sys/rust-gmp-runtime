use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub(super) struct WorkerQueueMetrics {
    local_queue_pops: AtomicU64,
    injector_batches: AtomicU64,
    steal_attempts: AtomicU64,
    steal_successes: AtomicU64,
    steal_failures: AtomicU64,
    migrated_dispatches: AtomicU64,
}

pub(super) struct WorkerQueueSnapshot {
    pub(super) local_queue_pops: u64,
    pub(super) injector_batches: u64,
    pub(super) steal_attempts: u64,
    pub(super) steal_successes: u64,
    pub(super) steal_failures: u64,
    pub(super) migrated_dispatches: u64,
}

impl WorkerQueueMetrics {
    pub(super) fn record_local_pop(&self) {
        self.local_queue_pops.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_injector_batch(&self) {
        self.injector_batches.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_steal_attempt(&self) {
        self.steal_attempts.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_steal_success(&self) {
        self.steal_successes.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_steal_failure(&self) {
        self.steal_failures.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn record_migration(&self) {
        self.migrated_dispatches.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn snapshot(&self) -> WorkerQueueSnapshot {
        WorkerQueueSnapshot {
            local_queue_pops: self.local_queue_pops.load(Ordering::Relaxed),
            injector_batches: self.injector_batches.load(Ordering::Relaxed),
            steal_attempts: self.steal_attempts.load(Ordering::Relaxed),
            steal_successes: self.steal_successes.load(Ordering::Relaxed),
            steal_failures: self.steal_failures.load(Ordering::Relaxed),
            migrated_dispatches: self.migrated_dispatches.load(Ordering::Relaxed),
        }
    }
}
