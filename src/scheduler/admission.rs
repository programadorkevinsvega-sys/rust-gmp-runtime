//! Scheduler admission and Processor queue publication API.
use super::Scheduler;
use crate::machine::MachineId;
use crate::processor::ProcessorId;
use crate::queue::{QueueError, RejectedWorkItem, WorkItem};

impl Scheduler {
    /// Publishes external work into a rotating, bounded worker-owned Injector shard.
    ///
    /// # Errors
    /// Returns the exact WorkItem on capacity/queue errors, or Shutdown after closure.
    pub fn submit(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        let lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned("scheduler lifecycle lock poisoned".into()),
                    item,
                ));
            }
        };
        if lifecycle.closed {
            return Err(RejectedWorkItem::new(QueueError::AdmissionClosed, item));
        }
        match self.continuation_is_queued(item.routine_id()) {
            Ok(true) => {
                return Err(RejectedWorkItem::new(
                    QueueError::DuplicateRoutine(item.routine_id()),
                    item,
                ));
            }
            Ok(false) => {}
            Err(error) => return Err(RejectedWorkItem::new(error, item)),
        }
        let runtime = match self.runtime.read() {
            Ok(runtime) => runtime,
            Err(error) => {
                return Err(RejectedWorkItem::new(
                    QueueError::WorkerUnavailable(error.to_string()),
                    item,
                ));
            }
        };
        let result = runtime
            .publish_work_item(item)
            .map_err(|(error, item)| {
                RejectedWorkItem::new(QueueError::WorkerUnavailable(error.to_string()), item)
            });
        if result.is_ok() {
            self.notify_work_available();
        }
        result
    }

    /// Publishes scheduler-internal work into the bounded global queue.
    ///
    /// # Errors
    /// Returns the exact WorkItem if admission fails or the scheduler is closed.
    pub fn publish(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        let lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned("scheduler lifecycle lock poisoned".into()),
                    item,
                ));
            }
        };
        if lifecycle.closed {
            return Err(RejectedWorkItem::new(QueueError::AdmissionClosed, item));
        }
        match self.continuation_is_queued(item.routine_id()) {
            Ok(true) => {
                return Err(RejectedWorkItem::new(
                    QueueError::DuplicateRoutine(item.routine_id()),
                    item,
                ));
            }
            Ok(false) => {}
            Err(error) => return Err(RejectedWorkItem::new(error, item)),
        }
        let result = self.admission.admit_global(item);
        if result.is_ok() {
            self.notify_work_available();
            self.wake_workers_if_active();
        }
        result
    }

    /// Returns stable Processor identifiers accepted by this scheduler.
    pub fn processor_ids(&self) -> impl ExactSizeIterator<Item = ProcessorId> + '_ {
        self.processors.ids()
    }

    /// Publishes work to the ingress shard associated with a Processor's worker.
    ///
    /// # Errors
    /// Returns the original item if the Processor is unknown, worker ingress is full,
    /// or scheduler admission has closed. The destination is only a publication hint;
    /// any worker may drain the shard or steal the resulting runqueue work.
    pub fn enqueue_local(
        &self,
        processor_id: ProcessorId,
        item: WorkItem,
    ) -> Result<(), RejectedWorkItem> {
        let lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned("scheduler lifecycle lock poisoned".into()),
                    item,
                ));
            }
        };
        if lifecycle.closed {
            return Err(RejectedWorkItem::new(QueueError::AdmissionClosed, item));
        }
        match self.continuation_is_queued(item.routine_id()) {
            Ok(true) => {
                return Err(RejectedWorkItem::new(
                    QueueError::DuplicateRoutine(item.routine_id()),
                    item,
                ));
            }
            Ok(false) => {}
            Err(error) => return Err(RejectedWorkItem::new(error, item)),
        }
        let processor_exists = self
            .processors
            .iter()
            .any(|processor| processor.id() == processor_id);
        if !processor_exists {
            return Err(RejectedWorkItem::new(
                QueueError::UnknownProcessor(processor_id.index()),
                item,
            ));
        }
        let runtime = match self.runtime.read() {
            Ok(runtime) => runtime,
            Err(error) => {
                return Err(RejectedWorkItem::new(
                    QueueError::WorkerUnavailable(error.to_string()),
                    item,
                ));
            }
        };
        let result = runtime
            .publish_work_item_to(MachineId::new(processor_id.index()), item)
            .map_err(|(error, item)| {
                RejectedWorkItem::new(QueueError::WorkerUnavailable(error.to_string()), item)
            });
        if result.is_ok() {
            self.notify_work_available();
        }
        result
    }
}

impl Scheduler {
    fn continuation_is_queued(&self, id: crate::routine::RoutineId) -> Result<bool, QueueError> {
        let queued = self
            .continuations
            .entries
            .lock()
            .map(|entries| entries.get(&id).is_some_and(|entry| entry.queued))
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))?;
        if queued {
            return Ok(true);
        }
        self.waiting
            .lock()
            .map(|waiting| waiting.contains_key(&id))
            .map_err(|error| QueueError::LockPoisoned(error.to_string()))
    }
}
