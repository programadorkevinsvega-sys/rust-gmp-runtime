//! Scheduler-owned admission policy and queue coordination.
//!
//! F5.2 builds on F5.1 admission and ownership-safe WorkItem transport with
//! rotating source selection, bounded work stealing, exclusive Routine claims,
//! worker dispatch, a finite concurrent pump, and coordinated shutdown.
//! Scheduler owns global, injection, and suspended-continuation queues; Processor
//! owns local queues. Routine remains the lifecycle and exclusive-claim authority.
//!
//! F6 adds stackful yield/resume: yielded continuations are deduplicated, republished,
//! and eligible for dispatch on a different native worker without rerunning FnOnce.

use crate::queue::{GlobalQueue, InjectionQueue, QueueError, RejectedWorkItem, WorkItem};

#[path = "scheduler.rs"]
mod implementation;
pub use implementation::{Scheduler, SchedulerError};

/// Scheduler-owned shared admission queues. Capacity is explicit and bounded.
#[derive(Debug)]
pub struct AdmissionQueues {
    global: GlobalQueue,
    injection: InjectionQueue,
}
impl AdmissionQueues {
    /// Creates global and external-injection queues with independent capacities.
    ///
    /// # Errors
    /// Returns InvalidCapacity if either capacity is zero.
    pub fn new(global_capacity: usize, injection_capacity: usize) -> Result<Self, QueueError> {
        Ok(Self {
            global: GlobalQueue::new(global_capacity)?,
            injection: InjectionQueue::new(injection_capacity)?,
        })
    }
    /// Admits work submitted by the scheduler's internal producers.
    ///
    /// # Errors
    /// Returns the original item with its rejection reason.
    pub fn admit_global(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        self.global.try_push(item)
    }
    /// Admits work submitted from outside the scheduler.
    ///
    /// # Errors
    /// Returns the original item with its rejection reason.
    pub fn admit_injection(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        self.injection.try_push(item)
    }
    /// Takes the oldest globally admitted item.
    ///
    /// # Errors
    /// Returns QueueError if synchronization or queue invariants fail.
    pub fn take_global(&self) -> Result<Option<WorkItem>, QueueError> {
        self.global.try_pop()
    }
    /// Takes the oldest externally injected item.
    ///
    /// # Errors
    /// Returns QueueError if synchronization or queue invariants fail.
    pub fn take_injection(&self) -> Result<Option<WorkItem>, QueueError> {
        self.injection.try_pop()
    }
    /// Returns the number of globally queued items.
    ///
    /// # Errors
    /// Returns QueueError if the queue mutex is poisoned.
    pub fn global_len(&self) -> Result<usize, QueueError> {
        self.global.len()
    }
    /// Returns the number of externally injected items.
    ///
    /// # Errors
    /// Returns QueueError if the queue mutex is poisoned.
    pub fn injection_len(&self) -> Result<usize, QueueError> {
        self.injection.len()
    }
    pub(crate) fn global_lock_metrics(&self) -> crate::queue::QueueLockMetrics {
        self.global.lock_metrics_snapshot()
    }
    pub(crate) fn injection_lock_metrics(&self) -> crate::queue::QueueLockMetrics {
        self.injection.lock_metrics_snapshot()
    }
}
#[cfg(test)]
mod tests;
