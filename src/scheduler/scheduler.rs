//! Bounded scheduler dispatch over the established Machine-Processor topology.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::machine::{MachineError, MachineId, RoutineJoinError};
use crate::processor::{ProcessorError, ProcessorPool};
use crate::queue::{QueueError, WorkItem, WorkItemError};
use crate::runtime::MachineProcessorManager;

use super::AdmissionQueues;

/// Errors returned by scheduler construction or one dispatch attempt.
#[derive(Debug)]
pub enum SchedulerError {
    /// Processor resources could not be created.
    Processor(ProcessorError),
    /// Machine workers could not be started or observed.
    Machine(MachineError),
    /// Admission queue synchronization or invariants failed.
    Queue(QueueError),
}

impl fmt::Display for SchedulerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Processor(error) => write!(formatter, "processor setup failed: {error}"),
            Self::Machine(error) => write!(formatter, "machine operation failed: {error}"),
            Self::Queue(error) => write!(formatter, "scheduler queue failed: {error}"),
        }
    }
}

impl Error for SchedulerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Processor(error) => Some(error),
            Self::Machine(error) => Some(error),
            Self::Queue(error) => Some(error),
        }
    }
}

/// Scheduler coordinating bounded admission, exclusive Routine claims, and one-shot dispatch.
///
/// The scheduler retains the existing one-Processor-per-Machine composition.
/// It never mutates Routine lifecycle state directly: every execution starts
/// with Routine::try_start, and Machine receives the resulting permit.
#[derive(Debug)]
pub struct Scheduler {
    admission: AdmissionQueues,
    runtime: MachineProcessorManager,
    machine_ids: Vec<MachineId>,
    next_machine: AtomicUsize,
}

impl Scheduler {
    /// Starts a scheduler with explicit worker and queue capacities.
    ///
    /// # Errors
    ///
    /// Returns an error if queue/Processor configuration is invalid or any
    /// Machine worker fails to start. Machine startup performs its own rollback.
    pub fn new(
        worker_count: usize,
        local_queue_capacity: usize,
        global_queue_capacity: usize,
        injection_queue_capacity: usize,
    ) -> Result<Self, SchedulerError> {
        let processors = Arc::new(
            ProcessorPool::new_with_queue_capacity(worker_count, local_queue_capacity)
                .map_err(SchedulerError::Processor)?,
        );
        let admission = AdmissionQueues::new(global_queue_capacity, injection_queue_capacity)
            .map_err(SchedulerError::Queue)?;
        let runtime =
            MachineProcessorManager::start(processors).map_err(SchedulerError::Machine)?;
        let machine_ids = runtime.machine_ids().collect();
        Ok(Self {
            admission,
            runtime,
            machine_ids,
            next_machine: AtomicUsize::new(0),
        })
    }

    /// Publishes externally submitted work into the bounded injection queue.
    ///
    /// # Errors
    ///
    /// Returns the exact WorkItem if it is stale, duplicated, or the queue is full.
    pub fn submit(&self, item: WorkItem) -> Result<(), crate::queue::RejectedWorkItem> {
        self.admission.admit_injection(item)
    }

    /// Publishes scheduler-internal work into the bounded global queue.
    ///
    /// # Errors
    ///
    /// Returns the exact WorkItem if it is stale, duplicated, or the queue is full.
    pub fn publish(&self, item: WorkItem) -> Result<(), crate::queue::RejectedWorkItem> {
        self.admission.admit_global(item)
    }

    /// Selects one item, claims its Routine, dispatches it, and waits for its outcome.
    ///
    /// Injection work is preferred over global work. Empty queues return false.
    /// A stale item or a failed claim is consumed and reported through its completion
    /// channel; it is never dispatched without a valid exclusive permit.
    ///
    /// # Errors
    ///
    /// Returns an error if queue synchronization fails before an item is consumed.
    pub fn dispatch_one(&self) -> Result<bool, SchedulerError> {
        let item = match self
            .admission
            .take_injection()
            .map_err(SchedulerError::Queue)?
        {
            Some(item) => Some(item),
            None => self
                .admission
                .take_global()
                .map_err(SchedulerError::Queue)?,
        };
        let Some(item) = item else {
            return Ok(false);
        };
        self.dispatch_item(item);
        Ok(true)
    }

    /// Returns the number of queued external and internal work items.
    ///
    /// # Errors
    ///
    /// Returns an error if either queue lock is poisoned.
    pub fn queued_len(&self) -> Result<usize, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        Ok(injection.saturating_add(global))
    }

    /// Stops and joins all Machine workers. Repeated shutdown is safe.
    ///
    /// # Errors
    ///
    /// Returns the first worker shutdown or join failure after all workers are joined.
    pub fn shutdown(&mut self) -> Result<(), SchedulerError> {
        self.runtime.shutdown().map_err(SchedulerError::Machine)
    }

    fn dispatch_item(&self, item: WorkItem) {
        let (routine, entry, completion) = item.into_parts();
        let routine_id = routine.id();
        let permit = match routine.try_start() {
            Ok(permit) => permit,
            Err(error) => {
                drop(completion.send(Err(WorkItemError::WorkerFailed(format!(
                    "routine {} could not be claimed: {error}",
                    routine_id.get()
                )))));
                return;
            }
        };
        let machine_id = self.select_machine();
        let join = match self
            .runtime
            .dispatch_claimed_to(machine_id, routine, permit, entry)
        {
            Ok(join) => join,
            Err(error) => {
                drop(completion.send(Err(WorkItemError::WorkerFailed(error.to_string()))));
                return;
            }
        };
        let outcome = match join.join() {
            Ok(()) => Ok(()),
            Err(RoutineJoinError::Execution(error)) => Err(WorkItemError::Execution(error)),
            Err(error @ RoutineJoinError::WorkerFailed { .. })
            | Err(error @ RoutineJoinError::CompletionLost { .. }) => {
                Err(WorkItemError::WorkerFailed(error.to_string()))
            }
        };
        drop(completion.send(outcome));
    }

    fn select_machine(&self) -> MachineId {
        let index = self.next_machine.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        self.machine_ids[index]
    }
}
