use super::super::{Scheduler, SchedulerError};

impl Scheduler {
    /// Closes admission, waits for active dispatch operations, cancels pending
    /// work with explicit completion errors, then stops and joins every Machine.
    /// Repeated shutdown is safe.
    /// # Errors
    /// Returns the first queue, Processor, lifecycle synchronization or Machine failure.
    pub fn shutdown(&self) -> Result<(), SchedulerError> {
        {
            let mut lifecycle = self
                .lifecycle
                .lock()
                .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            lifecycle.closed = true;
            self.wake_closed
                .store(true, std::sync::atomic::Ordering::Release);
            let _work_guard = match self.work_lock.lock() {
                Ok(guard) => guard,
                Err(error) => error.into_inner(),
            };
            self.work_available.notify_all();
            drop(_work_guard);
            while lifecycle.active_dispatches != 0 {
                lifecycle = self
                    .idle
                    .wait(lifecycle)
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
            }
        }
        // Any wake that passed the atomic admission gate before closure must
        // finish its channel send before the waiting registry is drained.
        while self
            .wake_publishers
            .load(std::sync::atomic::Ordering::Acquire)
            != 0
        {
            std::thread::yield_now();
        }
        let drain_result = self.drain_pending_work();
        let shutdown_result = self
            .runtime
            .write()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .shutdown()
            .map_err(SchedulerError::Machine);
        drain_result.and(shutdown_result)
    }
}
