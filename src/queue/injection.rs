use super::{QueueError, RejectedWorkItem, WorkItem, WorkQueue};

/// Shared bounded FIFO ingress for externally submitted work.
#[derive(Debug)]
pub struct InjectionQueue(WorkQueue);
impl InjectionQueue {
    /// Creates an injection queue with a fixed non-zero capacity.
    pub fn new(capacity: usize) -> Result<Self, QueueError> { WorkQueue::new(capacity).map(Self) }
    /// Admits an item or returns it unchanged when admission fails.
    pub fn try_push(&self, item: WorkItem) -> Result<(), RejectedWorkItem> { self.0.try_push(item) }
    /// Removes the oldest admitted item.
    pub fn try_pop(&self) -> Result<Option<WorkItem>, QueueError> { self.0.try_pop() }
    /// Returns the number of queued items.
    pub fn len(&self) -> Result<usize, QueueError> { self.0.len() }
    /// Returns whether the queue is empty.
    pub fn is_empty(&self) -> Result<bool, QueueError> { self.0.is_empty() }
    /// Returns the configured capacity.
    pub fn capacity(&self) -> usize { self.0.capacity() }
}
