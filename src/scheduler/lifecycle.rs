//! Scheduler queue inspection and coordinated shutdown.
use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Returns the number of queued external and internal work items.
    ///
    /// # Errors
    /// Returns the total queued work across local, global and injection queues.
    pub fn queued_len(&self) -> Result<usize, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        self.processors
            .iter()
            .try_fold(injection.saturating_add(global), |total, processor| {
                let local = processor
                    .local_queue_len()
                    .map_err(SchedulerError::Processor)?;
                Ok(total.saturating_add(local))
            })
    }

    /// Closes admission, waits for active dispatch operations, then stops and
    /// joins every Machine worker. Repeated shutdown is safe.
    ///
    /// # Errors
    /// Returns the first lifecycle synchronization or Machine shutdown failure.
    pub fn shutdown(&self) -> Result<(), SchedulerError> {
        {
            let mut lifecycle = self
                .lifecycle
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            lifecycle.closed = true;
            while lifecycle.active_dispatches != 0 {
                lifecycle = self
                    .idle
                    .wait(lifecycle)
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            }
        }
        self.runtime
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .shutdown()
            .map_err(SchedulerError::Machine)
    }
}
