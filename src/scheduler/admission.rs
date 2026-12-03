//! Scheduler admission and Processor queue publication API.
use crate::processor::ProcessorId;
use crate::queue::{QueueError, RejectedWorkItem, WorkItem};
use super::{Scheduler, SchedulerError};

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
            return Err(RejectedWorkItem::new(
                QueueError::SchedulerClosed,
                item,
            ));
        }
        self.admission.admit_injection(item)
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
            return Err(RejectedWorkItem::new(
                QueueError::LockPoisoned("scheduler is shut down".into()),
                item,
            ));
        }
        self.admission.admit_global(item)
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
            return Err(RejectedWorkItem::new(
                QueueError::LockPoisoned("scheduler is shut down".into()),
                item,
            ));
        }
        match self.processors.iter().find(|processor| processor.id() == processor_id) {
            Some(processor) => processor.enqueue_work_item(item),
            None => Err(RejectedWorkItem::new(
                QueueError::UnknownProcessor(processor_id.index()),
                item,
            )),
        }
    }


}
