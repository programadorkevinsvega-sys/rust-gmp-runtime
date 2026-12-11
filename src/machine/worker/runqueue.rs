use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::queue::WorkItem;
use crate::routine::RoutineId;

pub(super) const SOURCE_BATCH_SIZE: usize = 8;

/// A FIFO deque owned exclusively by its native worker.
pub(in crate::machine) struct WorkerRunQueue {
    pub(super) local: VecDeque<WorkItem>,
    stealable: Arc<Mutex<VecDeque<WorkItem>>>,
}

impl WorkerRunQueue {
    pub(super) fn new() -> Self {
        Self {
            local: VecDeque::with_capacity(SOURCE_BATCH_SIZE),
            stealable: Arc::new(Mutex::new(VecDeque::with_capacity(SOURCE_BATCH_SIZE))),
        }
    }

    pub(super) fn push_owner(&mut self, item: WorkItem) {
        self.local.push_back(item);
    }

    pub(super) fn pop_owner(&mut self) -> Option<WorkItem> {
        self.local.pop_front()
    }

    pub(super) fn is_owner_empty(&self) -> bool {
        self.local.is_empty()
    }

    pub(super) fn reclaim_stealable(&mut self) {
        let mut guard = self
            .stealable
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.local.append(&mut guard);
    }

    pub(super) fn stealer(&self) -> Arc<Mutex<VecDeque<WorkItem>>> {
        Arc::clone(&self.stealable)
    }

    pub(super) fn steal_batch(
        &mut self,
        victim: &Arc<Mutex<VecDeque<WorkItem>>>,
    ) -> Option<(WorkItem, bool)> {
        let mut guard = victim.lock().unwrap_or_else(PoisonError::into_inner);
        let available = guard.len();
        if available == 0 {
            return None;
        }
        let batch_size = available / 2 + available % 2;
        let mut first = None;
        for _ in 0..batch_size {
            match guard.pop_front() {
                Some(item) if first.is_none() => first = Some(item),
                Some(item) => self.local.push_back(item),
                None => break,
            }
        }
        first.map(|item| (item, !guard.is_empty()))
    }

    pub(super) fn offer_stealable(&mut self) -> usize {
        if self.local.len() < 2 {
            return 0;
        }
        let mut guard = self
            .stealable
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let available = SOURCE_BATCH_SIZE.saturating_sub(guard.len());
        let offered_count = (self.local.len() / 2 + self.local.len() % 2).min(available);
        if offered_count == 0 {
            return 0;
        }
        let split = self.local.len() - offered_count;
        for item in self.local.drain(split..) {
            guard.push_back(item);
        }
        offered_count
    }
}

/// Worker-owned ingress shard with read access to the complete sharded topology.
///
/// Producers can append only to this handle's shard. Every worker can drain any
/// shard, starting from its own shard and rotating the first probe between batches.
#[derive(Clone)]
pub(in crate::machine) struct WorkerInjector {
    shards: Arc<Vec<Arc<Mutex<VecDeque<WorkItem>>>>>,
    owned_shard: usize,
    next_shard: Arc<AtomicUsize>,
}

impl WorkerInjector {
    pub(super) fn new() -> Self {
        let shards: Arc<Vec<Arc<Mutex<VecDeque<WorkItem>>>>> = Arc::new(vec![Arc::new(
            Mutex::new(VecDeque::with_capacity(SOURCE_BATCH_SIZE)),
        )]);
        Self {
            shards,
            owned_shard: 0,
            next_shard: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Creates one independent publication shard and one consumer handle per worker.
    pub(super) fn for_workers(worker_count: usize) -> Vec<Self> {
        assert!(worker_count > 0, "injector topology requires at least one worker");
        if worker_count == 1 {
            return vec![Self::new()];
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
            })
            .collect()
    }

    /// Publishes only to the shard assigned to this worker handle.
    pub(super) fn push(&self, item: WorkItem) {
        let mut guard = self.shards[self.owned_shard]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.push_back(item);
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
            return drained;
        }
        0
    }

    /// Reports whether every worker-owned ingress shard is empty.
    pub(super) fn is_empty(&self) -> bool {
        self.shards.iter().all(|shard| {
            shard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
        })
    }

    /// Removes a failed publication only from the publishing worker's own shard.
    pub(super) fn remove(&self, routine_id: RoutineId) -> Option<WorkItem> {
        let mut guard = self.shards[self.owned_shard]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let position = guard.iter().position(|item| item.routine_id() == routine_id)?;
        guard.remove(position)
    }
}

/// Peer-stealer topology shared with every native worker.
#[derive(Clone)]
pub(in crate::machine) struct WorkerTopology {
    pub(super) stealers: Vec<Arc<Mutex<VecDeque<WorkItem>>>>,
}

impl WorkerTopology {
    pub(super) fn from_queues(queues: &[WorkerRunQueue]) -> Self {
        Self {
            stealers: queues.iter().map(|queue| queue.stealer()).collect(),
        }
    }
}
