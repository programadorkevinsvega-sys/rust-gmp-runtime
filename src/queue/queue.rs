use super::{QueueError, RejectedWorkItem, WorkItem};
use crate::routine::{RoutineId, RoutineState};
use std::collections::{HashSet, VecDeque};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU64, Ordering};

use super::metrics::QueueLockMetrics;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Instant;
#[derive(Debug, Default)]
struct QueueInner {
    items: VecDeque<WorkItem>,
    ids: HashSet<RoutineId>,
}
/// Bounded FIFO queue with duplicate protection and ownership-preserving rejection.
#[derive(Debug)]
pub struct WorkQueue {
    capacity: NonZeroUsize,
    inner: Mutex<QueueInner>,
    lock_acquisitions: AtomicU64,
    lock_contended: AtomicU64,
    lock_wait_ns_total: AtomicU64,
    lock_wait_ns_max: AtomicU64,
    push_operations: AtomicU64,
    pop_operations: AtomicU64,
    steal_operations: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    push_ns_total: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    pop_ns_total: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    steal_ns_total: AtomicU64,
}
impl WorkQueue {
    /// Creates a queue with a fixed non-zero capacity.
    ///
    /// # Errors
    /// Returns InvalidCapacity when capacity is zero.
    pub fn new(capacity: usize) -> Result<Self, QueueError> {
        let capacity = NonZeroUsize::new(capacity).ok_or(QueueError::InvalidCapacity)?;
        Ok(Self {
            capacity,
            inner: Mutex::new(QueueInner::default()),
            lock_acquisitions: AtomicU64::new(0),
            lock_contended: AtomicU64::new(0),
            lock_wait_ns_total: AtomicU64::new(0),
            lock_wait_ns_max: AtomicU64::new(0),
            push_operations: AtomicU64::new(0),
            pop_operations: AtomicU64::new(0),
            steal_operations: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            push_ns_total: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            pop_ns_total: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            steal_ns_total: AtomicU64::new(0),
        })
    }
    /// Admits an item or returns the exact item to the caller on every failure.
    ///
    /// # Errors
    /// Returns the original item with a reason for non-Runnable state, duplicate
    /// identity, capacity overflow, lifecycle inspection failure, or poisoned lock.
    pub fn try_push(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        #[cfg(feature = "scheduler-instrumentation")]
        let operation_started = Instant::now();
        let id = item.routine_id();
        let state = match item.routine().state() {
            Ok(state) => state,
            Err(error) => {
                return Err(RejectedWorkItem::new(
                    QueueError::Routine(error.to_string()),
                    item,
                ));
            }
        };
        if state != RoutineState::Runnable {
            return Err(RejectedWorkItem::new(
                QueueError::RoutineNotRunnable {
                    routine_id: id,
                    state,
                },
                item,
            ));
        }
        match item.routine().has_started() {
            Ok(true) => {
                return Err(RejectedWorkItem::new(
                    QueueError::RoutineAlreadyStarted(id),
                    item,
                ));
            }
            Ok(false) => {}
            Err(error) => {
                return Err(RejectedWorkItem::new(
                    QueueError::Routine(error.to_string()),
                    item,
                ));
            }
        }
        let mut inner = match self.lock_inner() {
            Ok(inner) => inner,
            Err(error) => {
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned(error.to_string()),
                    item,
                ));
            }
        };
        if inner.ids.contains(&id) {
            return Err(RejectedWorkItem::new(
                QueueError::DuplicateRoutine(id),
                item,
            ));
        }
        if inner.items.len() >= self.capacity.get() {
            return Err(RejectedWorkItem::new(
                QueueError::Full {
                    capacity: self.capacity.get(),
                },
                item,
            ));
        }
        inner.ids.insert(id);
        inner.items.push_back(item);
        self.push_operations.fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "scheduler-instrumentation")]
        self.push_ns_total.fetch_add(
            operation_started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
            Ordering::Relaxed,
        );
        Ok(())
    }
    /// Removes the oldest item and releases its duplicate-index entry.
    ///
    /// # Errors
    /// Returns LockPoisoned or InvariantViolation.
    pub fn try_pop(&self) -> Result<Option<WorkItem>, QueueError> {
        #[cfg(feature = "scheduler-instrumentation")]
        let operation_started = Instant::now();
        let mut inner = self.lock_inner()?;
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
        self.pop_ns_total.fetch_add(
            operation_started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
            Ordering::Relaxed,
        );
        Ok(Some(item))
    }
    /// Removes the newest item for bounded work stealing and releases its duplicate index.
    ///
    /// # Errors
    /// Returns LockPoisoned or InvariantViolation.
    pub(crate) fn try_steal(&self) -> Result<Option<WorkItem>, QueueError> {
        #[cfg(feature = "scheduler-instrumentation")]
        let operation_started = Instant::now();
        let mut inner = self.lock_inner()?;
        let Some(back) = inner.items.back() else {
            return Ok(None);
        };
        let id = back.routine_id();
        if !inner.ids.contains(&id) {
            return Err(QueueError::InvariantViolation(id));
        }
        let item = inner
            .items
            .pop_back()
            .ok_or(QueueError::InvariantViolation(id))?;
        inner.ids.remove(&id);
        self.steal_operations.fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "scheduler-instrumentation")]
        self.steal_ns_total.fetch_add(
            operation_started.elapsed().as_nanos().min(u64::MAX as u128) as u64,
            Ordering::Relaxed,
        );
        Ok(Some(item))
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
    fn lock_inner(&self) -> Result<MutexGuard<'_, QueueInner>, QueueError> {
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

    /// Returns cumulative lock contention and wait-time measurements.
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
            pop_ns_total: self.pop_ns_total.load(Ordering::Relaxed),
            #[cfg(feature = "scheduler-instrumentation")]
            steal_ns_total: self.steal_ns_total.load(Ordering::Relaxed),
            #[cfg(not(feature = "scheduler-instrumentation"))]
            push_ns_total: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            pop_ns_total: 0,
            #[cfg(not(feature = "scheduler-instrumentation"))]
            steal_ns_total: 0,
        }
    }

    /// Returns the configured maximum number of items.
    pub fn capacity(&self) -> usize {
        self.capacity.get()
    }
}
