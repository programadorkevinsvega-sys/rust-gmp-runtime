use crate::queue::{LocalWorkQueue, QueueError, RejectedWorkItem, WorkItem};

/// Processor-owned local queue.
#[derive(Debug)]
pub(super) struct LocalQueue(LocalWorkQueue);
impl LocalQueue {
    pub(super) fn new(capacity: usize) -> Result<Self, QueueError> {
        LocalWorkQueue::new(capacity).map(Self)
    }
    pub(super) fn push(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        self.0.try_push(item)
    }
    pub(super) fn pop(&self) -> Result<Option<WorkItem>, QueueError> {
        self.0.try_pop()
    }
    pub(super) fn steal(&self) -> Result<Option<WorkItem>, QueueError> {
        self.0.try_steal()
    }
    pub(super) fn len(&self) -> Result<usize, QueueError> {
        self.0.len()
    }
    pub(super) fn lock_metrics_snapshot(&self) -> crate::queue::QueueLockMetrics {
        self.0.lock_metrics_snapshot()
    }
}
