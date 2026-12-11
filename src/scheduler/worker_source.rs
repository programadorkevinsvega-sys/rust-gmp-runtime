use std::collections::VecDeque;
use std::sync::PoisonError;

use crate::machine::{MachineError, MachineId, MachineWorkerWorkSource, WorkerQueueSource};
use crate::queue::WorkItem;
use crate::routine::RoutineId;

use super::{SchedulerError, SchedulerShared};

mod dispatch;

impl SchedulerShared {
    fn reserve_batch(&self, limit: usize) -> Result<usize, SchedulerError> {
        let mut state = self
            .run_state
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        if !state.active {
            return Ok(0);
        }
        let reserved = limit.min(state.remaining);
        state.remaining -= reserved;
        if reserved > 0 {
            state.selecting = state.selecting.saturating_add(1);
        }
        Ok(reserved)
    }

    fn finish_batch(
        &self,
        requested: usize,
        consumed: usize,
        produced: usize,
        error: Option<String>,
    ) -> Result<(), SchedulerError> {
        let mut state = self
            .run_state
            .lock()
            .map_err(|lock_error| SchedulerError::Synchronization(lock_error.to_string()))?;
        state.selecting = state.selecting.saturating_sub(1);
        state.remaining = state
            .remaining
            .saturating_add(requested.saturating_sub(consumed));
        state.reserved = state.reserved.saturating_add(produced);
        state.dispatched = state.dispatched.saturating_add(consumed);
        if let Some(error) = error {
            state.failure = Some(error);
        }
        drop(state);
        self.notify_work_available();
        Ok(())
    }

    fn queue_has_work(&self) -> Result<bool, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        if injection > 0 || global > 0 {
            return Ok(true);
        }
        if !self
            .continuations
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?
            .items
            .is_empty()
        {
            return Ok(true);
        }
        for processor in self.processors.iter() {
            if processor
                .local_queue_len()
                .map_err(SchedulerError::Processor)?
                > 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn worker_error(machine_id: MachineId, error: SchedulerError) -> MachineError {
        MachineError::WorkerFailed {
            machine_id,
            message: error.to_string(),
        }
    }
}

impl MachineWorkerWorkSource for SchedulerShared {
    fn prepare_selection(&self, machine_id: MachineId) -> Result<(), MachineError> {
        self.process_wakeups()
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
            match self.prepare_worker_dispatch(machine_id, item) {
                Ok(Some(task)) => {
                    output.push_back(task);
                    produced += 1;
                }
                Ok(None) => {}
                Err(error) => {
                    failure = Some(error.to_string());
                    break;
                }
            }
        }
        self.finish_batch(quota, consumed, produced, failure.clone())
            .map_err(|error| Self::worker_error(machine_id, error))?;
        Ok(produced)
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
            self.complete_dispatch(completion, join);
            let mut state = self
                .run_state
                .lock()
                .map_err(|error| MachineError::WorkerFailed {
                    machine_id,
                    message: format!("scheduler run-state lock poisoned: {error}"),
                })?;
            state.reserved = state.reserved.saturating_sub(1);
            drop(state);
            self.notify_work_available();
        }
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
