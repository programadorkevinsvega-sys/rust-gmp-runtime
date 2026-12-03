//! Scheduler queue inspection and coordinated shutdown.
use crate::queue::{WorkItem, WorkItemError};

use super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Returns the total queued work across local, global and injection queues.
    ///
    /// # Errors
    /// Returns an error if a queue or Processor lock is poisoned.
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

    /// Closes admission, waits for active dispatch operations, cancels pending
    /// work with explicit completion errors, then stops and joins every Machine.
    /// Repeated shutdown is safe.
    ///
    /// # Errors
    /// Returns the first queue, Processor, lifecycle synchronization or Machine failure.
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
        let drain_result = self.drain_pending_work();
        let shutdown_result = self
            .runtime
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .shutdown()
            .map_err(SchedulerError::Machine);
        drain_result.and(shutdown_result)
    }

    fn drain_pending_work(&self) -> Result<(), SchedulerError> {
        let mut first_error = None;

        loop {
            match self.admission.take_injection() {
                Ok(Some(item)) => cancel_pending_item(item),
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(SchedulerError::Queue(error));
                    break;
                }
            }
        }

        loop {
            match self.admission.take_global() {
                Ok(Some(item)) => cancel_pending_item(item),
                Ok(None) => break,
                Err(error) => {
                    first_error.get_or_insert(SchedulerError::Queue(error));
                    break;
                }
            }
        }

        for processor in self.processors.iter() {
            loop {
                match processor.take_scheduled_work_item() {
                    Ok(Some(item)) => cancel_pending_item(item),
                    Ok(None) => break,
                    Err(error) => {
                        first_error.get_or_insert(SchedulerError::Processor(error));
                        break;
                    }
                }
            }
        }

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn cancel_pending_item(item: WorkItem) {
    let (routine, entry, completion) = item.into_parts();
    drop(entry);
    let message = match routine.discard() {
        Ok(()) => "scheduler shut down before dispatch".to_owned(),
        Err(error) => {
            format!("scheduler shut down before dispatch; routine cancellation failed: {error}")
        }
    };
    drop(completion.send(Err(WorkItemError::WorkerFailed(message))));
}
