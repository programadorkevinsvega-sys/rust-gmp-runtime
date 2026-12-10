#[path = "queue/dispatch.rs"]
mod dispatch;
#[path = "queue/metrics_impl.rs"]
mod metrics_impl;

use super::{QueueError, RejectedWorkItem, WorkItem};
use crate::routine::{RoutineId, RoutineState};
use std::collections::{HashSet, VecDeque};
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(feature = "scheduler-instrumentation")]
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
    push_ns_max: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    pop_ns_total: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    pop_ns_max: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    steal_ns_total: AtomicU64,
    #[cfg(feature = "scheduler-instrumentation")]
    steal_ns_max: AtomicU64,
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
            push_ns_max: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            pop_ns_total: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            pop_ns_max: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            steal_ns_total: AtomicU64::new(0),
            #[cfg(feature = "scheduler-instrumentation")]
            steal_ns_max: AtomicU64::new(0),
        })
    }
    /// Admits an item or returns the exact item to the caller on every failure.
    ///
    /// # Errors
    /// Returns the original item with a reason for non-Runnable state, duplicate
    /// identity, capacity overflow, lifecycle inspection failure, or poisoned lock.
    pub fn try_push(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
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
        #[cfg(feature = "scheduler-instrumentation")]
        let operation_started = Instant::now();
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
        {
            let elapsed = operation_started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            self.push_ns_total.fetch_add(elapsed, Ordering::Relaxed);
            self.push_ns_max.fetch_max(elapsed, Ordering::Relaxed);
        }
        Ok(())
    }
}
