//! Mechanical local-queue operations exposed to Scheduler policy.

use crate::queue::WorkItem;

use super::{Processor, ProcessorError};

impl Processor {
    /// Returns lock measurements for this Processor's local queue.
    pub(crate) fn local_queue_lock_metrics(
        &self,
    ) -> Result<crate::queue::QueueLockMetrics, ProcessorError> {
        Ok(self.queue.lock_metrics_snapshot())
    }
    /// Returns the number of items waiting in this Processor's local queue.
    pub(crate) fn local_queue_len(&self) -> Result<usize, ProcessorError> {
        self.queue.len().map_err(ProcessorError::Queue)
    }
    /// Removes the oldest local item selected by Scheduler policy.
    ///
    /// This is a mechanical queue operation; it does not claim the Routine.
    pub(crate) fn take_scheduled_work_item(&self) -> Result<Option<WorkItem>, ProcessorError> {
        self.queue.pop().map_err(ProcessorError::Queue)
    }
    /// Removes one newest queued item for a Scheduler-selected thief.
    ///
    /// This operation is mechanical and does not claim the Routine; Scheduler
    /// must still obtain its exclusive execution permit before dispatch.
    pub(crate) fn steal_work_item(&self) -> Result<Option<WorkItem>, ProcessorError> {
        self.queue.steal().map_err(ProcessorError::Queue)
    }
}
