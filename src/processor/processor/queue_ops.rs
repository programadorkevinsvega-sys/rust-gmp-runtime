//! Mechanical Processor-local queue diagnostics.

use super::{Processor, ProcessorError};

impl Processor {
    /// Returns lock measurements for this Processor's compatibility local queue.
    pub(crate) fn local_queue_lock_metrics(
        &self,
    ) -> Result<crate::queue::QueueLockMetrics, ProcessorError> {
        Ok(self.queue.lock_metrics_snapshot())
    }
}
