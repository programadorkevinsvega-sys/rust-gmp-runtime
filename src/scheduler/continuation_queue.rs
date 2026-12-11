use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use crate::machine::{DispatchEvent, ReusableSender, RoutineJoinHandle};
use crate::queue::WorkItem;
use crate::routine::RoutineId;

#[derive(Debug)]
pub(super) struct ContinuationEntry {
    pub(super) sender: ReusableSender<DispatchEvent>,
    pub(super) join: Option<RoutineJoinHandle>,
    pub(super) queued: bool,
}

#[derive(Debug)]
pub(super) struct ContinuationQueue {
    pub(super) items: Vec<Mutex<VecDeque<WorkItem>>>,
    pub(super) entries: Mutex<HashMap<RoutineId, ContinuationEntry>>,
}

impl ContinuationQueue {
    pub(super) fn new(worker_count: usize, per_worker_capacity: usize) -> Self {
        let per_worker_capacity = per_worker_capacity.max(1);
        Self {
            // Reserve each worker's first continuation batch at scheduler startup,
            // not on the first yield/resume publication.
            items: (0..worker_count)
                .map(|_| Mutex::new(VecDeque::with_capacity(per_worker_capacity)))
                .collect(),
            entries: Mutex::new(HashMap::with_capacity(worker_count.max(1))),
        }
    }

    pub(super) fn len(&self) -> Result<usize, String> {
        self.items.iter().try_fold(0usize, |total, shard| {
            shard
                .lock()
                .map(|items| total.saturating_add(items.len()))
                .map_err(|error| error.to_string())
        })
    }

    pub(super) fn has_work(&self) -> Result<bool, String> {
        for shard in &self.items {
            if !shard.lock().map_err(|error| error.to_string())?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn drain(&self) -> Result<Vec<WorkItem>, String> {
        let mut pending = Vec::new();
        for shard in &self.items {
            pending.extend(shard.lock().map_err(|error| error.to_string())?.drain(..));
        }
        self.entries
            .lock()
            .map_err(|error| error.to_string())?
            .clear();
        Ok(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::ContinuationQueue;

    #[test]
    fn continuation_storage_is_preallocated_before_first_resume() {
        let queue = ContinuationQueue::new(4, 8);
        assert!(
            queue
                .items
                .iter()
                .all(|shard| { shard.lock().is_ok_and(|items| items.capacity() >= 8) })
        );
        assert!(
            queue
                .entries
                .lock()
                .is_ok_and(|entries| entries.capacity() >= 4)
        );
    }
}
