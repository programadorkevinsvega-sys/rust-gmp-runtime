use std::collections::VecDeque;
use std::sync::PoisonError;

use crate::machine::{MachineError, MachineId, MachineWorkerWorkSource, WorkerQueueSource};
use crate::metrics::QueueSource;
use crate::queue::{WorkCompletionSender, WorkEntry, WorkItem};
use crate::routine::{ExecutionPermit, Routine, RoutineId};

use super::SchedulerShared;

impl MachineWorkerWorkSource for SchedulerShared {
    fn prepare_selection(&self, machine_id: MachineId) -> Result<(), MachineError> {
        self.process_wakeups(machine_id.index())
            .map_err(|error| Self::worker_error(machine_id, error))
    }

    fn fill_runqueue(
        &self,
        machine_id: MachineId,
        source: WorkerQueueSource,
        output: &mut VecDeque<WorkItem>,
        limit: usize,
    ) -> Result<usize, MachineError> {
        let quota = self
            .reserve_batch(limit)
            .map_err(|error| Self::worker_error(machine_id, error))?;
        if quota == 0 {
            return Ok(0);
        }
        let mut consumed = 0usize;
        let mut produced = 0usize;
        let mut failure = None;
        while consumed < quota {
            let item = match self.take_worker_queue_item(machine_id, source) {
                Ok(Some(item)) => item,
                Ok(None) => break,
                Err(error) => {
                    failure = Some(error.to_string());
                    break;
                }
            };
            consumed += 1;
            // Queue ownership transfers to the worker before any lifecycle claim.
            // The worker performs try_start() only after its owner-pop/steal.
            output.push_back(item);
            produced += 1;
        }
        self.finish_batch(quota, consumed, produced, failure.clone())
            .map_err(|error| Self::worker_error(machine_id, error))?;
        Ok(produced)
    }

    fn reserve_worker_batch(
        &self,
        machine_id: MachineId,
        limit: usize,
    ) -> Result<usize, MachineError> {
        self.reserve_batch(limit)
            .map_err(|error| Self::worker_error(machine_id, error))
    }

    fn finish_worker_batch(
        &self,
        machine_id: MachineId,
        requested: usize,
        consumed: usize,
        produced: usize,
    ) -> Result<(), MachineError> {
        self.finish_batch(requested, consumed, produced, None)
            .map_err(|error| Self::worker_error(machine_id, error))?;
        for _ in 0..consumed {
            self.stats.selected(QueueSource::Injection);
        }
        Ok(())
    }

    fn prepare_dispatch(
        &self,
        machine_id: MachineId,
        routine: Routine,
        entry: Option<WorkEntry>,
        completion: WorkCompletionSender,
        permit: ExecutionPermit,
        origin_machine_id: MachineId,
    ) -> Result<Option<WorkItem>, MachineError> {
        self.prepare_worker_dispatch(
            machine_id,
            routine,
            entry,
            completion,
            permit,
            origin_machine_id,
        )
        .map_err(|error| Self::worker_error(machine_id, error))
    }

    fn dispatch_claim_failed(
        &self,
        _machine_id: MachineId,
        routine_id: RoutineId,
        is_continuation: bool,
        completion: WorkCompletionSender,
        message: String,
    ) -> Result<(), MachineError> {
        self.worker_claim_failed(routine_id, is_continuation, completion, message);
        Ok(())
    }

    fn dispatch_completed(
        &self,
        machine_id: MachineId,
        routine_id: RoutineId,
    ) -> Result<(), MachineError> {
        let pending = self
            .pending_dispatches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&routine_id);
        if let Some((completion, join)) = pending {
            self.complete_dispatch(machine_id, completion, join);
        }
        // Every WorkItem selected by a Scheduler-backed worker was reserved
        // before entering its owner deque, including direct machine-dispatch
        // items that do not need a Scheduler completion-map entry.
        let mut state = self
            .run_state
            .lock()
            .map_err(|error| MachineError::WorkerFailed {
                machine_id,
                message: format!("scheduler run-state lock poisoned: {error}"),
            })?;
        state.reserved = state.reserved.saturating_sub(1);
        state.dispatched = state.dispatched.saturating_add(1);
        drop(state);
        self.notify_work_available();
        Ok(())
    }

    fn record_failure(&self, machine_id: MachineId, message: String) -> Result<(), MachineError> {
        let mut state = self
            .run_state
            .lock()
            .map_err(|error| MachineError::WorkerFailed {
                machine_id,
                message: format!("scheduler run-state lock poisoned: {error}"),
            })?;
        if state.failure.is_none() {
            state.failure = Some(message);
        }
        drop(state);
        self.notify_work_available();
        Ok(())
    }

    fn can_dispatch(&self, machine_id: MachineId) -> Result<bool, MachineError> {
        let state = self
            .run_state
            .lock()
            .map_err(|error| MachineError::WorkerFailed {
                machine_id,
                message: format!("scheduler run-state lock poisoned: {error}"),
            })?;
        Ok(state.active && state.remaining > 0)
    }

    fn has_work(&self, machine_id: MachineId) -> Result<bool, MachineError> {
        let can_select = {
            let state = self
                .run_state
                .lock()
                .map_err(|error| MachineError::WorkerFailed {
                    machine_id,
                    message: format!("scheduler run-state lock poisoned: {error}"),
                })?;
            state.active && state.remaining > 0
        };
        if !can_select {
            return Ok(false);
        }
        self.queue_has_work()
            .map_err(|error| Self::worker_error(machine_id, error))
    }
}
