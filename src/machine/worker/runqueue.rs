use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::queue::WorkItem;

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

/// Shared ingress for tasks published by external producers.
#[derive(Clone)]
pub(in crate::machine) struct WorkerInjector(pub(super) Arc<Mutex<VecDeque<WorkItem>>>);

impl WorkerInjector {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(VecDeque::new())))
    }

    pub(super) fn push(&self, item: WorkItem) {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.push_back(item);
    }

    pub(super) fn drain(&self, local: &mut WorkerRunQueue, limit: usize) -> usize {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut drained = 0usize;
        while drained < limit {
            let Some(item) = guard.pop_front() else {
                break;
            };
            local.push_owner(item);
            drained += 1;
        }
        drained
    }

    pub(super) fn is_empty(&self) -> bool {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.is_empty()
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
