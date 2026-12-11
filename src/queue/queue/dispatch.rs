use super::super::{QueueError, WorkItem};
use super::WorkQueue;
use std::sync::atomic::Ordering;
#[cfg(feature = "scheduler-instrumentation")]
use std::time::Instant;

impl WorkQueue {
    /// Removes the oldest item and releases its duplicate-index entry.
    ///
    /// # Errors
    /// Returns LockPoisoned or InvariantViolation.
    pub fn try_pop(&self) -> Result<Option<WorkItem>, QueueError> {
        let mut inner = self.lock_inner()?;
        #[cfg(feature = "scheduler-instrumentation")]
        let operation_started = Instant::now();
        let Some(front) = inner.items.front() else {
            return Ok(None);
        };
        let id = front.routine_id();
        if !inner.ids.contains(&id) {
            return Err(QueueError::InvariantViolation(id));
        }
        let item = inner
            .items
            .pop_front()
            .ok_or(QueueError::InvariantViolation(id))?;
        inner.ids.remove(&id);
        self.pop_operations.fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "scheduler-instrumentation")]
        {
            let elapsed = operation_started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            self.pop_ns_total.fetch_add(elapsed, Ordering::Relaxed);
            self.pop_ns_max.fetch_max(elapsed, Ordering::Relaxed);
        }
        Ok(Some(item))
    }
}
