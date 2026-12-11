use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

#[derive(Debug, Default)]
pub(super) struct WorkerQueueMetrics {
    local_queue_pops: AtomicU64,
    injector_batches: AtomicU64,
    steal_attempts: AtomicU64,
    steal_successes: AtomicU64,
    steal_failures: AtomicU64,
    stolen_work_items: AtomicU64,
    migrated_dispatches: AtomicU64,
    execution_time_ns: AtomicU64,
    migrations_from_workers: Vec<AtomicU64>,
    runqueue_depth: AtomicUsize,
    runqueue_high_watermark: AtomicUsize,
}

pub(super) struct WorkerQueueSnapshot {
    pub(super) local_queue_pops: u64,
    pub(super) injector_batches: u64,
    pub(super) steal_attempts: u64,
    pub(super) steal_successes: u64,
    pub(super) steal_failures: u64,
    pub(super) stolen_work_items: u64,
    pub(super) migrated_dispatches: u64,
    pub(super) execution_time_ns: u64,
    pub(super) migrations_from_workers: Vec<u64>,
    pub(super) runqueue_depth: usize,
    pub(super) runqueue_high_watermark: usize,
}

impl WorkerQueueMetrics {
    pub(super) fn new(worker_count: usize) -> Self {
        Self {
            migrations_from_workers: (0..worker_count).map(|_| AtomicU64::new(0)).collect(),
            ..Self::default()
        }
    }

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

    pub(super) fn record_stolen_work_items(&self, count: u64) {
        self.stolen_work_items.fetch_add(count, Ordering::Relaxed);
    }

    pub(super) fn record_migration(&self, origin_worker: usize) {
        self.migrated_dispatches.fetch_add(1, Ordering::Relaxed);
        if let Some(counter) = self.migrations_from_workers.get(origin_worker) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn record_execution_time(&self, elapsed_ns: u64) {
        self.execution_time_ns
            .fetch_add(elapsed_ns, Ordering::Relaxed);
    }

    pub(super) fn record_runqueue_depth(&self, depth: usize) {
        self.runqueue_depth.store(depth, Ordering::Release);
        self.runqueue_high_watermark
            .fetch_max(depth, Ordering::Relaxed);
    }

    pub(super) fn snapshot(&self) -> WorkerQueueSnapshot {
        WorkerQueueSnapshot {
            local_queue_pops: self.local_queue_pops.load(Ordering::Relaxed),
            injector_batches: self.injector_batches.load(Ordering::Relaxed),
            steal_attempts: self.steal_attempts.load(Ordering::Relaxed),
            steal_successes: self.steal_successes.load(Ordering::Relaxed),
            steal_failures: self.steal_failures.load(Ordering::Relaxed),
            stolen_work_items: self.stolen_work_items.load(Ordering::Relaxed),
            migrated_dispatches: self.migrated_dispatches.load(Ordering::Relaxed),
            execution_time_ns: self.execution_time_ns.load(Ordering::Relaxed),
            migrations_from_workers: self
                .migrations_from_workers
                .iter()
                .map(|counter| counter.load(Ordering::Relaxed))
                .collect(),
            runqueue_depth: self.runqueue_depth.load(Ordering::Acquire),
            runqueue_high_watermark: self.runqueue_high_watermark.load(Ordering::Relaxed),
        }
    }
}
