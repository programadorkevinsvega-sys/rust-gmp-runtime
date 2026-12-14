use std::sync::Arc;

use std::sync::atomic::AtomicUsize;

use super::MachineWorkerBootstrap;
use super::error::MachineError;
use super::identity::MachineId;
use super::representation::MachineSnapshot;
use super::worker::{MachineWorkerWorkSource, Worker, WorkerSpawn};

#[path = "thread_manager/dispatch.rs"]
mod dispatch;
mod publication;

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
        Self::start_internal(worker_count, bootstrap, None, usize::MAX)
    }

    #[cfg(test)]
    pub(crate) fn start_with_work_source(
        worker_count: usize,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
        work_source: Arc<dyn MachineWorkerWorkSource>,
    ) -> Result<Self, MachineError> {
        Self::start_with_bounded_work_source(worker_count, bootstrap, work_source, usize::MAX)
    }

    pub(crate) fn start_with_bounded_work_source(
        worker_count: usize,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
        work_source: Arc<dyn MachineWorkerWorkSource>,
        injector_capacity: usize,
    ) -> Result<Self, MachineError> {
        Self::start_internal(
            worker_count,
            bootstrap,
            Some(work_source),
            injector_capacity,
        )
    }

    fn start_internal(
        worker_count: usize,
        bootstrap: Arc<dyn MachineWorkerBootstrap>,
        work_source: Option<Arc<dyn MachineWorkerWorkSource>>,
        injector_capacity: usize,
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
        let injectors = Worker::create_injectors(worker_count, injector_capacity);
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
                WorkerSpawn {
                    control,
                    queue,
                    topology: topology.clone(),
                    injector: injectors[index].clone(),
                    channel,
                    wake_signals: Arc::clone(&wake_signals),
                    work_source: work_source.as_ref().map(Arc::clone),
                },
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

    /// Returns lifecycle snapshots in stable Machine ID order.
    ///
    /// # Errors
    ///
    /// Returns an error if a worker control lock is poisoned.
    pub fn machines(&self) -> Result<Vec<MachineSnapshot>, MachineError> {
        self.workers.iter().map(Worker::snapshot).collect()
    }

    pub(crate) fn wake_workers(&self) -> Result<(), MachineError> {
        match self.workers.first() {
            Some(worker) => worker.notify_all_workers(),
            None => Err(MachineError::EmptyWorkerSet),
        }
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
