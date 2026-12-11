//! Runtime composition for independently owned Machine and Processor domains.

use std::ops::Deref;
use std::panic::UnwindSafe;
use std::sync::Arc;

use crate::machine::{
    MachineError, MachineId, MachineManager, MachineSnapshot, MachineWorkerBootstrap,
    MachineWorkerLease, MachineWorkerWorkSource, RoutineJoinHandle,
};
use crate::processor::{ProcessorBinding, ProcessorId, ProcessorPool};
use crate::queue::WorkItem;
use crate::routine::{ExecutionPermit, Routine};

/// Explicitly composes native Machines with logical Processors.
///
/// The Machine manager owns threads and dispatch; this facade owns the
/// established one-to-one M-P association and its Processor pool.
#[derive(Debug)]
pub struct MachineProcessorManager {
    processors: Arc<ProcessorPool>,
    machines: MachineManager,
}

/// Snapshot of a Machine together with its composition-owned Processor mapping.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachineProcessorSnapshot {
    /// Lifecycle information owned by the Machine domain.
    pub machine: MachineSnapshot,
    /// Processor associated with this Machine by the composition layer.
    pub processor_id: ProcessorId,
}

impl Deref for MachineProcessorSnapshot {
    type Target = MachineSnapshot;

    fn deref(&self) -> &Self::Target {
        &self.machine
    }
}

#[derive(Debug)]
struct ProcessorBootstrap {
    processors: Arc<ProcessorPool>,
}

impl MachineWorkerBootstrap for ProcessorBootstrap {
    fn bind_current(
        &self,
        machine_id: MachineId,
    ) -> Result<Box<dyn MachineWorkerLease + '_>, String> {
        let processor = self
            .processors
            .iter()
            .nth(machine_id.index())
            .ok_or_else(|| format!("no Processor mapped to Machine {}", machine_id.index()))?;
        let binding = processor
            .bind_current()
            .map_err(|error| error.to_string())?;
        Ok(Box::new(binding))
    }
}

impl MachineWorkerLease for ProcessorBinding<'_> {}

impl MachineProcessorManager {
    /// Starts the established one-Processor-per-Machine topology.
    ///
    /// Binding is acquired inside each native worker thread and released on
    /// that same thread during shutdown or startup rollback.
    ///
    /// # Errors
    ///
    /// Returns the Machine startup or rollback failure.
    pub fn start(processors: Arc<ProcessorPool>) -> Result<Self, MachineError> {
        Self::start_with_optional_work_source(processors, None)
    }

    pub(crate) fn start_with_work_source(
        processors: Arc<ProcessorPool>,
        work_source: Arc<dyn MachineWorkerWorkSource>,
    ) -> Result<Self, MachineError> {
        Self::start_with_optional_work_source(processors, Some(work_source))
    }

    fn start_with_optional_work_source(
        processors: Arc<ProcessorPool>,
        work_source: Option<Arc<dyn MachineWorkerWorkSource>>,
    ) -> Result<Self, MachineError> {
        let worker_count = processors.len();
        let bootstrap = Arc::new(ProcessorBootstrap {
            processors: Arc::clone(&processors),
        });
        let machines = match work_source {
            Some(work_source) => {
                MachineManager::start_with_work_source(worker_count, bootstrap, work_source)?
            }
            None => MachineManager::start(worker_count, bootstrap)?,
        };
        Ok(Self {
            processors,
            machines,
        })
    }

    /// Returns the stable identifiers of all managed Machines.
    pub fn machine_ids(&self) -> impl ExactSizeIterator<Item = MachineId> + '_ {
        self.machines.machine_ids()
    }

    /// Publishes a routine already claimed by Scheduler to the target worker's ingress shard.
    ///
    /// The target selects the publication shard and initial wake hint, not execution
    /// affinity: every worker can drain any ingress shard or steal from a peer's
    /// local deque, so the routine remains migratable across the pool.
    /// Runtime preserves the established M-P composition and forwards the
    /// execution capability without inspecting or changing Routine lifecycle.
    ///
    /// # Errors
    ///
    /// Returns target-resolution, permit-validation, or worker transport errors.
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
        self.machines
            .dispatch_claimed_to(machine_id, routine, permit, entry)
    }

    /// Publishes an already-claimed routine through worker-owned placement.
    ///
    /// Scheduler supplies the routine and its exclusive permit, but does not
    /// select a Processor or execution destination. The Machine pool chooses only
    /// a rotating wake hint; workers drain the per-worker ingress shards and steal.
    ///
    /// # Errors
    /// Returns an error if the permit does not belong to the routine or no worker accepts it.
    pub fn dispatch_claimed_any<F>(
        &self,
        routine: Routine,
        permit: ExecutionPermit,
        entry: F,
    ) -> Result<(MachineId, RoutineJoinHandle), MachineError>
    where
        F: FnOnce() + Send + UnwindSafe + 'static,
    {
        self.machines.dispatch_claimed_any(routine, permit, entry)
    }
    /// Returns Machine lifecycle snapshots paired with their Processor mapping.
    ///
    /// # Errors
    ///
    /// Returns an error if a Machine snapshot cannot be read.
    pub fn machines(&self) -> Result<Vec<MachineProcessorSnapshot>, MachineError> {
        let snapshots = self.machines.machines()?;
        Ok(self
            .processors
            .iter()
            .zip(snapshots)
            .map(|(processor, machine)| MachineProcessorSnapshot {
                machine,
                processor_id: processor.id(),
            })
            .collect())
    }

    /// Publishes unclaimed work to a rotating worker-owned ingress shard.
    pub(crate) fn publish_work_item(
        &self,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        self.machines.publish_work_item(item)
    }

    /// Publishes unclaimed work to the shard associated with a Processor/worker reference.
    pub(crate) fn publish_work_item_to(
        &self,
        machine_id: MachineId,
        item: WorkItem,
    ) -> Result<(), (MachineError, WorkItem)> {
        self.machines.publish_work_item_to(machine_id, item)
    }

    pub(crate) fn injected_work_len(&self) -> usize {
        self.machines.injected_work_len()
    }

    pub(crate) fn drain_injected_work(&self) -> Vec<WorkItem> {
        self.machines.drain_injected_work()
    }

    pub(crate) fn wake_workers(&self) -> Result<(), MachineError> {
        self.machines.wake_workers()
    }

    /// Stops and joins every Machine, releasing all Processor bindings.
    ///
    /// # Errors
    ///
    /// Returns the first stop, worker, or join failure.
    pub fn shutdown(&mut self) -> Result<(), MachineError> {
        self.machines.shutdown()
    }
}
