use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::queue::WorkItem;
use crate::routine::RoutineId;

use super::runqueue::{SOURCE_BATCH_SIZE, WorkerRunQueue};

/// Worker-owned ingress shard with read access to the complete sharded topology.
///
/// Producers can append only to this handle's shard. Every worker can drain any
/// shard, starting from its own shard and rotating the first probe between batches.
#[derive(Clone)]
pub(in crate::machine) struct WorkerInjector {
    shards: Arc<Vec<Arc<Mutex<VecDeque<WorkItem>>>>>,
    owned_shard: usize,
    next_shard: Arc<AtomicUsize>,
    depth: Arc<AtomicUsize>,
    capacity: usize,
}

impl WorkerInjector {
    #[cfg(test)]
    pub(super) fn new() -> Self {
        Self::for_workers_with_capacity(1, usize::MAX).remove(0)
    }

    /// Creates one independent publication shard and one consumer handle per worker.
    #[cfg(test)]
    pub(super) fn for_workers(worker_count: usize) -> Vec<Self> {
        Self::for_workers_with_capacity(worker_count, usize::MAX)
    }

    pub(super) fn for_workers_with_capacity(worker_count: usize, capacity: usize) -> Vec<Self> {
        assert!(
            worker_count > 0,
            "injector topology requires at least one worker"
        );
        let capacity = capacity.max(1);
        let depth = Arc::new(AtomicUsize::new(0));
        if worker_count == 1 {
            let shards: Arc<Vec<Arc<Mutex<VecDeque<WorkItem>>>>> = Arc::new(vec![Arc::new(
                Mutex::new(VecDeque::with_capacity(capacity.min(SOURCE_BATCH_SIZE))),
            )]);
            return vec![Self {
                shards,
                owned_shard: 0,
                next_shard: Arc::new(AtomicUsize::new(0)),
                depth,
                capacity,
            }];
        }
        let shards: Arc<Vec<Arc<Mutex<VecDeque<WorkItem>>>>> = Arc::new(
            (0..worker_count)
                .map(|_| Arc::new(Mutex::new(VecDeque::with_capacity(SOURCE_BATCH_SIZE))))
                .collect(),
        );
        (0..worker_count)
            .map(|owned_shard| Self {
                shards: Arc::clone(&shards),
                owned_shard,
                next_shard: Arc::new(AtomicUsize::new(owned_shard)),
                depth: Arc::clone(&depth),
                capacity,
            })
            .collect()
    }

    /// Publishes only to the shard assigned to this worker handle.
    #[cfg(test)]
    pub(super) fn push(&self, item: WorkItem) {
        drop(self.try_push(item));
    }

    pub(super) fn try_push(&self, item: WorkItem) -> Result<(), WorkItem> {
        let mut depth = self.depth.load(Ordering::Relaxed);
        loop {
            if depth >= self.capacity {
                return Err(item);
            }
            match self.depth.compare_exchange_weak(
                depth,
                depth + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => depth = actual,
            }
        }
        let mut guard = self.shards[self.owned_shard]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.push_back(item);
        Ok(())
    }

    /// Drains one non-empty shard, rotating the first probe to avoid shard affinity.
    pub(super) fn drain(&self, local: &mut WorkerRunQueue, limit: usize) -> usize {
        let shard_count = self.shards.len();
        if limit == 0 || shard_count == 0 {
            return 0;
        }
        let start = self.next_shard.fetch_add(1, Ordering::Relaxed) % shard_count;
        for offset in 0..shard_count {
            let shard_index = (start + offset) % shard_count;
            let mut guard = self.shards[shard_index]
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if guard.is_empty() {
                continue;
            }
            let mut drained = 0usize;
            while drained < limit {
                let Some(item) = guard.pop_front() else {
                    break;
                };
                local.push_owner(item);
                drained += 1;
            }
            self.depth.fetch_sub(drained, Ordering::AcqRel);
            return drained;
        }
        0
    }

    /// Returns the aggregate depth across all ingress shards.
    pub(super) fn len(&self) -> usize {
        self.depth.load(Ordering::Acquire)
    }

    /// Drains every ingress shard after admission has closed and workers are quiescent.
    pub(super) fn drain_all(&self) -> Vec<WorkItem> {
        let mut pending = Vec::new();
        for shard in self.shards.iter() {
            pending.extend(
                shard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .drain(..),
            );
        }
        self.depth.store(0, Ordering::Release);
        pending
    }

    /// Reports whether every worker-owned ingress shard is empty.
    pub(super) fn is_empty(&self) -> bool {
        self.depth.load(Ordering::Acquire) == 0
    }

    /// Removes a failed publication only from the publishing worker's own shard.
    pub(super) fn remove(&self, routine_id: RoutineId) -> Option<WorkItem> {
        let mut guard = self.shards[self.owned_shard]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let position = guard
            .iter()
            .position(|item| item.routine_id() == routine_id)?;
        let item = guard.remove(position);
        if item.is_some() {
            self.depth.fetch_sub(1, Ordering::AcqRel);
        }
        item
    }
}

impl super::Worker {
    pub(in crate::machine) fn injected_work_len(&self) -> usize {
        self.injector.len()
    }

    pub(in crate::machine) fn drain_injected_work(&self) -> Vec<WorkItem> {
        self.injector.drain_all()
    }
}
