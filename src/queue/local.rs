use super::{QueueError, RejectedWorkItem, WorkItem, WorkQueue};

/// Processor-local bounded FIFO queue.
#[derive(Debug)]
pub struct LocalWorkQueue(WorkQueue);
impl LocalWorkQueue {
    /// Creates a local queue with a fixed non-zero capacity.
    ///
    /// # Errors
    /// Returns InvalidCapacity when capacity is zero.
    pub fn new(capacity: usize) -> Result<Self, QueueError> {
        WorkQueue::new(capacity).map(Self)
    }
    /// Admits an item or returns it unchanged when admission fails.
    ///
    /// # Errors
    /// Returns the original item with its rejection reason.
    pub fn try_push(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        self.0.try_push(item)
    }
    /// Removes the oldest admitted item.
    ///
    /// # Errors
    /// Returns QueueError if synchronization or queue invariants fail.
    pub fn try_pop(&self) -> Result<Option<WorkItem>, QueueError> {
        self.0.try_pop()
    }
    /// Removes the newest item for a thief Processor.
    ///
    /// # Errors
    /// Returns QueueError if synchronization or queue invariants fail.
    pub(crate) fn try_steal(&self) -> Result<Option<WorkItem>, QueueError> {
        self.0.try_steal()
    }
    /// Returns the number of queued items.
    ///
    /// # Errors
    /// Returns QueueError if the queue mutex is poisoned.
    pub fn len(&self) -> Result<usize, QueueError> {
        self.0.len()
    }
    /// Returns whether the queue is empty.
    ///
    /// # Errors
    /// Returns QueueError if the queue mutex is poisoned.
    pub fn is_empty(&self) -> Result<bool, QueueError> {
        self.0.is_empty()
    }
    pub(crate) fn lock_metrics_snapshot(&self) -> super::QueueLockMetrics {
        self.0.lock_metrics_snapshot()
    }
    /// Returns the configured capacity.
    pub fn capacity(&self) -> usize {
        self.0.capacity()
    }
}
