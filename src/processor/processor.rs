use super::ProcessorError;
use super::id::ProcessorId;
use super::local_queue::LocalQueue;
use crate::queue::{QueueError, RejectedWorkItem, WorkItem};
use crate::routine::Routine;
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, ThreadId};

/// Current association state of a Processor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessorState {
    /// Available for association with one worker thread.
    Unowned,
    /// Temporarily associated with the identified OS thread.
    Owned {
        /// OS thread currently holding the Processor binding.
        thread_id: ThreadId,
    },
}
#[derive(Debug)]
struct ProcessorInner {
    owner: Option<ThreadId>,
    queue: LocalQueue,
}

/// Logical execution capacity with synchronized queue access.
#[derive(Debug)]
pub struct Processor {
    id: ProcessorId,
    inner: Mutex<ProcessorInner>,
}
impl Processor {
    pub(super) fn new(id: ProcessorId, queue_capacity: usize) -> Result<Self, QueueError> {
        Ok(Self {
            id,
            inner: Mutex::new(ProcessorInner {
                owner: None,
                queue: LocalQueue::new(queue_capacity)?,
            }),
        })
    }
    /// Returns this Processor's pool-local identifier.
    pub fn id(&self) -> ProcessorId {
        self.id
    }
    /// Returns the current association state.
    ///
    /// # Errors
    /// Returns an error if the Processor lock is poisoned.
    pub fn state(&self) -> Result<ProcessorState, ProcessorError> {
        let inner = self.lock_inner()?;
        Ok(match inner.owner {
            Some(thread_id) => ProcessorState::Owned { thread_id },
            None => ProcessorState::Unowned,
        })
    }
    /// Exclusively associates this Processor with the calling OS thread.
    ///
    /// # Errors
    /// Returns an error if another binding exists or the Processor lock is poisoned.
    pub fn bind_current(&self) -> Result<ProcessorBinding<'_>, ProcessorError> {
        let owner = thread::current().id();
        let mut inner = self.lock_inner()?;
        if inner.owner.is_some() {
            return Err(ProcessorError::AlreadyOwned);
        }
        inner.owner = Some(owner);
        drop(inner);
        Ok(ProcessorBinding {
            processor: self,
            owner,
            not_send: PhantomData,
        })
    }
    /// Admits a complete routine/payload pair.
    ///
    /// # Errors
    /// Returns the original item and its failure reason if it is not Runnable,
    /// duplicated, over capacity, or queue synchronization fails.
    pub fn enqueue_work_item(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        let inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(error) => {
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned(error.to_string()),
                    item,
                ));
            }
        };
        inner.queue.push(item)
    }
    /// Compatibility ingress for callers that only enqueue a routine.
    ///
    /// The resulting item carries a no-op payload; scheduling code should use enqueue_work_item.
    ///
    /// # Errors
    /// Returns an error if the routine is not Runnable, is already queued, or queue synchronization fails.
    pub fn enqueue(&self, routine: &Routine) -> Result<(), ProcessorError> {
        self.enqueue_work_item(WorkItem::without_payload(routine.clone()))
            .map_err(|rejected| {
                let (error, _) = rejected.into_parts();
                match error {
                    QueueError::DuplicateRoutine(id) => ProcessorError::DuplicateRoutine(id),
                    QueueError::RoutineNotRunnable { routine_id, state } => {
                        ProcessorError::RoutineNotRunnable { routine_id, state }
                    }
                    QueueError::SchedulerClosed
                    | QueueError::UnknownProcessor(_)
                    | QueueError::InvalidCapacity
                    | QueueError::Full { .. }
                    | QueueError::Routine(_)
                    | QueueError::LockPoisoned(_)
                    | QueueError::InvariantViolation(_) => ProcessorError::Queue(error),
                }
            })
    }
    /// Returns the number of items waiting in this Processor's local queue.\n    ///\n    /// # Errors\n    /// Returns an error if the Processor lock or local queue lock is poisoned.\n    pub fn local_queue_len(&self) -> Result<usize, ProcessorError> {\n        let inner = self.lock_inner()?;\n        inner.queue.len().map_err(ProcessorError::Queue)\n    }\n    /// Removes the oldest local item selected by Scheduler policy.
    ///
    /// This is a mechanical queue operation; it does not claim the Routine.
    ///
    /// # Errors
    /// Returns an error if the Processor lock or local queue invariant fails.
    pub fn take_scheduled_work_item(&self) -> Result<Option<WorkItem>, ProcessorError> {
        let inner = self.lock_inner()?;
        inner.queue.pop().map_err(ProcessorError::Queue)
    }
    /// Removes one newest queued item for a Scheduler-selected thief.
    ///
    /// This operation is mechanical and does not claim the Routine; Scheduler
    /// must still obtain its exclusive execution permit before dispatch.
    ///
    /// # Errors
    /// Returns an error if the Processor lock or local queue invariant fails.
    pub fn steal_work_item(&self) -> Result<Option<WorkItem>, ProcessorError> {
        let inner = self.lock_inner()?;
        inner.queue.steal().map_err(ProcessorError::Queue)
    }
    fn lock_inner(&self) -> Result<MutexGuard<'_, ProcessorInner>, ProcessorError> {
        self.inner
            .lock()
            .map_err(|error| ProcessorError::LockPoisoned(error.to_string()))
    }
    fn release(&self, owner: ThreadId) -> Result<(), ProcessorError> {
        let mut inner = self.lock_inner()?;
        if inner.owner != Some(owner) || owner != thread::current().id() {
            return Err(ProcessorError::NotOwner);
        }
        inner.owner = None;
        Ok(())
    }
}

/// Thread-bound access to the consumer side of a Processor's local queue.
#[derive(Debug)]
pub struct ProcessorBinding<'processor> {
    processor: &'processor Processor,
    owner: ThreadId,
    not_send: PhantomData<*mut ()>,
}
impl ProcessorBinding<'_> {
    /// Returns the bound Processor.
    pub fn processor(&self) -> &Processor {
        self.processor
    }
    /// Removes the oldest complete work item; its payload remains owned by the caller.
    ///
    /// # Errors
    /// Returns an error if the caller is not the owner or queue synchronization fails.
    pub fn dequeue_work_item(&mut self) -> Result<Option<WorkItem>, ProcessorError> {
        let inner = self.processor.lock_inner()?;
        self.verify_owner(&inner)?;
        inner.queue.pop().map_err(ProcessorError::Queue)
    }
    /// Legacy routine-only dequeue. Prefer dequeue_work_item to retain the payload.
    ///
    /// # Errors
    /// Returns an error if the caller is not the owner or queue synchronization fails.
    pub fn dequeue(&mut self) -> Result<Option<Routine>, ProcessorError> {
        self.dequeue_work_item()?.map_or(Ok(None), |item| {
            item.into_legacy_routine()
                .map(Some)
                .map_err(ProcessorError::WorkItemRequiresFullDequeue)
        })
    }
    /// Returns the number of items waiting in the local queue.
    ///
    /// # Errors
    /// Returns an error if the caller is not the owner or queue synchronization fails.
    pub fn queue_len(&self) -> Result<usize, ProcessorError> {
        let inner = self.processor.lock_inner()?;
        self.verify_owner(&inner)?;
        inner.queue.len().map_err(ProcessorError::Queue)
    }
    fn verify_owner(&self, inner: &ProcessorInner) -> Result<(), ProcessorError> {
        if self.owner != thread::current().id() || inner.owner != Some(self.owner) {
            return Err(ProcessorError::NotOwner);
        }
        Ok(())
    }
}
impl Drop for ProcessorBinding<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.processor.release(self.owner) {
            eprintln!(
                "fatal: could not release Processor {}: {error}",
                self.processor.id.index()
            );
            std::process::abort();
        }
    }
}
