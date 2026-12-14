//! Scheduler-owned admission policy and queue coordination.
//!
//! F5.2 builds on F5.1 admission and ownership-safe WorkItem transport with
//! rotating worker-owned source selection, bounded work stealing, exclusive Routine
//! claims, worker dispatch, and coordinated shutdown. Scheduler owns the shared
//! global and continuation queues; each worker owns its ingress shard, runqueue,
//! and stealable queue. Processor remains a resource-binding compatibility layer.
//! Routine remains the lifecycle authority; the worker that removes an item claims it.
//!
//! F6 adds stackful yield/resume: yielded continuations are deduplicated, republished,
//! and eligible for dispatch on a different native worker without rerunning FnOnce.

use crate::queue::{GlobalQueue, InjectionQueue, QueueError, RejectedWorkItem, WorkItem};

#[path = "scheduler.rs"]
mod implementation;
pub use implementation::{Scheduler, SchedulerError};

/// Scheduler shared queues. Production external admission uses worker-owned Injectors.
#[derive(Debug)]
pub struct AdmissionQueues {
    global: GlobalQueue,
    injection: Option<InjectionQueue>,
}
impl AdmissionQueues {
    /// Creates standalone global and external-injection queues with independent capacities.
    /// The production Scheduler uses a global-only instance and its configured
    /// external capacity for the worker-owned Injector shards.
    ///
    /// # Errors
    /// Returns InvalidCapacity if either capacity is zero.
    pub fn new(global_capacity: usize, injection_capacity: usize) -> Result<Self, QueueError> {
        Ok(Self {
            global: GlobalQueue::new(global_capacity)?,
            injection: Some(InjectionQueue::new(injection_capacity)?),
        })
    }

    /// Creates only the shared global queue; external work is admitted by worker Injectors.
    pub(crate) fn global_only(global_capacity: usize) -> Result<Self, QueueError> {
        Ok(Self {
            global: GlobalQueue::new(global_capacity)?,
            injection: None,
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
        match &self.injection {
            Some(injection) => injection.try_push(item),
            None => Err(RejectedWorkItem::new(
                QueueError::WorkerUnavailable(
                    "external work must be published through worker-owned ingress".into(),
                ),
                item,
            )),
        }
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
        match &self.injection {
            Some(injection) => injection.try_pop(),
            None => Ok(None),
        }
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
        match &self.injection {
            Some(injection) => injection.len(),
            None => Ok(0),
        }
    }
    pub(crate) fn global_lock_metrics(&self) -> crate::queue::QueueLockMetrics {
        self.global.lock_metrics_snapshot()
    }
    pub(crate) fn injection_lock_metrics(&self) -> crate::queue::QueueLockMetrics {
        self.injection.as_ref().map_or_else(
            crate::queue::QueueLockMetrics::default,
            InjectionQueue::lock_metrics_snapshot,
        )
    }
}
#[cfg(test)]
mod tests;
