use std::collections::hash_map::Entry;

use crate::machine::{MachineId, RoutineJoinHandle, bounded_channel};
use crate::queue::{WorkCompletionSender, WorkEntry, WorkItem, WorkItemError};
use crate::routine::{ExecutionPermit, Routine};

use super::super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    /// Adds scheduler-owned completion bookkeeping after the worker has claimed
    /// the routine. This function must never claim or select the routine itself.
    pub(super) fn prepare_worker_dispatch(
        &self,
        machine_id: MachineId,
        routine: Routine,
        entry: Option<WorkEntry>,
        completion: WorkCompletionSender,
        permit: ExecutionPermit,
        origin_machine_id: MachineId,
    ) -> Result<Option<WorkItem>, SchedulerError> {
        let routine_id = routine.id();
        let is_continuation = entry.is_none();

        if !is_continuation {
            if let Err(error) =
                routine.install_wake_notifier(std::sync::Arc::clone(&self.wake_notifier))
            {
                self.stats.failed();
                self.release_reserved_dispatch();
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
                    self.release_reserved_dispatch();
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

        let mut pending = match self.pending_dispatches.lock() {
            Ok(pending) => pending,
            Err(error) => {
                self.release_reserved_dispatch();
                return Err(SchedulerError::Synchronization(error.to_string()));
            }
        };
        if let Entry::Vacant(entry_slot) = pending.entry(routine_id) {
            entry_slot.insert((completion, join));
        } else {
            drop(pending);
            self.release_continuation_claim(routine_id);
            self.stats.failed();
            self.release_reserved_dispatch();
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

    pub(super) fn worker_claim_failed(
        &self,
        routine_id: crate::routine::RoutineId,
        is_continuation: bool,
        completion: WorkCompletionSender,
        message: String,
    ) {
        if is_continuation {
            self.release_continuation_claim(routine_id);
        }
        self.stats.failed();
        self.release_reserved_dispatch();
        drop(completion.send(Err(WorkItemError::WorkerFailed(message))));
    }

    fn release_reserved_dispatch(&self) {
        if let Ok(mut state) = self.run_state.lock() {
            state.reserved = state.reserved.saturating_sub(1);
        }
        self.notify_work_available();
    }
}
