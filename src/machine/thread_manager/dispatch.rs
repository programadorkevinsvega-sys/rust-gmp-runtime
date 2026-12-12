use std::panic::UnwindSafe;
use std::sync::atomic::Ordering;

use crate::machine::identity::MachineId;
use crate::machine::{MachineError, RoutineJoinHandle};
use crate::routine::{ExecutionPermit, Routine};

use super::MachineManager;

impl MachineManager {
    fn accepting_worker(&self, preferred: MachineId) -> Result<&super::Worker, MachineError> {
        if self
            .workers
            .get(preferred.index())
            .is_none_or(|worker| worker.id != preferred)
        {
            return Err(MachineError::UnknownMachine {
                machine_id: preferred,
            });
        }
        let mut fallback = None;
        for worker in &self.workers {
            if !worker.is_accepting()? {
                continue;
            }
            if worker.id == preferred {
                return Ok(worker);
            }
            if fallback.is_none() {
                fallback = Some(worker);
            }
        }
        fallback.ok_or(MachineError::WorkerChannelClosed {
            machine_id: preferred,
            message: "no Machine worker is accepting dispatches".into(),
        })
    }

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
}
