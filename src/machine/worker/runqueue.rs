use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use super::dispatch::DispatchTask;

/// A FIFO deque owned exclusively by its native worker.
pub(in crate::machine) struct WorkerRunQueue {
    pub(super) local: VecDeque<DispatchTask>,
    stealable: Arc<Mutex<VecDeque<DispatchTask>>>,
}

impl WorkerRunQueue {
    pub(super) fn new() -> Self {
        Self {
            local: VecDeque::new(),
            stealable: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub(super) fn push_owner(&mut self, task: DispatchTask) {
        self.local.push_back(task);
    }

    pub(super) fn pop_owner(&mut self) -> Option<DispatchTask> {
        self.local.pop_front()
    }

    pub(super) fn is_owner_empty(&self) -> bool {
        self.local.is_empty()
    }

    pub(super) fn stealer(&self) -> Arc<Mutex<VecDeque<DispatchTask>>> {
        Arc::clone(&self.stealable)
    }

    pub(super) fn offer_stealable(&mut self) {
        if self.local.is_empty() {
            return;
        }
        let split = if self.local.len() == 1 {
            0
        } else {
            self.local.len() / 2
        };
        let mut offered = self.local.split_off(split);
        let mut guard = self
            .stealable
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.append(&mut offered);
    }
}

/// Shared ingress for tasks published by external producers.
#[derive(Clone)]
pub(in crate::machine) struct WorkerInjector(pub(super) Arc<Mutex<VecDeque<DispatchTask>>>);

impl WorkerInjector {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(VecDeque::new())))
    }

    pub(super) fn push(&self, task: DispatchTask) {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.push_back(task);
    }

    pub(super) fn drain(&self, local: &mut WorkerRunQueue) -> usize {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut drained = 0usize;
        while let Some(task) = guard.pop_front() {
            local.push_owner(task);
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
    pub(super) stealers: Vec<Arc<Mutex<VecDeque<DispatchTask>>>>,
}

impl WorkerTopology {
    pub(super) fn from_queues(queues: &[WorkerRunQueue]) -> Self {
        Self {
            stealers: queues.iter().map(|queue| queue.stealer()).collect(),
        }
    }
}
