//! Scheduler admission and Processor queue publication API.
use super::Scheduler;
use crate::processor::ProcessorId;
use crate::queue::{QueueError, RejectedWorkItem, WorkItem};

impl Scheduler {
    /// Publishes externally submitted work into the bounded injection queue.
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
        let result = self.admission.admit_injection(item);
        if result.is_ok() {
            let _guard = match self.work_lock.lock() {
                Ok(guard) => guard,
                Err(error) => error.into_inner(),
            };
            self.work_available.notify_one();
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
            let _guard = match self.work_lock.lock() {
                Ok(guard) => guard,
                Err(error) => error.into_inner(),
            };
            self.work_available.notify_one();
        }
        result
    }

    /// Returns stable Processor identifiers accepted by this scheduler.
    pub fn processor_ids(&self) -> impl ExactSizeIterator<Item = ProcessorId> + '_ {
        self.processors.ids()
    }

    /// Publishes work to a selected Processor's bounded local queue.
    ///
    /// # Errors
    /// Returns the original item if the Processor is unknown, queue admission fails,
    /// or scheduler admission has closed.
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
        let result = match self
            .processors
            .iter()
            .find(|processor| processor.id() == processor_id)
        {
            Some(processor) => processor.enqueue_work_item(item),
            None => Err(RejectedWorkItem::new(
                QueueError::UnknownProcessor(processor_id.index()),
                item,
            )),
        };
        if result.is_ok() {
            let _guard = match self.work_lock.lock() {
                Ok(guard) => guard,
                Err(error) => error.into_inner(),
            };
            self.work_available.notify_one();
        }
        result
    }
}

impl Scheduler {
    fn continuation_is_queued(&self, id: crate::routine::RoutineId) -> Result<bool, QueueError> {
        let queued = self
            .continuations
            .lock()
            .map(|queue| queue.entries.get(&id).is_some_and(|entry| entry.queued))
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
