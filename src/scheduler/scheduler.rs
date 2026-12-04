//! Bounded scheduler dispatch over the established Machine-Processor topology.

use std::error::Error;
use std::fmt;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex};

use crate::machine::{MachineError, MachineId};
use crate::metrics::SchedulerStats;
use crate::processor::{ProcessorError, ProcessorPool};
use crate::queue::QueueError;
use crate::runtime::MachineProcessorManager;

use super::AdmissionQueues;

mod admission;
mod lifecycle;
mod pump;
mod selection;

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
            Self::Synchronization(error) => {
                write!(formatter, "scheduler synchronization failed: {error}")
            }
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
    runtime: Mutex<MachineProcessorManager>,
    machine_ids: Vec<MachineId>,
    next_machine: AtomicUsize,
    next_processor: AtomicUsize,
    next_source: AtomicUsize,
    lifecycle: Mutex<Lifecycle>,
    idle: Condvar,
    work_available: Condvar,
    stats: SchedulerStats,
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
            runtime: Mutex::new(runtime),
            machine_ids,
            next_machine: AtomicUsize::new(0),
            next_processor: AtomicUsize::new(0),
            next_source: AtomicUsize::new(0),
            lifecycle: Mutex::new(Lifecycle::default()),
            idle: Condvar::new(),
            work_available: Condvar::new(),
            stats: SchedulerStats::new(worker_count),
        })
    }

    /// Starts a scheduler using the logical parallelism visible to this process.
    ///
    /// Queue capacities remain explicit: the runtime does not impose a hidden
    /// global routine limit, and callers choose admission/backpressure according
    /// to their memory budget. The worker count follows OS/container-visible CPUs.
    ///
    /// # Errors
    /// Returns an error if parallelism cannot be determined or resources cannot
    /// be created.
    pub fn for_host(
        local_queue_capacity: usize,
        global_queue_capacity: usize,
        injection_queue_capacity: usize,
    ) -> Result<Self, SchedulerError> {
        let worker_count = std::thread::available_parallelism()
            .map_err(ProcessorError::ParallelismUnavailable)
            .map_err(SchedulerError::Processor)?
            .get();
        Self::new(
            worker_count,
            local_queue_capacity,
            global_queue_capacity,
            injection_queue_capacity,
        )
    }

    /// Returns the number of native Machine workers managed by this scheduler.
    pub fn worker_count(&self) -> usize {
        self.machine_ids.len()
    }

    /// Selects one item, claims its Routine, dispatches it, and waits for its outcome.
    ///
    /// Selection rotates its first-choice source across local, injection, global,
    /// and stealing paths. Each steal inspects every other Processor at most once
    /// and transfers no more than one item.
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

    fn begin_dispatch(&self) -> Result<ActiveDispatch<'_>, SchedulerError> {
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        if lifecycle.closed {
            return Err(SchedulerError::Shutdown);
        }
        lifecycle.active_dispatches =
            lifecycle.active_dispatches.checked_add(1).ok_or_else(|| {
                SchedulerError::Synchronization("active dispatch counter overflow".into())
            })?;
        Ok(ActiveDispatch { scheduler: self })
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            eprintln!("error: Scheduler shutdown during drop failed: {error}");
        }
    }
}
