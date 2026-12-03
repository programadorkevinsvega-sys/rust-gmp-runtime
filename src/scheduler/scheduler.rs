//! Bounded scheduler dispatch over the established Machine-Processor topology.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crate::machine::{MachineError, MachineId};
use crate::processor::{ProcessorError, ProcessorPool};
use crate::queue::QueueError;
use crate::runtime::MachineProcessorManager;

use super::AdmissionQueues;

mod admission;
mod lifecycle;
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
    next_source: AtomicUsize,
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
            runtime: Mutex::new(runtime),
            machine_ids,
            next_machine: AtomicUsize::new(0),
            next_source: AtomicUsize::new(0),
            lifecycle: Mutex::new(Lifecycle::default()),
            idle: Condvar::new(),
        })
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
        if max_dispatches == 0 {
            return Ok(0);
        }

        let coordinator_count = self.machine_ids.len().min(max_dispatches);
        let remaining = AtomicUsize::new(max_dispatches);
        let dispatched = AtomicUsize::new(0);
        let first_error = Mutex::new(None);

        std::thread::scope(|scope| {
            for _ in 0..coordinator_count {
                scope.spawn(|| loop {
                    let reserved = remaining
                        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                            count.checked_sub(1)
                        })
                        .is_ok();
                    if !reserved {
                        break;
                    }

                    match self.dispatch_one() {
                        Ok(true) => {
                            dispatched.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(false) => {
                            remaining.fetch_add(1, Ordering::Release);
                            break;
                        }
                        Err(error) => {
                            remaining.fetch_add(1, Ordering::Release);
                            if let Ok(mut first) = first_error.lock() {
                                if first.is_none() {
                                    *first = Some(error);
                                }
                            }
                            break;
                        }
                    }
                });
            }
        });

        let error = first_error
            .into_inner()
            .map_err(|poisoned| SchedulerError::Synchronization(poisoned.to_string()))?;
        if let Some(error) = error {
            return Err(error);
        }
        Ok(dispatched.load(Ordering::Relaxed))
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
