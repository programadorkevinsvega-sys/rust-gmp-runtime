use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::queue::WorkItem;

pub(super) const SOURCE_BATCH_SIZE: usize = 8;

/// Shared peer-visible queue. Its atomic depth keeps owner-side telemetry off
/// the mutex-protected stealing path.
pub(super) struct StealableQueue {
    items: Mutex<VecDeque<WorkItem>>,
    depth: AtomicUsize,
}

impl StealableQueue {
    fn new() -> Self {
        Self {
            items: Mutex::new(VecDeque::with_capacity(SOURCE_BATCH_SIZE)),
            depth: AtomicUsize::new(0),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.depth.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .capacity()
    }
}

/// A FIFO deque owned exclusively by its native worker.
pub(in crate::machine) struct WorkerRunQueue {
    pub(super) local: VecDeque<WorkItem>,
    stealable: Arc<StealableQueue>,
}

impl WorkerRunQueue {
    pub(super) fn new() -> Self {
        Self {
            local: VecDeque::with_capacity(SOURCE_BATCH_SIZE),
            stealable: Arc::new(StealableQueue::new()),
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

    /// Reads both queue depths without taking the stealable-queue mutex.
    pub(super) fn depth(&self) -> usize {
        self.local.len().saturating_add(self.stealable.len())
    }

    pub(super) fn is_stealable_empty(&self) -> bool {
        self.stealable.len() == 0
    }

    pub(super) fn reclaim_stealable(&mut self) {
        let mut guard = self
            .stealable
            .items
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.local.append(&mut guard);
        self.stealable.depth.store(0, Ordering::Release);
    }

    pub(super) fn stealer(&self) -> Arc<StealableQueue> {
        Arc::clone(&self.stealable)
    }

    pub(super) fn steal_batch(
        &mut self,
        victim: &Arc<StealableQueue>,
    ) -> Option<(WorkItem, bool, usize)> {
        let mut guard = victim.items.lock().unwrap_or_else(PoisonError::into_inner);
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
        victim.depth.fetch_sub(batch_size, Ordering::AcqRel);
        first.map(|item| (item, !guard.is_empty(), batch_size))
    }

    #[cfg(test)]
    pub(super) fn offer_stealable(&mut self) -> usize {
        self.offer_stealable_with_minimum(true)
    }

    pub(super) fn offer_stealable_with_minimum(&mut self, minimum_one: bool) -> usize {
        if self.local.is_empty() {
            return 0;
        }
        let mut guard = self
            .stealable
            .items
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let available = SOURCE_BATCH_SIZE.saturating_sub(guard.len());
        let half = self.local.len() / 2;
        let requested = if minimum_one { half.max(1) } else { half };
        let offered_count = requested.min(available);
        if offered_count == 0 {
            return 0;
        }
        let split = self.local.len() - offered_count;
        for item in self.local.drain(split..) {
            guard.push_back(item);
        }
        self.stealable
            .depth
            .fetch_add(offered_count, Ordering::Release);
        offered_count
    }
}

/// Peer-stealer topology shared with every native worker.
#[derive(Clone)]
pub(in crate::machine) struct WorkerTopology {
    pub(super) stealers: Vec<Arc<StealableQueue>>,
}

impl WorkerTopology {
    pub(super) fn from_queues(queues: &[WorkerRunQueue]) -> Self {
        Self {
            stealers: queues.iter().map(|queue| queue.stealer()).collect(),
        }
    }
}
