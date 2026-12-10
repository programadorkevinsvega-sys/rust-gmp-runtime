use super::super::QueueError;
use super::super::metrics::QueueLockMetrics;
use super::{QueueInner, WorkQueue};
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, TryLockError};
use std::time::Instant;

impl WorkQueue {
    pub(super) fn lock_inner(&self) -> Result<MutexGuard<'_, QueueInner>, QueueError> {
        match self.inner.try_lock() {
            Ok(guard) => {
                self.lock_acquisitions.fetch_add(1, Ordering::Relaxed);
                Ok(guard)
            }
            Err(TryLockError::Poisoned(error)) => Err(QueueError::LockPoisoned(error.to_string())),
            Err(TryLockError::WouldBlock) => {
                self.lock_contended.fetch_add(1, Ordering::Relaxed);
                let started = Instant::now();
                let guard = self
                    .inner
                    .lock()
                    .map_err(|error| QueueError::LockPoisoned(error.to_string()))?;
                let waited = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
                self.lock_acquisitions.fetch_add(1, Ordering::Relaxed);
                self.lock_wait_ns_total.fetch_add(waited, Ordering::Relaxed);
                self.lock_wait_ns_max.fetch_max(waited, Ordering::Relaxed);
                Ok(guard)
            }
        }
    }

    /// Returns the current queue length.
    ///
    /// # Errors
    /// Returns LockPoisoned if the queue mutex is poisoned.
    pub fn len(&self) -> Result<usize, QueueError> {
        self.lock_inner().map(|inner| inner.items.len())
    }
    /// Returns whether the queue is empty.
    ///
    /// # Errors
    /// Returns LockPoisoned if the queue mutex is poisoned.
    pub fn is_empty(&self) -> Result<bool, QueueError> {
        self.len().map(|len| len == 0)
    }

    /// Returns cumulative lock wait and critical-section measurements.
    pub fn lock_metrics_snapshot(&self) -> QueueLockMetrics {
        QueueLockMetrics {
            acquisitions: self.lock_acquisitions.load(Ordering::Relaxed),
            contended_acquisitions: self.lock_contended.load(Ordering::Relaxed),
            wait_ns_total: self.lock_wait_ns_total.load(Ordering::Relaxed),
            wait_ns_max: self.lock_wait_ns_max.load(Ordering::Relaxed),
            push_operations: self.push_operations.load(Ordering::Relaxed),
            pop_operations: self.pop_operations.load(Ordering::Relaxed),
            steal_operations: self.steal_operations.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            push_ns_total: self.push_ns_total.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            push_ns_max: self.push_ns_max.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            pop_ns_total: self.pop_ns_total.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            pop_ns_max: self.pop_ns_max.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            steal_ns_total: self.steal_ns_total.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            steal_ns_max: self.steal_ns_max.load(Ordering::Relaxed),
            #[cfg(not(feature = "scheduler-instrumentation"))]
            push_ns_total: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            push_ns_max: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            pop_ns_total: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            pop_ns_max: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            steal_ns_total: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            steal_ns_max: 0,
        }
    }

    /// Returns the configured maximum number of items.
    pub fn capacity(&self) -> usize {
        self.capacity.get()
    }
}
