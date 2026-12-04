//! Mechanical local-queue operations exposed to Scheduler policy.

use crate::queue::WorkItem;

use super::{Processor, ProcessorError};

impl Processor {
    /// Returns the number of items waiting in this Processor's local queue.
    ///
    /// # Errors
    /// Returns an error if the Processor lock or local queue lock is poisoned.
    pub(crate) fn local_queue_lock_metrics(
        &self,
    ) -> Result<crate::queue::QueueLockMetrics, ProcessorError> {
        let inner = self.lock_inner()?;
        Ok(inner.queue.lock_metrics_snapshot())
    }
    /// Returns the number of items waiting in this Processor's local queue.
    ///
    /// # Errors
    /// Returns an error if the Processor lock or local queue lock is poisoned.
    pub(crate) fn local_queue_len(&self) -> Result<usize, ProcessorError> {
        let inner = self.lock_inner()?;
        inner.queue.len().map_err(ProcessorError::Queue)
    }
    /// Removes the oldest local item selected by Scheduler policy.
    ///
    /// This is a mechanical queue operation; it does not claim the Routine.
    ///
    /// # Errors
    /// Returns an error if the Processor lock or local queue invariant fails.
    pub(crate) fn take_scheduled_work_item(&self) -> Result<Option<WorkItem>, ProcessorError> {
        let inner = self.lock_inner()?;
        inner.queue.pop().map_err(ProcessorError::Queue)
    }
    /// Removes one newest queued item for a Scheduler-selected thief.
    ///
    /// This operation is mechanical and does not claim the Routine; Scheduler
    /// must still obtain its exclusive execution permit before dispatch.
    ///
    /// # Errors
    /// Returns an error if the Processor lock or local queue invariant fails.
    pub(crate) fn steal_work_item(&self) -> Result<Option<WorkItem>, ProcessorError> {
        let inner = self.lock_inner()?;
        inner.queue.steal().map_err(ProcessorError::Queue)
    }
}
