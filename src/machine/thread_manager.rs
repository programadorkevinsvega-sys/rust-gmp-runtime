use std::panic::UnwindSafe;
use std::sync::Arc;

use crate::routine::Routine;

use super::MachineWorkerBootstrap;
use super::error::MachineError;
use super::identity::MachineId;
use super::join::RoutineJoinHandle;
use super::representation::MachineSnapshot;
use super::worker::Worker;

/// Owns native worker threads and their command/lifecycle state.
///
/// Resource binding is delegated to a bootstrap supplied by the composition
/// layer. Machine does not know which resource, if any, the worker holds.
#[derive(Debug)]
pub struct MachineManager {
    workers: Vec<Worker>,
}

impl MachineManager {
    /// Starts `worker_count` parked native workers using the supplied bootstrap.
    ///
    /// Startup is transactional: if spawning or binding any worker fails,
    /// already-started workers are stopped and joined before returning.
    ///
    /// # Errors
    ///
    /// Returns an error for an empty worker set, thread creation, bootstrap,
    /// worker startup, or rollback failure.
    pub fn start(
        worker_count: usize,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
    ) -> Result<Self, MachineError> {
        if worker_count == 0 {
            return Err(MachineError::EmptyWorkerSet);
        }
        let mut manager = Self {
            workers: Vec::with_capacity(worker_count),
        };
        for index in 0..worker_count {
            let id = MachineId::new(index);
            let worker = match Worker::spawn(id, Arc::clone(&bootstrap)) {
                Ok(worker) => worker,
                Err(error) => return Err(manager.rollback(error)),
            };
            manager.workers.push(worker);
            let startup = manager
                .workers
                .last()
                .map_or(Err(MachineError::EmptyWorkerSet), Worker::wait_started);
            if let Err(error) = startup {
                return Err(manager.rollback(error));
            }
        }
        Ok(manager)
    }

    /// Returns the stable identifiers of all managed Machines.
    pub fn machine_ids(&self) -> impl ExactSizeIterator<Item = MachineId> + '_ {
        self.workers.iter().map(|worker| worker.id)
    }

    /// Publishes a routine and sends it to the explicitly selected Machine.
    ///
    /// This is a transport/execution handoff, not a scheduling decision. The
    /// caller must choose the target Machine. The routine executes once and
    /// returns to the worker stack; yield and context resumption are absent.
    ///
    /// # Errors
    ///
    /// Returns an error if the Machine identifier is unknown, publication
    /// fails, or the selected worker no longer accepts commands.
    pub fn dispatch_to<F>(
        &self,
        machine_id: MachineId,
        routine: Routine,
        entry: F,
    ) -> Result<RoutineJoinHandle, MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        let worker = self
            .workers
            .get(machine_id.index())
            .filter(|worker| worker.id == machine_id)
            .ok_or(MachineError::UnknownMachine { machine_id })?;
        routine.publish()?;
        match worker.dispatch(routine, entry) {
            Ok(handle) => Ok(handle),
            Err((error, routine)) => match routine.discard() {
                Ok(()) => Err(error),
                Err(cleanup) => Err(MachineError::DispatchRejected {
                    machine_id: worker.id,
                    routine_id: routine.id(),
                    message: format!("{error}; routine rollback failed: {cleanup}"),
                }),
            },
        }
    }

    /// Returns lifecycle snapshots in stable Machine ID order.
    ///
    /// # Errors
    ///
    /// Returns an error if a worker control lock is poisoned.
    pub fn machines(&self) -> Result<Vec<MachineSnapshot>, MachineError> {
        self.workers.iter().map(Worker::snapshot).collect()
    }

    /// Requests worker shutdown and joins every native thread.
    ///
    /// Repeated calls are safe. All workers are joined even if an earlier
    /// worker reports an error.
    ///
    /// # Errors
    ///
    /// Returns the first stop, panic, or worker failure after attempting all
    /// joins.
    pub fn shutdown(&mut self) -> Result<(), MachineError> {
        let mut first_error = None;
        for worker in &self.workers {
            if let Err(error) = worker.request_stop() {
                record_first(&mut first_error, error);
            }
        }
        for worker in &mut self.workers {
            if let Err(error) = worker.join() {
                record_first(&mut first_error, error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn rollback(&mut self, startup: MachineError) -> MachineError {
        match self.shutdown() {
            Ok(()) => startup,
            Err(cleanup) => MachineError::StartupCleanup {
                startup: startup.to_string(),
                cleanup: cleanup.to_string(),
            },
        }
    }
}

impl Drop for MachineManager {
    fn drop(&mut self) {
        if self.workers.iter().any(Worker::is_joinable) {
            if let Err(error) = self.shutdown() {
                eprintln!("error: MachineManager shutdown during drop failed: {error}");
            }
        }
    }
}

fn record_first(first: &mut Option<MachineError>, error: MachineError) {
    if first.is_none() {
        *first = Some(error);
    }
}
