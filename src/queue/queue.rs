use std::collections::{HashSet, VecDeque};
use std::num::NonZeroUsize;
use std::sync::Mutex;

use crate::routine::{RoutineId, RoutineState};

use super::{QueueError, RejectedWorkItem, WorkItem};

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
    pub fn new(capacity: usize) -> Result<Self, QueueError> {
        let capacity = NonZeroUsize::new(capacity).ok_or(QueueError::InvalidCapacity)?;
        Ok(Self { capacity, inner: Mutex::new(QueueInner::default()) })
    }

    /// Admits an item or returns the exact item to the caller on every failure.
    pub fn try_push(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        let id = item.routine_id();
        let state = match item.routine().state() {
            Ok(state) => state,
            Err(error) => return Err(RejectedWorkItem::new(QueueError::Routine(error.to_string()), item)),
        };
        if state != RoutineState::Runnable {
            return Err(RejectedWorkItem::new(
                QueueError::RoutineNotRunnable { routine_id: id, state }, item));
        }
        let mut inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(error) => return Err(RejectedWorkItem::new(
                QueueError::LockPoisoned(error.to_string()), item)),
        };
        if inner.ids.contains(&id) {
            return Err(RejectedWorkItem::new(QueueError::DuplicateRoutine(id), item));
        }
        if inner.items.len() >= self.capacity.get() {
            return Err(RejectedWorkItem::new(
                QueueError::Full { capacity: self.capacity.get() }, item));
        }
        inner.ids.insert(id);
        inner.items.push_back(item);
        Ok(())
    }

    /// Removes the oldest item and releases its duplicate-index entry.
    pub fn try_pop(&self) -> Result<Option<WorkItem>, QueueError> {
        let mut inner = self.inner.lock()
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))?;
        let Some(item) = inner.items.pop_front() else { return Ok(None) };
        if !inner.ids.remove(&item.routine_id()) {
            return Err(QueueError::InvariantViolation(item.routine_id()));
        }
        Ok(Some(item))
    }

    /// Returns the current queue length.
    pub fn len(&self) -> Result<usize, QueueError> {
        self.inner.lock()
            .map(|inner| inner.items.len())
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))
    }

    /// Returns whether the queue is empty.
    pub fn is_empty(&self) -> Result<bool, QueueError> { self.len().map(|len| len == 0) }

    /// Returns the configured maximum number of items.
    pub fn capacity(&self) -> usize { self.capacity.get() }
}
