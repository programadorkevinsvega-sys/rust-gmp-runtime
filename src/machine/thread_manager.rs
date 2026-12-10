use std::panic::UnwindSafe;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::machine::ReusableSender;
use crate::routine::{ExecutionPermit, Routine};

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
    next_dispatcher: AtomicUsize,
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
            next_dispatcher: AtomicUsize::new(0),
        };
        let queues = Worker::create_runqueues(worker_count);
        let topology = Worker::create_topology(&queues);
        let injector = Worker::create_injector();
        let controls = Worker::create_controls(worker_count);
        let (wake_channels, wake_signals) = Worker::create_wake_channels(&controls);
        for (index, ((queue, channel), control)) in queues
            .into_iter()
            .zip(wake_channels)
            .zip(controls)
            .enumerate()
        {
            let id = MachineId::new(index);
            let worker = match Worker::spawn(
                id,
                Arc::clone(&bootstrap),
                control,
                queue,
                topology.clone(),
                injector.clone(),
                channel,
                Arc::clone(&wake_signals),
            ) {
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

    /// Publishes an already-claimed routine to the shared lock-free ingress.
    ///
    /// The target Machine is the initial wake hint, not an execution affinity:
    /// any awakened worker may drain ingress, and peers may steal from another
    /// worker's local runqueue. If the target is stopping, an accepting peer is
    /// selected instead. The caller (normally Scheduler) owns admission and
    /// must obtain the exclusive permit from Routine before calling this method. Machine
    /// transports and executes the supplied work; it never publishes or claims
    /// the routine on this path.
    ///
    /// The permit is consumed by this call. If validation or worker transport
    /// fails, dropping the permit marks its claimed routine as Abandoned; the
    /// capability cannot be retried or silently returned to the runnable set.
    ///
    /// # Errors
    ///
    /// Returns an error if the target is unknown, the permit belongs to a
    /// different routine, no worker accepts dispatches, or transport fails.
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

    pub(crate) fn dispatch_continuation_to(
        &self,
        machine_id: MachineId,
        routine: Routine,
        permit: ExecutionPermit,
        completion: ReusableSender<super::join::DispatchEvent>,
    ) -> Result<(), MachineError> {
        let worker = self.accepting_worker(machine_id)?;
        if permit.routine_id() != routine.id() {
            return Err(MachineError::Routine(
                crate::routine::RoutineError::ExecutionPermitMismatch,
            ));
        }
        worker.dispatch_continuation(routine, permit, completion)
    }

    /// Publishes an already-claimed routine without a Scheduler-selected destination.
    ///
    /// The selected Machine is only a wake hint for the shared injector. The worker
    /// pool owns execution placement: any worker can drain ingress or steal a local
    /// batch, so the hint does not establish affinity.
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
        worker.dispatch(routine, permit, entry).map(|join| (id, join))
    }

    /// Publishes a continuation without asking Scheduler to choose a destination.
    pub(crate) fn dispatch_continuation_any(
        &self,
        routine: Routine,
        permit: ExecutionPermit,
        completion: ReusableSender<super::join::DispatchEvent>,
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

    fn accepting_worker(&self, preferred: MachineId) -> Result<&Worker, MachineError> {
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
