use std::panic::UnwindSafe;
use std::sync::atomic::Ordering;

use crate::machine::identity::MachineId;
use crate::machine::{MachineError, ReusableSender, RoutineJoinHandle};
use crate::routine::{ExecutionPermit, Routine};

use super::MachineManager;

impl MachineManager {
    /// Publishes a claimed routine to a preferred worker wake hint.
    ///
    /// # Errors
    /// Returns an error for an unknown machine, permit mismatch, or transport failure.
    pub fn dispatch_claimed_to<F>(
        &self,
        machine_id: MachineId,
        routine: Routine,
        permit: ExecutionPermit,
        entry: F,
    ) -> Result<RoutineJoinHandle, MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let worker = self.accepting_worker(machine_id)?;
        if permit.routine_id() != routine.id() {
            return Err(MachineError::Routine(
                crate::routine::RoutineError::ExecutionPermitMismatch,
            ));
        }
        worker.dispatch(routine, permit, entry)
    }

    /// Publishes a claimed routine to the worker pool without a selected destination.
    ///
    /// # Errors
    /// Returns an error for a permit mismatch or unavailable worker transport.
    pub fn dispatch_claimed_any<F>(
        &self,
        routine: Routine,
        permit: ExecutionPermit,
        entry: F,
    ) -> Result<(MachineId, RoutineJoinHandle), MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        if permit.routine_id() != routine.id() {
            return Err(MachineError::Routine(
                crate::routine::RoutineError::ExecutionPermitMismatch,
            ));
        }
        let start = self.next_dispatcher.fetch_add(1, Ordering::Relaxed) % self.workers.len();
        let preferred = self.workers[start].id;
        let worker = self.accepting_worker(preferred)?;
        let id = worker.id;
        worker
            .dispatch(routine, permit, entry)
            .map(|join| (id, join))
    }

    pub(crate) fn dispatch_continuation_any(
        &self,
        routine: Routine,
        permit: ExecutionPermit,
        completion: ReusableSender<super::super::join::DispatchEvent>,
    ) -> Result<MachineId, MachineError> {
        if permit.routine_id() != routine.id() {
            return Err(MachineError::Routine(
                crate::routine::RoutineError::ExecutionPermitMismatch,
            ));
        }
        let start = self.next_dispatcher.fetch_add(1, Ordering::Relaxed) % self.workers.len();
        let preferred = self.workers[start].id;
        let worker = self.accepting_worker(preferred)?;
        let id = worker.id;
        worker.dispatch_continuation(routine, permit, completion)?;
        Ok(id)
    }
}
