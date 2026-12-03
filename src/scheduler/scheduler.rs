//! Bounded scheduler dispatch over the established Machine-Processor topology.

use std::error::Error;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::machine::{MachineError, MachineId, RoutineJoinError};
use crate::processor::{ProcessorError, ProcessorId, ProcessorPool};
use crate::queue::{QueueError, RejectedWorkItem, WorkItem, WorkItemError};
use crate::runtime::MachineProcessorManager;

use super::AdmissionQueues;

/// Errors returned by scheduler construction or a dispatch operation.
#[derive(Debug)]
pub enum SchedulerError {
    /// Processor resources could not be created.
    Processor(ProcessorError),
    /// Machine workers could not be started or observed.
    Machine(MachineError),
    /// Admission queue synchronization or invariants failed.
    Queue(QueueError),
    /// Scheduler lifecycle synchronization failed.
    Synchronization(String),
    /// The scheduler has been shut down and no longer accepts work.
    Shutdown,
}

impl fmt::Display for SchedulerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Processor(error) => write!(formatter, "processor operation failed: {error}"),
            Self::Machine(error) => write!(formatter, "machine operation failed: {error}"),
            Self::Queue(error) => write!(formatter, "scheduler queue failed: {error}"),
            Self::Synchronization(error) => write!(formatter, "scheduler synchronization failed: {error}"),
            Self::Shutdown => formatter.write_str("scheduler is shut down"),
        }
    }
}

impl Error for SchedulerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Processor(error) => Some(error),
            Self::Machine(error) => Some(error),
            Self::Queue(error) => Some(error),
            Self::Synchronization(_) | Self::Shutdown => None,
        }
    }
}

#[derive(Debug, Default)]
struct Lifecycle {
    closed: bool,
    active_dispatches: usize,
}

/// Scheduler coordinating bounded admission, local queues, exclusive Routine claims,
/// bounded stealing, and one-shot Machine dispatch.
///
/// Routine remains the sole lifecycle authority. The scheduler never holds its
/// lifecycle or queue locks while claiming a Routine, dispatching to Machine,
/// or waiting for execution to complete.
#[derive(Debug)]
pub struct Scheduler {
    admission: AdmissionQueues,
    processors: Arc<ProcessorPool>,
    runtime: MachineProcessorManager,
    machine_ids: Vec<MachineId>,
    next_machine: AtomicUsize,
    lifecycle: Mutex<Lifecycle>,
    idle: Condvar,
}

struct ActiveDispatch<'scheduler> {
    scheduler: &'scheduler Scheduler,
}

impl Drop for ActiveDispatch<'_> {
    fn drop(&mut self) {
        if let Ok(mut lifecycle) = self.scheduler.lifecycle.lock() {
            lifecycle.active_dispatches = lifecycle.active_dispatches.saturating_sub(1);
            if lifecycle.active_dispatches == 0 {
                self.scheduler.idle.notify_all();
            }
        }
    }
}

impl Scheduler {
    /// Starts a scheduler with explicit worker and queue capacities.
    ///
    /// # Errors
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
        let runtime = MachineProcessorManager::start(Arc::clone(&processors))
            .map_err(SchedulerError::Machine)?;
        let machine_ids = runtime.machine_ids().collect();
        Ok(Self {
            admission,
            processors,
            runtime,
            machine_ids,
            next_machine: AtomicUsize::new(0),
            lifecycle: Mutex::new(Lifecycle::default()),
            idle: Condvar::new(),
        })
    }

    /// Publishes externally submitted work into the bounded injection queue.
    ///
    /// # Errors
    /// Returns the exact WorkItem on capacity/queue errors, or Shutdown after closure.
    pub fn submit(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        let lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned("scheduler lifecycle lock poisoned".into()),
                    item,
                ));
            }
        };
        if lifecycle.closed {
            return Err(RejectedWorkItem::new(
                QueueError::LockPoisoned("scheduler is shut down".into()),
                item,
            ));
        }
        self.admission.admit_injection(item)
    }

    /// Publishes scheduler-internal work into the bounded global queue.
    ///
    /// # Errors
    /// Returns the exact WorkItem if admission fails or the scheduler is closed.
    pub fn publish(&self, item: WorkItem) -> Result<(), RejectedWorkItem> {
        let lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned("scheduler lifecycle lock poisoned".into()),
                    item,
                ));
            }
        };
        if lifecycle.closed {
            return Err(RejectedWorkItem::new(
                QueueError::LockPoisoned("scheduler is shut down".into()),
                item,
            ));
        }
        self.admission.admit_global(item)
    }

    /// Returns stable Processor identifiers accepted by this scheduler.
    pub fn processor_ids(&self) -> impl ExactSizeIterator<Item = ProcessorId> + '_ {
        self.processors.ids()
    }

    /// Publishes work to a selected Processor's bounded local queue.
    ///
    /// # Errors
    /// Returns the original item if the Processor is unknown, queue admission fails,
    /// or scheduler admission has closed.
    pub fn enqueue_local(
        &self,
        processor_id: ProcessorId,
        item: WorkItem,
    ) -> Result<(), RejectedWorkItem> {
        let lifecycle = match self.lifecycle.lock() {
            Ok(lifecycle) => lifecycle,
            Err(error) => {
                drop(error.into_inner());
                return Err(RejectedWorkItem::new(
                    QueueError::LockPoisoned("scheduler lifecycle lock poisoned".into()),
                    item,
                ));
            }
        };
        if lifecycle.closed {
            return Err(RejectedWorkItem::new(
                QueueError::LockPoisoned("scheduler is shut down".into()),
                item,
            ));
        }
        match self.processors.iter().find(|processor| processor.id() == processor_id) {
            Some(processor) => processor.enqueue_work_item(item),
            None => Err(RejectedWorkItem::new(
                QueueError::UnknownProcessor(processor_id.index()),
                item,
            )),
        }
    }

    /// Selects one item, claims its Routine, dispatches it, and waits for its outcome.
    ///
    /// Selection prefers the next Processor's local queue, then injection/global
    /// admission, and finally steals at most one item from another Processor.
    /// Empty queues return false. A failed Routine claim is consumed and reported
    /// through the WorkItem completion channel without dispatch.
    ///
    /// # Errors
    /// Returns an error if lifecycle, queue, Processor, or Machine operations fail.
    pub fn dispatch_one(&self) -> Result<bool, SchedulerError> {
        let _active = self.begin_dispatch()?;
        let Some((item, machine_id)) = self.take_next_work()? else {
            return Ok(false);
        };
        self.dispatch_item(item, machine_id);
        Ok(true)
    }

    /// Runs the scheduler selection/dispatch loop until queues are empty or the
    /// caller-supplied dispatch budget is exhausted.
    ///
    /// The finite budget makes cooperative embedding and shutdown deterministic;
    /// Machine workers execute each dispatched item on their native threads.
    ///
    /// # Errors
    /// Returns an error if any scheduler, queue, Processor, or Machine operation fails.
    pub fn run_until_idle(&self, max_dispatches: usize) -> Result<usize, SchedulerError> {
        let mut dispatched = 0;
        while dispatched < max_dispatches {
            if !self.dispatch_one()? {
                break;
            }
            dispatched += 1;
        }
        Ok(dispatched)
    }

    /// Returns the number of queued external and internal work items.
    ///
    /// # Errors
    /// Returns an error if either admission queue lock is poisoned.
    pub fn queued_len(&self) -> Result<usize, SchedulerError> {
        let injection = self.admission.injection_len().map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        Ok(injection.saturating_add(global))
    }

    /// Closes admission, waits for active dispatch operations, then stops and
    /// joins every Machine worker. Repeated shutdown is safe.
    ///
    /// # Errors
    /// Returns the first lifecycle synchronization or Machine shutdown failure.
    pub fn shutdown(&mut self) -> Result<(), SchedulerError> {
        {
            let mut lifecycle = self.lifecycle.lock().map_err(|error| {
                SchedulerError::Synchronization(error.to_string())
            })?;
            lifecycle.closed = true;
            while lifecycle.active_dispatches != 0 {
                lifecycle = self.idle.wait(lifecycle).map_err(|error| {
                    SchedulerError::Synchronization(error.to_string())
                })?;
            }
        }
        self.runtime.shutdown().map_err(SchedulerError::Machine)
    }

    fn begin_dispatch(&self) -> Result<ActiveDispatch<'_>, SchedulerError> {
        let mut lifecycle = self.lifecycle.lock().map_err(|error| {
            SchedulerError::Synchronization(error.to_string())
        })?;
        if lifecycle.closed {
            return Err(SchedulerError::Shutdown);
        }
        lifecycle.active_dispatches = lifecycle.active_dispatches.checked_add(1).ok_or_else(|| {
            SchedulerError::Synchronization("active dispatch counter overflow".into())
        })?;
        Ok(ActiveDispatch { scheduler: self })
    }

    fn take_next_work(&self) -> Result<Option<(WorkItem, MachineId)>, SchedulerError> {
        let local_index = self.next_machine.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        if let Some(processor) = self.processors.iter().nth(local_index) {
            if let Some(item) = processor.take_scheduled_work_item().map_err(SchedulerError::Processor)? {
                return Ok(Some((item, self.machine_ids[local_index])));
            }
        }

        if let Some(item) = self.admission.take_injection().map_err(SchedulerError::Queue)? {
            return Ok(Some((item, self.select_machine())));
        }
        if let Some(item) = self.admission.take_global().map_err(SchedulerError::Queue)? {
            return Ok(Some((item, self.select_machine())));
        }

        // Bounded stealing: inspect each other Processor at most once and move
        // one item. No queue lock is retained while Routine is claimed or dispatched.
        for offset in 1..self.processors.len() {
            let victim_index = (local_index + offset) % self.processors.len();
            if victim_index == local_index {
                continue;
            }
            let victim = self.processors.iter().nth(victim_index).ok_or_else(|| {
                SchedulerError::Synchronization("Processor pool index changed unexpectedly".into())
            })?;
            if let Some(item) = victim.steal_work_item().map_err(SchedulerError::Processor)? {
                return Ok(Some((item, self.machine_ids[local_index])));
            }
        }
        Ok(None)
    }

    fn dispatch_item(&self, item: WorkItem, machine_id: MachineId) {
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
        let join = match self.runtime.dispatch_claimed_to(machine_id, routine, permit, entry) {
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
