use std::collections::VecDeque;

use crate::machine::{MachineError, MachineId, WorkerQueueSource};
use crate::queue::WorkItem;
mod bridge;

use super::{SchedulerError, SchedulerShared};

mod availability;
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

    fn worker_error(machine_id: MachineId, error: SchedulerError) -> MachineError {
        MachineError::WorkerFailed {
            machine_id,
            message: error.to_string(),
        }
    }
}

