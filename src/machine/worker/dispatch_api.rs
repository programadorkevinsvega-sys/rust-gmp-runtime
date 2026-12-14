use crate::machine::MachineError;
use crate::queue::{WorkEntry, WorkItem};
use std::panic::UnwindSafe;

use super::Worker;

impl Worker {
    pub(in crate::machine) fn dispatch<F>(
        &self,
        routine: crate::routine::Routine,
        permit: crate::routine::ExecutionPermit,
        entry: F,
    ) -> Result<crate::machine::RoutineJoinHandle, MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (completion, receiver) = crate::machine::bounded_channel(1);
        let routine_id = routine.id();
        let item = WorkItem::for_machine_dispatch(
            self.id,
            routine,
            Some(Box::new(entry) as WorkEntry),
            permit,
            completion,
        );
        let handle = crate::machine::RoutineJoinHandle::new(self.id, routine_id, receiver);
        if self.injector.try_push(item).is_err() {
            drop(handle);
            return Err(MachineError::WorkerChannelClosed {
                machine_id: self.id,
                message: "worker ingress capacity is exhausted".into(),
            });
        }
        if let Err(error) = self.notify_target_and_peer() {
            self.discard_injected_work(routine_id);
            drop(handle);
            return Err(error);
        }
        Ok(handle)
    }
}

impl Worker {
    /// Publishes an unclaimed scheduler WorkItem into this worker's ingress shard.
    /// The item remains migratable because every worker can drain every shard.
    pub(in crate::machine) fn publish_work_item(
        &self,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        let _gate = self
            .command_gate
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.is_accepting().unwrap_or(false) {
            return Err((
                MachineError::WorkerChannelClosed {
                    machine_id: self.id,
                    message: "worker is not accepting work".into(),
                },
                item,
            ));
        }
        let routine_id = item.routine_id();
        if let Err(item) = self.injector.try_push(item) {
            return Err((
                MachineError::WorkerChannelClosed {
                    machine_id: self.id,
                    message: "worker ingress capacity is exhausted".into(),
                },
                item,
            ));
        }
        if let Err(error) = self.notify_target_and_peer() {
            if let Some(item) = self.injector.remove(routine_id) {
                return Err((error, item));
            }
            // A concurrently active worker already claimed the publication.
        }
        Ok(())
    }
}
