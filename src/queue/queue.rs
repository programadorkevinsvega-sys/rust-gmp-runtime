use super::{QueueError, RejectedWorkItem, WorkItem};
use crate::routine::{RoutineId, RoutineState};
use std::collections::{HashSet, VecDeque};
use std::num::NonZeroUsize;
use std::sync::Mutex;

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
        let mut inner = match self.inner.lock() {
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
        Ok(())
    }
    /// Removes the oldest item and releases its duplicate-index entry.
    ///
    /// # Errors
    /// Returns LockPoisoned or InvariantViolation.
    pub fn try_pop(&self) -> Result<Option<WorkItem>, QueueError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))?;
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
        Ok(Some(item))
    }
    /// Removes the newest item for bounded work stealing and releases its duplicate index.
    ///
    /// # Errors
    /// Returns LockPoisoned or InvariantViolation.
    pub(crate) fn try_steal(&self) -> Result<Option<WorkItem>, QueueError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))?;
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
        Ok(Some(item))
    }
    /// Returns the current queue length.
    ///
    /// # Errors
    /// Returns LockPoisoned if the queue mutex is poisoned.
    pub fn len(&self) -> Result<usize, QueueError> {
        self.inner
            .lock()
            .map(|inner| inner.items.len())
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))
    }
    /// Returns whether the queue is empty.
    ///
    /// # Errors
    /// Returns LockPoisoned if the queue mutex is poisoned.
    pub fn is_empty(&self) -> Result<bool, QueueError> {
        self.len().map(|len| len == 0)
    }
    /// Returns the configured maximum number of items.
    pub fn capacity(&self) -> usize {
        self.capacity.get()
    }
}
