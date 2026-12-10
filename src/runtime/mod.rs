//! Runtime composition for independently owned Machine and Processor domains.

use std::ops::Deref;
use std::panic::UnwindSafe;
use std::sync::Arc;

use crate::machine::{
    MachineError, MachineId, MachineManager, MachineSnapshot, MachineWorkerBootstrap,
    MachineWorkerLease, ReusableSender, RoutineJoinHandle,
};
use crate::processor::{ProcessorBinding, ProcessorId, ProcessorPool};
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
        let worker_count = processors.len();
        let bootstrap = Arc::new(ProcessorBootstrap {
            processors: Arc::clone(&processors),
        });
        let machines = MachineManager::start(worker_count, bootstrap)?;
        Ok(Self {
            processors,
            machines,
        })
    }

    /// Returns the stable identifiers of all managed Machines.
    pub fn machine_ids(&self) -> impl ExactSizeIterator<Item = MachineId> + '_ {
        self.machines.machine_ids()
    }

    /// Publishes a routine already claimed by Scheduler to the shared lock-free ingress.
    ///
    /// The target selects the initial wake hint; any worker may drain ingress or
    /// steal from a peer's local deque, so execution is migratable rather than pinned.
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

    pub(crate) fn dispatch_continuation_to(
        &self,
        machine_id: MachineId,
        routine: Routine,
        permit: ExecutionPermit,
        completion: ReusableSender<crate::machine::DispatchEvent>,
    ) -> Result<(), MachineError> {
        self.machines
            .dispatch_continuation_to(machine_id, routine, permit, completion)
    }

    /// Publishes an already-claimed routine through worker-owned placement.
    ///
    /// Scheduler supplies the routine and its exclusive permit, but does not
    /// select a Processor or execution destination. The Machine pool chooses only
    /// a rotating wake hint; workers perform ingress draining and stealing.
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

    /// Publishes a resumable continuation without a Scheduler-selected destination.
    pub fn dispatch_continuation_any(
        &self,
        routine: Routine,
        permit: ExecutionPermit,
        completion: ReusableSender<crate::machine::DispatchEvent>,
    ) -> Result<MachineId, MachineError> {
        self.machines
            .dispatch_continuation_any(routine, permit, completion)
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

    /// Stops and joins every Machine, releasing all Processor bindings.
    ///
    /// # Errors
    ///
    /// Returns the first stop, worker, or join failure.
    pub fn shutdown(&mut self) -> Result<(), MachineError> {
        self.machines.shutdown()
    }
}
