use std::sync::atomic::Ordering;

use crate::machine::{DispatchEvent, MachineId, RoutineJoinHandle};
use crate::queue::{WorkItem, WorkItemError};

use super::super::{Scheduler, SchedulerError, SuspendedContinuation};

impl Scheduler {
    pub(super) fn enqueue_continuation(
        &self,
        item: WorkItem,
        sender: std::sync::mpsc::Sender<DispatchEvent>,
        join: RoutineJoinHandle,
    ) -> Result<
        (),
        (
            WorkItem,
            std::sync::mpsc::Sender<DispatchEvent>,
            RoutineJoinHandle,
        ),
    > {
        let id = item.routine_id();
        let _lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err((item, sender, join));
            }
        };
        if _lifecycle.closed {
            return Err((item, sender, join));
        }
        let mut queue = match self.continuations.lock() {
            Ok(queue) => queue,
            Err(error) => {
                drop(error.into_inner());
                return Err((item, sender, join));
            }
        };
        if !queue.ids.insert(id) {
            return Err((item, sender, join));
        }
        queue.channels.insert(id, (sender, join));
        queue.items.push_back(item);
        Ok(())
    }

    pub(super) fn take_continuation(&self) -> Result<Option<WorkItem>, SchedulerError> {
        let mut queue = self
            .continuations
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        let Some(item) = queue.items.pop_front() else {
            return Ok(None);
        };
        Ok(Some(item))
    }
    pub(super) fn release_continuation_claim(&self, id: crate::routine::RoutineId) {
        if let Ok(mut queue) = self.continuations.lock() {
            queue.ids.remove(&id);
            queue.channels.remove(&id);
        }
    }

    pub(super) fn take_continuation_channel(
        &self,
        id: crate::routine::RoutineId,
    ) -> Option<(std::sync::mpsc::Sender<DispatchEvent>, RoutineJoinHandle)> {
        let mut queue = self.continuations.lock().ok()?;
        queue.ids.remove(&id);
        queue.channels.remove(&id)
    }

    pub(super) fn take_waiting_suspended(
        &self,
        id: crate::routine::RoutineId,
    ) -> Option<SuspendedContinuation> {
        match self.waiting.lock() {
            Ok(mut waiting) => waiting.remove(&id),
            Err(error) => {
                let mut waiting = error.into_inner();
                let suspended = waiting.remove(&id);
                drop(waiting);
                self.stats.failed();
                suspended
            }
        }
    }

    pub(super) fn fail_suspended(
        &self,
        item: WorkItem,
        sender: std::sync::mpsc::Sender<DispatchEvent>,
        join: RoutineJoinHandle,
        message: &str,
    ) {
        let (routine, entry, completion) = item.into_dispatch_parts();
        drop(entry);
        drop(sender);
        drop(join);
        let detail = match routine.cancel_waiting() {
            Ok(()) => message.to_owned(),
            Err(error) => format!("{message}; cancellation failed: {error}"),
        };
        drop(completion.send(Err(WorkItemError::WorkerFailed(detail))));
    }

    pub(in crate::scheduler) fn process_wakeups(&self) -> Result<(), SchedulerError> {
        self.wake_pending
            .swap(false, std::sync::atomic::Ordering::AcqRel);
        loop {
            let id = {
                let receiver = self
                    .wake_receiver
                    .lock()
                    .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
                receiver.try_recv().ok()
            };
            let Some(id) = id else {
                break;
            };
            let suspended = self.take_waiting_suspended(id);
            if let Some(suspended) = suspended {
                if let Err((item, sender, join)) =
                    self.enqueue_continuation(suspended.item, suspended.sender, suspended.join)
                {
                    self.fail_suspended(
                        item,
                        sender,
                        join,
                        "woken continuation could not be published",
                    );
                    self.stats.failed();
                } else {
                    self.work_available.notify_one();
                }
            }
        }
        Ok(())
    }

    pub(super) fn select_machine(&self) -> MachineId {
        let index = self.next_machine.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        self.machine_ids[index]
    }
    pub(super) fn publish_awakened(
        &self,
        item: WorkItem,
        sender: std::sync::mpsc::Sender<DispatchEvent>,
        join: RoutineJoinHandle,
    ) {
        if let Err((item, sender, join)) = self.enqueue_continuation(item, sender, join) {
            self.fail_suspended(
                item,
                sender,
                join,
                "awakened continuation could not be queued",
            );
            self.stats.failed();
        } else {
            self.work_available.notify_one();
        }
    }
}
