use std::collections::hash_map::Entry;

use crate::machine::{MachineId, RoutineJoinHandle, bounded_channel};
use crate::queue::{WorkItem, WorkItemError};

use super::super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    pub(super) fn prepare_worker_dispatch(
        &self,
        machine_id: MachineId,
        item: WorkItem,
    ) -> Result<Option<WorkItem>, SchedulerError> {
        let origin_machine_id = item.dispatch_origin_machine().unwrap_or(machine_id);
        let (routine, entry, completion) = match item.into_dispatch_parts() {
            Ok(parts) => parts,
            Err(item) => {
                let routine_id = item.routine_id();
                drop(item);
                self.stats.failed();
                eprintln!(
                    "scheduler cannot dispatch WorkItem for routine {} without a completion sender",
                    routine_id.get()
                );
                return Ok(None);
            }
        };
        let routine_id = routine.id();
        let is_continuation = entry.is_none();
        let permit = match routine.try_start() {
            Ok(permit) => permit,
            Err(error) => {
                if is_continuation {
                    self.release_continuation_claim(routine_id);
                }
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not be claimed: {error}",
                    routine_id.get()
                )))));
                return Ok(None);
            }
        };
        if !is_continuation {
            if let Err(error) =
                routine.install_wake_notifier(std::sync::Arc::clone(&self.wake_notifier))
            {
                self.stats.failed();
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not register scheduler wakeup: {error}",
                    routine_id.get()
                )))));
                return Ok(None);
            }
        }
        let (sender, join) = if is_continuation {
            match self.take_continuation_channel(routine_id) {
                Some(channel) => channel,
                None => {
                    self.release_continuation_claim(routine_id);
                    self.stats.failed();
                    drop(completion.send(Err(WorkItemError::WorkerFailed(
                        "yielded continuation lost its persistent dispatch channel".into(),
                    ))));
                    return Ok(None);
                }
            }
        } else {
            let (sender, receiver) = bounded_channel(1);
            (
                sender,
                RoutineJoinHandle::new(machine_id, routine_id, receiver),
            )
        };
        let mut pending = self
            .pending_dispatches
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        if let Entry::Vacant(entry_slot) = pending.entry(routine_id) {
            entry_slot.insert((completion, join));
        } else {
            drop(pending);
            self.release_continuation_claim(routine_id);
            self.stats.failed();
            drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                "routine {} already has a worker dispatch in flight",
                routine_id.get()
            )))));
            return Ok(None);
        }
        drop(pending);
        self.stats.attempted(machine_id.index());
        Ok(Some(WorkItem::for_machine_dispatch_from(
            machine_id,
            origin_machine_id,
            routine,
            entry,
            permit,
            sender,
        )))
    }
}
